use super::*;
use crate::core::history::{EntryKind, storage::test_db};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command as Process, Stdio},
    thread,
    time::{Duration, Instant},
};
use url::Url;

struct Owner(Child);

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn gnome_bridge() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|runtime| {
        Path::new(&runtime)
            .join("clipo-gnome-clipboard-v1.sock")
            .exists()
    })
}

fn external_copy(mime: &str, data: &[u8]) -> Owner {
    // In a GNOME session without data-control, a focused GTK test client can
    // provide the same put/get interface and acknowledge selection ownership.
    let helper = std::env::var_os("CLIPO_TEST_GTK_CLIPBOARD");
    let mut process = if let Some(ref helper) = helper {
        let mut process = Process::new(helper);
        process.args(["put", mime]);
        process
    } else if wayland() {
        let mut process = Process::new("wl-copy");
        process.args(["--foreground", "--type", mime]);
        process
    } else {
        let mut process = Process::new("xclip");
        process.args(["-selection", "clipboard", "-in", "-quiet", "-target", mime]);
        process
    };
    let mut owner = Owner(
        process
            .stdin(Stdio::piped())
            .stdout(if helper.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    owner.0.stdin.take().unwrap().write_all(data).unwrap();
    if let Some(stdout) = owner.0.stdout.take() {
        let mut ready = String::new();
        BufReader::new(stdout).read_line(&mut ready).unwrap();
        assert_eq!(ready.trim(), "published");
        return owner;
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if external_contents(mime).as_deref() == Some(data) {
            return owner;
        }
        assert!(
            Instant::now() < deadline,
            "clipboard owner did not publish {mime}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn external_contents(mime: &str) -> Option<Vec<u8>> {
    let mut process = Process::new("timeout");
    process.arg("3");
    if let Some(helper) = std::env::var_os("CLIPO_TEST_GTK_CLIPBOARD") {
        process.arg(helper).args(["get", mime]);
    } else if wayland() {
        process.args(["wl-paste", "--no-newline", "--type", mime]);
    } else {
        process.args(["xclip", "-selection", "clipboard", "-out", "-target", mime]);
    }
    let output = process.output().unwrap();
    output.status.success().then_some(output.stdout)
}

fn assert_external_contents(mime: &str, expected: &[u8]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(actual) = external_contents(mime) {
            assert!(
                actual == expected,
                "{mime}: clipboard payload differed ({} bytes, expected {})",
                actual.len(),
                expected.len()
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "external client could not read {mime}"
        );
    }
}

fn wait(service: &HistoryService, ready: impl Fn(&HistorySnapshot) -> bool) -> HistorySnapshot {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = service.snapshot();
        if ready(&snapshot) {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "{} saved, {} pending, checking={}, warning={:?}",
            snapshot.saved.count,
            snapshot.pending,
            snapshot.checking,
            snapshot.warning
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn start(root: &Path) -> HistoryService {
    let (service, _) = HistoryService::start(root.to_owned(), Settings::default(), None);
    service.check_now();
    let state = wait(&service, |s| !s.checking);
    assert!(state.warning.is_none(), "{:?}", state.warning);
    service
}

fn top_after_check(service: &HistoryService, kind: EntryKind, bytes: usize) -> EntryId {
    service.check_now();
    let snapshot = wait(service, |s| !s.checking);
    let first = snapshot
        .page
        .rows
        .first()
        .expect("most recent copy should already be visible");
    assert_eq!(first.kind, kind);
    assert_eq!(first.byte_count, bytes);
    first.id
}

#[test]
#[ignore = "requires a dedicated Linux X11 or Wayland session with clipboard tools"]
fn linux_clipboard_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let service = start(root.path());
    let mut database = test_db::connect(root.path()).unwrap();
    test_db::execute(&mut database, "BEGIN IMMEDIATE").unwrap();
    let text = format!("Long copy 中文\n{}END", "a".repeat(350 * 1024));
    let text_mime = if wayland() {
        "text/plain;charset=utf-8"
    } else {
        "UTF8_STRING"
    };
    let text_owner = external_copy(text_mime, text.as_bytes());
    let text_id = top_after_check(&service, EntryKind::Text, text.len());
    let pending = service.snapshot();
    assert_eq!(pending.saved.count, 0);
    assert!(pending.pending > 0);
    service.copy(text_id).recv_blocking().unwrap().unwrap();
    assert_external_contents(text_mime, text.as_bytes());
    drop(text_owner);
    test_db::execute(&mut database, "ROLLBACK").unwrap();

    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/clipo-icon.png"
    ));
    let image_owner = external_copy("image/png", bytes);
    let image_id = top_after_check(&service, EntryKind::Image, bytes.len());
    assert!(
        service
            .thumbnail(image_id)
            .recv_blocking()
            .unwrap()
            .unwrap()
            .width()
            <= 384
    );
    service.copy(image_id).recv_blocking().unwrap().unwrap();
    assert_external_contents("image/png", bytes.as_slice());
    drop(image_owner);

    let file = root.path().join("文件 A.png");
    let folder = root.path().join("Folder");
    std::fs::write(&file, bytes).unwrap();
    std::fs::create_dir(&folder).unwrap();
    let urls = [file, folder].map(|p| Url::from_file_path(p).unwrap().to_string());
    let (file_mime, files) = if gnome_bridge() {
        (
            "x-special/gnome-copied-files",
            format!("copy\n{}", urls.join("\n")),
        )
    } else {
        ("text/uri-list", format!("{}\r\n", urls.join("\r\n")))
    };
    let files_owner = external_copy(file_mime, files.as_bytes());
    let files_id = top_after_check(
        &service,
        EntryKind::Files,
        urls.iter().map(String::len).sum(),
    );
    service.copy(files_id).recv_blocking().unwrap().unwrap();
    assert_external_contents(file_mime, files.as_bytes());
    drop(files_owner);
    wait(&service, |s| s.saved.count == 3 && s.pending == 0);

    let oversized = vec![b'x'; crate::core::settings::MIB + 1];
    let oversized_owner = external_copy(text_mime, &oversized);
    service.check_now();
    let unchanged = wait(&service, |s| !s.checking);
    assert_eq!(unchanged.warning, Some("Copy exceeds capture limit."));
    assert_eq!(unchanged.saved.count, 3);
    assert_eq!(unchanged.page.rows[0].id, files_id);
    drop(oversized_owner);
    service.stop().recv_blocking().unwrap();

    let service = start(root.path());
    service.copy(text_id).recv_blocking().unwrap().unwrap();
    assert_external_contents(text_mime, text.as_bytes());
    let recent = wait(&service, |s| {
        s.page.rows.first().is_some_and(|row| row.id == text_id)
    });
    assert_eq!(recent.saved.count, 3);
    service.stop().recv_blocking().unwrap();
}

#[test]
#[ignore = "requires a dedicated Wayland session without a clipboard manager protocol"]
fn linux_wayland_without_data_control_reports_unavailable() {
    const UNSUPPORTED: &str = "This Wayland session does not expose a clipboard manager protocol.";
    assert!(wayland());
    let root = tempfile::tempdir().unwrap();
    let (service, _) = HistoryService::start(root.path().to_owned(), Settings::default(), None);
    service.check_now();
    let snapshot = wait(&service, |s| !s.checking);
    assert_eq!(snapshot.warning, Some(UNSUPPORTED));
    assert_eq!(
        service.copy(EntryId(1)).recv_blocking().unwrap(),
        Err(UNSUPPORTED)
    );
    service.stop().recv_blocking().unwrap();
}
