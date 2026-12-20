use std::{
    cell::RefCell,
    collections::HashMap,
    io::{Read, Write},
    os::unix::net::UnixStream,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use x11rb::{
    CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux,
            EventMask, GetPropertyReply, PropMode, Property, SELECTION_NOTIFY_EVENT,
            SelectionNotifyEvent, SelectionRequestEvent, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use crate::core::{history::Payload, settings::Settings};
use std::path::Path;

use super::{
    Formats, GNOME_FILES, IMAGES, OWN_OFFER, READ_FAILED, TEXT, TOO_LARGE, URI_LIST,
    capture_formats,
};
use crate::platform::clipboard::payload::WRITE_FAILED;

const DISCONNECTED: &str = "Could not communicate with the X11 clipboard.";
const TRANSFER_TIMEOUT: Duration = Duration::from_millis(650);
const SERVE_TIMEOUT: Duration = Duration::from_secs(5);
const CHUNK: usize = 64 * 1024;
const MAX_TRANSFERS: usize = 8;

pub(super) struct Board {
    reader: RefCell<Session>,
    publisher: RefCell<Option<Publisher>>,
}

struct Publisher {
    window: Window,
    wake: UnixStream,
    commands: mpsc::Sender<Publish>,
}

struct Publish {
    formats: Formats,
    response: mpsc::SyncSender<bool>,
}

struct Session {
    conn: RustConnection,
    root: Window,
    window: Window,
    selection: Atom,
    targets: Atom,
    property: Atom,
    incr: Atom,
    atoms: HashMap<&'static str, Atom>,
    owner: Window,
    version: isize,
    contents: Vec<(Atom, Arc<Vec<u8>>)>,
    transfers: HashMap<(Window, Atom), Transfer>,
}

struct Transfer {
    target: Atom,
    bytes: Arc<Vec<u8>>,
    offset: usize,
    expires: Instant,
}

impl Board {
    pub fn open() -> Result<Self, &'static str> {
        let session =
            Session::open().map_err(|_| "Could not initialize X11 clipboard monitoring.")?;
        Ok(Self {
            reader: RefCell::new(session),
            publisher: RefCell::new(None),
        })
    }

    pub fn version(&self) -> Result<isize, &'static str> {
        let mut session = self.reader.borrow_mut();
        session.sync().map_err(|_| DISCONNECTED)?;
        Ok(session.version)
    }

    pub fn capture(
        &self,
        root: &Path,
        settings: &Settings,
    ) -> Result<Option<Payload>, &'static str> {
        let mut session = self.reader.borrow_mut();
        if session.owner == NONE
            || self
                .publisher
                .borrow()
                .as_ref()
                .is_some_and(|publisher| publisher.window == session.owner)
        {
            return Ok(None);
        }
        let targets_atom = session.targets;
        let mut targets = Vec::new();
        session.read(targets_atom, 16 * 1024, &mut targets)?;
        let offered = targets
            .chunks_exact(4)
            .map(|atom| Atom::from_ne_bytes(atom.try_into().expect("four-byte X11 atom")))
            .collect::<Vec<_>>();
        let atoms = session.atoms.clone();
        capture_formats(
            root,
            settings,
            |mime| atoms.get(mime).is_some_and(|atom| offered.contains(atom)),
            |mime, limit, output| session.read(atoms[mime], limit, output),
        )
    }

    pub fn write(&self, formats: Formats) -> Result<isize, &'static str> {
        let mut publisher = self.publisher.borrow_mut();
        if publisher.is_none() {
            *publisher = Some(Publisher::start().map_err(|_| WRITE_FAILED)?);
        }
        let publisher = publisher.as_mut().unwrap();
        publisher.publish(formats)?;
        let previous = self.reader.borrow().version;
        let version = self.version()?;
        Ok(if self.reader.borrow().owner == publisher.window {
            version
        } else {
            previous
        })
    }
}

impl Publisher {
    fn start() -> anyhow::Result<Self> {
        let session = Session::open()?;
        let window = session.window;
        let (wake, signal) = UnixStream::pair()?;
        let (commands, requests) = mpsc::channel();
        thread::Builder::new()
            .name("clipo-x11-selection".into())
            .spawn(move || Self::run(session, signal, requests))?;
        Ok(Self {
            window,
            wake,
            commands,
        })
    }

