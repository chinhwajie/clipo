mod workers;

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex, MutexGuard, mpsc},
};

use super::{
    history::{Capture, EntryId, EntrySummary, PAGE, Page, Payload},
    settings::{MIB, SearchMode, Settings},
};
use crate::storage::Stats;
use async_channel::{Receiver, Sender};

type Reply<T> = Result<T, &'static str>;
type Response<T> = Receiver<Reply<T>>;

enum Command {
    Check(u64),
    Copy(EntryId, Sender<Reply<()>>),
    Stop,
}

struct Query {
    before: u64,
    text: String,
    mode: SearchMode,
    result: Sender<Reply<Page>>,
}

struct Preview(EntryId, Sender<Reply<image::RgbaImage>>);

struct Requests {
    input: mpsc::Receiver<Command>,
    queries: mpsc::Receiver<Query>,
    previews: mpsc::Receiver<Preview>,
}

pub(crate) struct Snapshot {
    pub page: Page,
    pub saved: Stats,
    pub buffered: usize,
    pub staged: usize,
    pub checking: bool,
    pub pending: usize,
    pub warning: Option<&'static str>,
}

struct State {
    settings: Settings,
    settings_changed: bool,
    request: u64,
    checked: u64,
    reading: bool,
    queue: VecDeque<Arc<Capture>>,
    writing: Vec<Arc<Capture>>,
    saved: Stats,
    recent: Vec<EntrySummary>,
    warning: Option<&'static str>,
    write_error: Option<&'static str>,
    stopping: bool,
}

impl State {
    fn new(settings: Settings) -> Self {
        Self {
            settings,
            settings_changed: false,
            request: 0,
            checked: 0,
            reading: false,
            queue: VecDeque::new(),
            writing: Vec::new(),
            saved: Stats::default(),
            recent: Vec::new(),
            warning: None,
            write_error: None,
            stopping: false,
        }
    }

    fn pending(&self) -> impl DoubleEndedIterator<Item = &Arc<Capture>> {
        self.writing.iter().chain(self.queue.iter())
    }

    fn usage<'a>(entries: impl Iterator<Item = &'a Arc<Capture>>) -> (usize, usize) {
        entries.fold((0, 0), |(memory, disk), e| {
            let n = e.summary.byte_count;
            match e.payload {
                Payload::Image { .. } => (memory, disk + n),
                _ => (memory + n, disk),
            }
        })
    }

    fn trim_buffer(&mut self) {
        // An active transaction has its own bounded batch. Never cancel a commit
        // or delete saved history when the input queue runs out of space.
        while !self.queue.is_empty() {
            let (memory, disk) = Self::usage(self.queue.iter());
            if self.queue.len() <= 32
                && memory <= self.settings.buffer_mib * MIB
                && disk <= 128 * MIB
            {
                break;
            }
            self.queue.pop_front();
            self.warning = Some("Buffer full · oldest pending copy dropped");
        }
    }

    fn snapshot(&self) -> Snapshot {
        let mut rows: Vec<_> = self
            .pending()
            .rev()
            .map(|capture| capture.summary.clone())
            .collect();
        let pending = rows.len();
        rows.extend(
            self.recent
                .iter()
                .take(PAGE.saturating_sub(pending))
                .cloned(),
        );
        let (buffered, staged) = Self::usage(self.pending());
        Snapshot {
            page: Page {
                more: self.saved.count + pending > PAGE,
                rows,
            },
            saved: self.saved,
            buffered,
            staged,
            pending,
            checking: self.reading || self.checked != self.request,
            warning: self.write_error.or(self.warning),
        }
    }

    fn batch(&mut self) {
        let mut bytes = 0;
        while let Some(entry) = self.queue.front() {
            if !self.writing.is_empty()
                && (self.writing.len() >= 16 || bytes + entry.summary.byte_count > MIB)
            {
                break;
            }
            bytes += entry.summary.byte_count;
            self.writing.push(self.queue.pop_front().unwrap());
        }
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    changed: Sender<()>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    fn notify(&self) {
        let _ = self.changed.try_send(());
    }
    fn pending(&self, id: EntryId) -> Option<Arc<Capture>> {
        self.lock().pending().find(|e| e.summary.id == id).cloned()
    }
}

#[derive(Clone)]
pub(crate) struct History {
    shared: Arc<Shared>,
    commands: mpsc::Sender<Command>,
    queries: mpsc::Sender<Query>,
    previews: mpsc::Sender<Preview>,
    stopped: Receiver<()>,
}

impl History {
    pub fn start(root: PathBuf, settings: Settings, board: Option<String>) -> (Self, Receiver<()>) {
        let (changed, events) = async_channel::bounded(1);
        let (commands, input) = mpsc::channel();
        let (queries, pages) = mpsc::channel();
        let (previews, images) = mpsc::channel();
        let requests = Requests {
            input,
            queries: pages,
            previews: images,
        };
        let (done, stopped) = async_channel::bounded(1);
        let shared = Arc::new(Shared {
            state: Mutex::new(State::new(settings)),
            wake: Condvar::new(),
            changed,
        });
        let service = Self {
            shared: shared.clone(),
            commands,
            queries,
            previews,
            stopped,
        };
        #[cfg(target_os = "macos")]
        let initial = crate::platform::clipboard::Board::open(board.as_deref()).version();
        #[cfg(target_os = "windows")]
        let initial = crate::platform::clipboard::version();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let initial = 0;
        std::thread::spawn(move || {
            if let Err(error) = workers::run(&root, shared.clone(), requests, board, initial) {
                eprintln!("Clipo storage unavailable: {error}");
                let mut state = shared.lock();
                state.write_error = Some("History unavailable · check storage or another instance");
                state.checked = state.request;
                state.stopping = true;
                shared.notify();
            }
            let _ = done.try_send(());
        });
        (service, events)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().snapshot()
    }

    pub fn check_now(&self) {
        let mut state = self.shared.lock();
        if state.stopping {
            return;
        }
        state.request += 1;
        let _ = self.commands.send(Command::Check(state.request));
        self.shared.notify();
    }

    pub fn configure(&self, settings: Settings) {
        let mut state = self.shared.lock();
        if state.settings == settings {
            return;
        }
        state.settings = settings;
        state.settings_changed = true;
        state.trim_buffer();
        self.shared.wake.notify_one();
        self.shared.notify();
    }

    pub fn page(&self, before: u64, text: String, mode: SearchMode) -> Response<Page> {
        let (result, rx) = async_channel::bounded(1);
        let _ = self.queries.send(Query {
            before,
            text,
            mode,
            result,
        });
        rx
    }

    pub fn thumbnail(&self, id: EntryId) -> Response<image::RgbaImage> {
        let (result, rx) = async_channel::bounded(1);
        let _ = self.previews.send(Preview(id, result));
        rx
    }

    pub fn copy(&self, id: EntryId) -> Response<()> {
        let (result, rx) = async_channel::bounded(1);
        let _ = self.commands.send(Command::Copy(id, result));
        rx
    }

    pub fn stop(&self) -> Receiver<()> {
        let _ = self.commands.send(Command::Stop);
        self.stopped.clone()
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
