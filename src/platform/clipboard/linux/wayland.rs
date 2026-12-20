use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    os::fd::AsFd,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_callback, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols::ext::data_control::v1::client as ext;
use wayland_protocols_wlr::data_control::v1::client as wlr;
use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};

use crate::core::{history::Payload, settings::Settings};

use super::{Formats, OWN_OFFER, READ_FAILED, TOO_LARGE, capture_formats, recognized_offer};

pub(super) const NO_DATA_CONTROL: &str =
    "This Wayland session does not expose a clipboard manager protocol.";
const DISCONNECTED: &str = "Could not communicate with the Wayland clipboard.";

pub(super) struct Board(RefCell<Session>);

struct Session {
    connection: Connection,
    queue: EventQueue<Selection>,
    selection: Selection,
    sync: Option<Arc<AtomicBool>>,
}

#[derive(Default)]
struct Selection {
    version: isize,
    offer: Option<(Offer, Vec<String>)>,
    pending: HashMap<ObjectId, Vec<String>>,
    finished: bool,
}

enum Offer {
    Ext(ext::ext_data_control_offer_v1::ExtDataControlOfferV1),
    Wlr(wlr::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1),
}

impl Drop for Offer {
    fn drop(&mut self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

impl Board {
    pub fn open() -> Result<Self, &'static str> {
        let connection = Connection::connect_to_env().map_err(|_| DISCONNECTED)?;
        let (globals, queue) =
            registry_queue_init::<Selection>(&connection).map_err(|_| DISCONNECTED)?;
        let handle = queue.handle();
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).map_err(|_| DISCONNECTED)?;
        if let Ok(manager) = globals
            .bind::<ext::ext_data_control_manager_v1::ExtDataControlManagerV1, _, _>(
                &handle,
                1..=1,
                (),
            )
        {
            manager.get_data_device(&seat, &handle, ());
            manager.destroy();
        } else if let Ok(manager) = globals
            .bind::<wlr::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1, _, _>(
            &handle,
            1..=2,
            (),
        ) {
            manager.get_data_device(&seat, &handle, ());
            manager.destroy();
        } else {
            return Err(NO_DATA_CONTROL);
        }
        let mut session = Session {
            connection,
            queue,
            selection: Selection::default(),
            sync: None,
        };
        session.sync()?;
        session.selection.version = 0;
        Ok(Self(RefCell::new(session)))
    }

    pub fn version(&self) -> Result<isize, &'static str> {
        let mut session = self.0.borrow_mut();
        session.sync()?;
        if session.selection.finished {
            return Err(DISCONNECTED);
        }
        Ok(session.selection.version)
    }

    pub fn capture(
        &self,
        root: &Path,
        settings: &Settings,
    ) -> Result<Option<Payload>, &'static str> {
        let session = self.0.borrow();
        let Some((offer, formats)) = &session.selection.offer else {
            return Ok(None);
        };
        capture_formats(
            root,
            settings,
            |mime| formats.iter().any(|format| format == mime),
            |mime, limit, output| {
                let (reader, writer) = rustix::pipe::pipe().map_err(|_| READ_FAILED)?;
                match offer {
                    Offer::Ext(offer) => offer.receive(mime.to_owned(), writer.as_fd()),
                    Offer::Wlr(offer) => offer.receive(mime.to_owned(), writer.as_fd()),
                }
                drop(writer);
                session.queue.flush().map_err(|_| DISCONNECTED)?;
                read_offer(File::from(reader), limit, output)
            },
        )
    }

    pub fn write(&self, formats: Formats) -> Result<isize, &'static str> {
        let previous = self.0.borrow().selection.version;
        let text = formats
            .first()
            .is_some_and(|(mime, _)| *mime == super::TEXT[0]);
        let mut sources = formats
            .into_iter()
            .take(if text { 1 } else { usize::MAX })
            .map(|(mime, data)| MimeSource {
                mime_type: MimeType::Specific(mime.into()),
                source: Source::Bytes(Arc::unwrap_or_clone(data).into_boxed_slice()),
            })
            .collect::<Vec<_>>();
        sources.push(MimeSource {
            mime_type: MimeType::Specific(OWN_OFFER.into()),
            source: Source::Bytes(Box::new([1])),
        });
        Options::new()
            .copy_multi(sources)
            .map_err(|_| super::super::payload::WRITE_FAILED)?;
        let expires = Instant::now() + Duration::from_millis(150);
        loop {
            let version = self.version()?;
            if version != previous {
                let own_offer = self
                    .0
                    .borrow()
                    .selection
                    .offer
                    .as_ref()
                    .is_some_and(|(_, formats)| formats.iter().any(|mime| mime == OWN_OFFER));
                return Ok(if own_offer { version } else { previous });
            }
            if Instant::now() >= expires {
                return Err(super::super::payload::WRITE_FAILED);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
}

impl Session {
    fn sync(&mut self) -> Result<(), &'static str> {
        let done = self.sync.get_or_insert_with(|| {
            let done = Arc::new(AtomicBool::new(false));
            self.connection
                .display()
                .sync(&self.queue.handle(), done.clone());
            done
        });
        self.queue.flush().map_err(|_| DISCONNECTED)?;
        let expires = Instant::now() + Duration::from_millis(300);
        loop {
            self.queue
                .dispatch_pending(&mut self.selection)
                .map_err(|_| DISCONNECTED)?;
            if done.load(Ordering::Relaxed) {
                self.sync = None;
                return Ok(());
            }
            if let Some(read) = self.queue.prepare_read() {
                let mut fds = [PollFd::from_borrowed_fd(
                    read.connection_fd(),
                    PollFlags::IN,
                )];
                if poll(&mut fds, Some(&remaining(expires)?)).map_err(|_| DISCONNECTED)? == 0 {
                    return Err(DISCONNECTED);
                }
                read.read().map_err(|_| DISCONNECTED)?;
            }
            remaining(expires)?;
        }
    }
}