    fn publish(&mut self, formats: Formats) -> Result<(), &'static str> {
        let (response, result) = mpsc::sync_channel(1);
        self.commands
            .send(Publish { formats, response })
            .map_err(|_| WRITE_FAILED)?;
        self.wake.write_all(&[1]).map_err(|_| WRITE_FAILED)?;
        result
            .recv_timeout(SERVE_TIMEOUT)
            .ok()
            .filter(|accepted| *accepted)
            .map(|_| ())
            .ok_or(WRITE_FAILED)
    }

    fn run(mut session: Session, mut signal: UnixStream, requests: mpsc::Receiver<Publish>) {
        while session.sync().is_ok() {
            let timeout = (!session.transfers.is_empty()).then_some(Timespec {
                tv_sec: 1,
                tv_nsec: 0,
            });
            let mut fds = [
                PollFd::new(&signal, PollFlags::IN),
                PollFd::new(session.conn.stream(), PollFlags::IN),
            ];
            if poll(&mut fds, timeout.as_ref()).is_err() {
                break;
            }
            let wake = fds[0].revents();
            let disconnected = fds[1].revents().intersects(PollFlags::HUP | PollFlags::ERR);
            if disconnected || wake.intersects(PollFlags::HUP | PollFlags::ERR) {
                break;
            }
            if wake.contains(PollFlags::IN) {
                if signal.read_exact(&mut [0]).is_err() {
                    break;
                }
                let Ok(Publish { formats, response }) = requests.recv() else {
                    break;
                };
                let _ = response.send(session.set_selection(formats).is_ok());
            }
        }
    }
}

impl Session {
    fn open() -> anyhow::Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        conn.xfixes_query_version(5, 0)?.reply()?;
        let window = create_requestor(&conn, root)?;
        let intern = |name: &str| -> anyhow::Result<Atom> {
            Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let selection = intern("CLIPBOARD")?;
        let targets = intern("TARGETS")?;
        let property = intern("_CLIPO_CLIPBOARD")?;
        let incr = intern("INCR")?;
        let mut atoms = HashMap::new();
        for mime in TEXT.into_iter().chain(IMAGES.map(|(mime, _)| mime)).chain([
            URI_LIST,
            GNOME_FILES,
            OWN_OFFER,
            "x-kde-passwordManagerHint",
            "application/x-nspasteboard-concealed-type",
        ]) {
            atoms.insert(mime, intern(mime)?);
        }
        conn.xfixes_select_selection_input(
            window,
            selection,
            SelectionEventMask::SET_SELECTION_OWNER
                | SelectionEventMask::SELECTION_WINDOW_DESTROY
                | SelectionEventMask::SELECTION_CLIENT_CLOSE,
        )?
        .check()?;
        let owner = conn.get_selection_owner(selection)?.reply()?.owner;
        let mut session = Self {
            conn,
            root,
            window,
            selection,
            targets,
            property,
            incr,
            atoms,
            owner,
            version: 0,
            contents: Vec::new(),
            transfers: HashMap::new(),
        };
        session.sync()?;
        session.version = 0;
        Ok(session)
    }

    fn sync(&mut self) -> anyhow::Result<()> {
        // The round trip also queues any selection event sent before the reply.
        self.conn.get_input_focus()?.reply()?;
        while let Some(event) = self.conn.poll_for_event()? {
            self.handle(event);
        }
        let now = Instant::now();
        let expired = self
            .transfers
            .iter()
            .filter(|(_, transfer)| transfer.expires <= now)
            .map(|(&key, _)| key)
            .collect::<Vec<_>>();
        for key in expired {
            self.finish_transfer(key);
        }
        self.conn.flush()?;
        Ok(())
    }

    fn set_selection(&mut self, formats: Formats) -> anyhow::Result<()> {
        let replaced = self.transfers.keys().copied().collect::<Vec<_>>();
        for key in replaced {
            self.finish_transfer(key);
        }
        self.contents = formats
            .into_iter()
            .map(|(mime, data)| (self.atoms[mime], data))
            .collect();
        self.conn
            .set_selection_owner(self.window, self.selection, CURRENT_TIME)?
            .check()?;
        self.sync()?;
        anyhow::ensure!(self.owner == self.window);
        Ok(())
    }

    fn read(
        &mut self,
        target: Atom,
        limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, &'static str> {
        // A fresh requestor makes aborts safe: a late INCR transfer cannot
        // overwrite the property of a later capture.
        let window = create_requestor(&self.conn, self.root).map_err(|_| READ_FAILED)?;
        let result = self.read_inner(window, target, limit, output);
        let _ = self.conn.destroy_window(window);
        let _ = self.conn.flush();
        result
    }

    fn read_inner(
        &mut self,
        window: Window,
        target: Atom,
        limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, &'static str> {
        self.conn
            .convert_selection(window, self.selection, target, self.property, CURRENT_TIME)
            .map_err(|_| READ_FAILED)?;
        self.conn.flush().map_err(|_| READ_FAILED)?;
        let expires = Instant::now() + TRANSFER_TIMEOUT;
        let event = self.wait_for(expires, |event| match event {
            Event::SelectionNotify(event)
                if event.requestor == window && event.target == target =>
            {
                Some(event)
            }
            _ => None,
        })?;
        if event.property == NONE {
            return Err(READ_FAILED);
        }
        let reply = self.read_property(window, 0)?;
        if reply.type_ != self.incr {
            return self.drain_property(window, reply, limit, output);
        }
        if reply
            .value32()
            .and_then(|mut sizes| sizes.next())
            .is_some_and(|size| size as usize > limit)
        {
            return Err(TOO_LARGE);
        }
        self.delete_property(window)?;
        let mut total = 0;
        let property = self.property;
        loop {
            self.wait_for(expires, |event| match event {
                Event::PropertyNotify(event)
                    if event.window == window
                        && event.atom == property
                        && event.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let reply = self.read_property(window, 0)?;
            let bytes = self.drain_property(window, reply, limit - total, output)?;
            if bytes == 0 {
                return Ok(total);
            }
            total += bytes;
        }
    }

    fn read_property(&self, window: Window, offset: u32) -> Result<GetPropertyReply, &'static str> {
        let reply = self
            .conn
            .get_property(
                false,
                window,
                self.property,
                AtomEnum::ANY,
                offset,
                (CHUNK / 4) as u32,
            )
            .map_err(|_| READ_FAILED)?
            .reply()
            .map_err(|_| READ_FAILED)?;
        if reply.type_ == NONE {
            return Err(READ_FAILED);
        }
        Ok(reply)
    }

    fn drain_property(
        &self,
        window: Window,
        mut reply: GetPropertyReply,
        limit: usize,
        output: &mut dyn Write,
    ) -> Result<usize, &'static str> {
        let mut written = 0;
        loop {
            if reply.value.len() + reply.bytes_after as usize > limit - written {
                return Err(TOO_LARGE);
            }
            output
                .write_all(&reply.value)
                .map_err(|_| "Unable to stage clipboard data.")?;
            written += reply.value.len();
            if reply.bytes_after == 0 {
                self.delete_property(window)?;
                return Ok(written);
            }
            if reply.value.is_empty() {
                return Err(READ_FAILED);
            }
            reply = self.read_property(window, (written / 4) as u32)?;
        }
    }