fn remaining(expires: Instant) -> Result<Timespec, &'static str> {
    let remaining = expires.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err("The Wayland clipboard did not respond.");
    }
    Ok(Timespec {
        tv_sec: remaining.as_secs() as _,
        tv_nsec: remaining.subsec_nanos().into(),
    })
}

impl Dispatch<wl_callback::WlCallback, Arc<AtomicBool>> for Selection {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        done: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        done.store(true, Ordering::Relaxed);
    }
}

fn read_offer(mut file: File, limit: usize, output: &mut dyn Write) -> Result<usize, &'static str> {
    let expires = Instant::now() + Duration::from_millis(600);
    let mut total = 0;
    let mut chunk = [0; 16 * 1024];
    loop {
        let remaining = expires.saturating_duration_since(Instant::now());
        let timeout = Timespec {
            tv_sec: remaining.as_secs() as _,
            tv_nsec: remaining.subsec_nanos().into(),
        };
        let mut fds = [PollFd::new(&file, PollFlags::IN)];
        if remaining.is_zero() || poll(&mut fds, Some(&timeout)).map_err(|_| READ_FAILED)? == 0 {
            return Err("The clipboard source did not respond.");
        }
        let bytes = file.read(&mut chunk).map_err(|_| READ_FAILED)?;
        if bytes == 0 {
            return Ok(total);
        }
        if bytes > limit - total {
            return Err(TOO_LARGE);
        }
        output
            .write_all(&chunk[..bytes])
            .map_err(|_| "Unable to stage clipboard data.")?;
        total += bytes;
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Selection {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Selection: ignore WlSeat);

macro_rules! data_control {
    ($manager:ident, $device:ident, $device_type:ident, $offer:ident, $offer_type:ident, $variant:ident) => {
        delegate_noop!(Selection: ignore $manager);
        impl Dispatch<$device::$device_type, ()> for Selection {
            wayland_client::event_created_child!(Selection, $device::$device_type, [
                $device::EVT_DATA_OFFER_OPCODE => ($offer::$offer_type, ())
            ]);

            fn event(state: &mut Self, device: &$device::$device_type, event: $device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                match event {
                    $device::Event::Selection { id } => {
                        state.offer = id.map(|offer| {
                            let formats = state.pending.remove(&offer.id()).unwrap_or_default();
                            (Offer::$variant(offer), formats)
                        });
                        state.version = state.version.wrapping_add(1);
                    }
                    $device::Event::PrimarySelection { id: Some(offer) } => {
                        state.pending.remove(&offer.id());
                        offer.destroy();
                    }
                    $device::Event::Finished => {
                        state.finished = true;
                        device.destroy();
                    }
                    _ => {}
                }
            }
        }

        impl Dispatch<$offer::$offer_type, ()> for Selection {
            fn event(state: &mut Self, offer: &$offer::$offer_type, event: $offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                let $offer::Event::Offer { mime_type } = event else { return };
                if recognized_offer(&mime_type) {
                    let formats = state.pending.entry(offer.id()).or_default();
                    if !formats.contains(&mime_type) {
                        formats.push(mime_type);
                    }
                }
            }
        }
    };
}

use ext::{
    ext_data_control_device_v1, ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1,
};
use wlr::{
    zwlr_data_control_device_v1, zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1,
};

data_control!(
    ExtDataControlManagerV1,
    ext_data_control_device_v1,
    ExtDataControlDeviceV1,
    ext_data_control_offer_v1,
    ExtDataControlOfferV1,
    Ext
);
data_control!(
    ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1,
    ZwlrDataControlDeviceV1,
    zwlr_data_control_offer_v1,
    ZwlrDataControlOfferV1,
    Wlr
);