    fn delete_property(&self, window: Window) -> Result<(), &'static str> {
        self.conn
            .delete_property(window, self.property)
            .map_err(|_| READ_FAILED)?;
        self.conn.flush().map_err(|_| READ_FAILED)
    }

    fn wait_for<T>(
        &mut self,
        expires: Instant,
        matches: impl Fn(Event) -> Option<T>,
    ) -> Result<T, &'static str> {
        loop {
            let remaining = expires.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("The clipboard source did not respond.");
            }
            if let Some(event) = self.conn.poll_for_event().map_err(|_| DISCONNECTED)? {
                // Process unrelated clipboard events even while waiting for a conversion.
                if matches!(
                    event,
                    Event::XfixesSelectionNotify(_) | Event::SelectionRequest(_)
                ) {
                    self.handle(event);
                } else if let Some(value) = matches(event) {
                    return Ok(value);
                }
                continue;
            }
            let mut fds = [PollFd::new(self.conn.stream(), PollFlags::IN)];
            let timeout = Timespec {
                tv_sec: remaining.as_secs() as _,
                tv_nsec: remaining.subsec_nanos().into(),
            };
            poll(&mut fds, Some(&timeout)).map_err(|_| READ_FAILED)?;
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::XfixesSelectionNotify(event) if event.selection == self.selection => {
                self.owner = event.owner;
                self.version = self.version.wrapping_add(1);
                if self.owner != self.window {
                    self.contents.clear();
                    let transfers = self.transfers.keys().copied().collect::<Vec<_>>();
                    for key in transfers {
                        self.finish_transfer(key);
                    }
                }
            }
            Event::SelectionRequest(event) if event.selection == self.selection => {
                let property = if event.property == NONE {
                    event.target
                } else {
                    event.property
                };
                let result = self.serve(event, property);
                let response = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: event.time,
                    requestor: event.requestor,
                    selection: event.selection,
                    target: event.target,
                    property: if result.is_ok() { property } else { NONE },
                };
                let _ = self
                    .conn
                    .send_event(false, event.requestor, EventMask::NO_EVENT, response);
                let _ = self.conn.flush();
            }
            Event::PropertyNotify(event) if event.state == Property::DELETE => {
                let key = (event.window, event.atom);
                if self.send_chunk(key).is_err() {
                    self.finish_transfer(key);
                }
            }
            _ => {}
        }
    }

    fn serve(&mut self, event: SelectionRequestEvent, property: Atom) -> anyhow::Result<()> {
        if event.target == self.targets {
            let mut targets = vec![self.targets];
            targets.extend(self.contents.iter().map(|(atom, _)| *atom));
            self.conn.change_property32(
                PropMode::REPLACE,
                event.requestor,
                property,
                AtomEnum::ATOM,
                &targets,
            )?;
            return Ok(());
        }
        let (_, bytes) = self
            .contents
            .iter()
            .find(|(atom, _)| *atom == event.target)
            .ok_or_else(|| anyhow::anyhow!("Unsupported clipboard format"))?;
        if bytes.len() <= CHUNK {
            self.conn.change_property8(
                PropMode::REPLACE,
                event.requestor,
                property,
                event.target,
                bytes,
            )?;
        } else {
            let key = (event.requestor, property);
            anyhow::ensure!(
                self.transfers.len() < MAX_TRANSFERS && !self.transfers.contains_key(&key)
            );
            self.conn
                .change_window_attributes(
                    event.requestor,
                    &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                )?
                .check()?;
            self.conn.change_property32(
                PropMode::REPLACE,
                event.requestor,
                property,
                self.incr,
                &[bytes.len() as u32],
            )?;
            self.transfers.insert(
                key,
                Transfer {
                    target: event.target,
                    bytes: bytes.clone(),
                    offset: 0,
                    expires: Instant::now() + SERVE_TIMEOUT,
                },
            );
        }
        Ok(())
    }

    fn send_chunk(&mut self, key: (Window, Atom)) -> anyhow::Result<()> {
        let Some(transfer) = self.transfers.get_mut(&key) else {
            return Ok(());
        };
        let end = (transfer.offset + CHUNK).min(transfer.bytes.len());
        self.conn.change_property8(
            PropMode::REPLACE,
            key.0,
            key.1,
            transfer.target,
            &transfer.bytes[transfer.offset..end],
        )?;
        if end == transfer.offset {
            self.finish_transfer(key);
        } else {
            transfer.offset = end;
            transfer.expires = Instant::now() + SERVE_TIMEOUT;
        }
        self.conn.flush()?;
        Ok(())
    }

    fn finish_transfer(&mut self, key: (Window, Atom)) {
        if self.transfers.remove(&key).is_some()
            && !self.transfers.keys().any(|(window, _)| *window == key.0)
        {
            let _ = self.conn.change_window_attributes(
                key.0,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
            );
        }
    }
}

fn create_requestor(conn: &RustConnection, root: Window) -> anyhow::Result<Window> {
    let window = conn.generate_id()?;
    conn.create_window(
        0,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    Ok(window)
}
