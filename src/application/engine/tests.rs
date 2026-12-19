use super::*;
use crate::{application::history::EntryKind, platform::clipboard::Board};
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};
use rusqlite::Connection;
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use url::Url;

fn wait(service: &History, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let timer = Instant::now();
    loop {
        let snapshot = service.snapshot();
        if ready(&snapshot) {
            return snapshot;
        }
        assert!(
            timer.elapsed() < Duration::from_secs(5),
            "timeout: {} pending, {} saved, checking={}, warning={:?}",
            snapshot.pending,
            snapshot.saved.count,
            snapshot.checking,
            snapshot.warning
        );
        thread::sleep(Duration::from_millis(2));
    }
}

fn start(root: &Path, name: &str) -> History {
    let (service, _) = History::start(root.to_owned(), Settings::default(), Some(name.into()));
    service.check_now();
    let state = wait(&service, |s| !s.checking);
    assert!(state.warning.is_none(), "{:?}", state.warning);
    service
}

fn stop(service: History) {
    service.stop().recv_blocking().unwrap();
}

fn text(board: &NSPasteboard, text: &str) {
    board.clearContents();
    assert!(board.setString_forType(
        &NSString::from_str(text),
        &NSString::from_str("public.utf8-plain-text")
    ));
}

#[test]
fn immediate_open_beats_poll_and_stalled_sqlite_commit() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = NSPasteboard::pasteboardWithUniqueName();
        let service = start(root.path(), &board.name().to_string());
        let db = Connection::open(root.path().join("history.sqlite3")).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        let timer = Instant::now();
        for (index, size) in [100 * 1024, MIB].into_iter().enumerate() {
            let prefix = format!("Version {index} 中文");
            let value = format!("{prefix}{}END", "a".repeat(size - prefix.len() - 3));
            text(&board, &value);
            let invoked = Instant::now();
            service.check_now();
            let state = wait(&service, |s| !s.checking && s.pending == index + 1);
            assert!(state.page.rows[0].row_preview.starts_with(&prefix));
            assert_eq!(state.page.rows[0].byte_count, size);
            assert_eq!(state.saved.count, 0);
            eprintln!("{size} bytes, latest row ready in {:?}", invoked.elapsed());
            assert!(invoked.elapsed() < Duration::from_millis(250));
            service
                .copy(state.page.rows[0].id)
                .recv_blocking()
                .unwrap()
                .unwrap();
            assert_eq!(
                board
                    .stringForType(&NSString::from_str("public.utf8-plain-text"))
                    .unwrap()
                    .to_string(),
                value
            );
        }
        thread::sleep(Duration::from_millis(500).saturating_sub(timer.elapsed()));
        db.execute_batch("COMMIT").unwrap();
        service.check_now();
        let saved = wait(&service, |s| {
            !s.checking && s.pending == 0 && s.saved.count == 2
        });
        assert_eq!(saved.page.rows.len(), 2);
        assert!(saved.page.rows[0].row_preview.starts_with("Version 1"));
        stop(service);
        let service = start(root.path(), &board.name().to_string());
        let page = service
            .page(i64::MAX as u64, "END".into(), SearchMode::Contains)
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(page.rows.len(), 2);
        service
            .copy(page.rows[0].id)
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(
            board
                .stringForType(&NSString::from_str("public.utf8-plain-text"))
                .unwrap()
                .to_string()
                .len(),
            MIB
        );
        stop(service);
    });
}

#[test]
fn native_image_and_file_replay_survive_restart_and_retention() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = NSPasteboard::pasteboardWithUniqueName();
        let name = board.name().to_string();
        let service = start(root.path(), &name);
        let png = include_bytes!("../../../assets/clipo-icon.png");
        let format = NSString::from_str("public.png");
        board.clearContents();
        assert!(board.setData_forType(Some(&NSData::with_bytes(png)), &format));
        service.check_now();
        let snapshot = wait(&service, |s| !s.checking && s.saved.count == 1);
        let image = snapshot.page.rows[0].id;
        assert_eq!(snapshot.page.rows[0].kind, EntryKind::Image);
        let thumbnail = service.thumbnail(image).recv_blocking().unwrap().unwrap();
        assert!(thumbnail.width() <= 384);
        let paths = [root.path().join("文件 A.png"), root.path().join("Folder")];
        fs::write(&paths[0], png).unwrap();
        fs::create_dir(&paths[1]).unwrap();
        let urls: Vec<String> = paths
            .iter()
            .map(|p| Url::from_file_path(p).unwrap().into())
            .collect();
        let native = Board::open(Some(&name));
        native.write(&Payload::Files(urls.clone())).unwrap();
        service.check_now();
        let snapshot = wait(&service, |s| !s.checking && s.saved.count == 2);
        let files = snapshot.page.rows[0].id;
        assert_eq!(&*snapshot.page.rows[0].row_preview, "文件 A.png +1");
        stop(service);
        let service = start(root.path(), &name);
        service.copy(image).recv_blocking().unwrap().unwrap();
        assert_eq!(board.dataForType(&format).unwrap().to_vec(), png);
        service.copy(files).recv_blocking().unwrap().unwrap();
        let Some(Payload::Files(result)) = native.read(root.path(), &Settings::default()).unwrap()
        else {
            panic!("native file refs expected")
        };
        assert_eq!(urls, result);
        fs::remove_file(&paths[0]).unwrap();
        let version = native.version();
        assert!(service.copy(files).recv_blocking().unwrap().is_err());
        assert_eq!(version, native.version());
        service.configure(Settings {
            max_entries: 1,
            ..Default::default()
        });
        wait(&service, |s| s.saved.count == 1);
        assert_eq!(
            fs::read_dir(root.path().join("objects")).unwrap().count(),
            0
        );
        stop(service);
        assert_eq!(
            crate::storage::load_settings(root.path())
                .unwrap()
                .max_entries,
            1
        );
    });
}

#[test]
fn queue_trims_oldest_without_evicting_the_active_batch() {
    let mut state = State::new(Settings {
        buffer_mib: 1,
        ..Default::default()
    });
    for id in 1..=4 {
        state.queue.push_back(Arc::new(Capture::new(
            EntryId(id),
            Payload::Text("a".repeat(MIB / 2)),
        )));
        if id == 1 {
            state.batch();
        }
        state.trim_buffer();
    }
    let snapshot = state.snapshot();
    assert_eq!(
        snapshot
            .page
            .rows
            .iter()
            .map(|r| r.id.0)
            .collect::<Vec<_>>(),
        [4, 3, 1]
    );
    assert!(snapshot.warning.is_some());
}

#[test]
fn background_poll_skips_disabled_private_and_oversize_copies() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = NSPasteboard::pasteboardWithUniqueName();
        let name = board.name().to_string();
        text(&board, "existing at launch");
        let service = start(root.path(), &name);
        assert_eq!(service.snapshot().saved.count, 0);
        text(&board, "file:///tmp/hello.txt");
        let state = wait(&service, |s| s.saved.count == 1);
        assert_eq!(state.page.rows[0].kind, EntryKind::Text);
        text(&board, &"x".repeat(MIB + 1));
        service.check_now();
        let state = wait(&service, |s| !s.checking);
        assert!(state.warning.is_some());
        assert_eq!(state.page.rows.len(), 1);
        text(&board, "hidden");
        assert!(board.setString_forType(
            &NSString::from_str("1"),
            &NSString::from_str("org.nspasteboard.ConcealedType")
        ));
        service.check_now();
        assert_eq!(wait(&service, |s| !s.checking).page.rows.len(), 1);
        service.configure(Settings {
            save_text: false,
            ..Default::default()
        });
        text(&board, "disabled");
        service.check_now();
        assert_eq!(wait(&service, |s| !s.checking).page.rows.len(), 1);
        stop(service);
        assert!(
            !crate::storage::load_settings(root.path())
                .unwrap()
                .save_text
        );
    });
}

#[test]
fn tiff_screenshot_round_trips_without_a_source_file() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = NSPasteboard::pasteboardWithUniqueName();
        let service = start(root.path(), &board.name().to_string());
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(800, 600)
            .write_to(&mut bytes, image::ImageFormat::Tiff)
            .unwrap();
        let data = bytes.into_inner();
        let format = NSString::from_str("public.tiff");
        board.clearContents();
        assert!(board.setData_forType(Some(&NSData::with_bytes(&data)), &format));
        service.check_now();
        let snapshot = wait(&service, |s| !s.checking && s.saved.count == 1);
        let id = snapshot.page.rows[0].id;
        assert_eq!(
            service
                .thumbnail(id)
                .recv_blocking()
                .unwrap()
                .unwrap()
                .dimensions(),
            (384, 288)
        );
        board.clearContents();
        service.copy(id).recv_blocking().unwrap().unwrap();
        assert_eq!(board.dataForType(&format).unwrap().to_vec(), data);
        service.check_now();
        assert_eq!(wait(&service, |s| !s.checking).page.rows.len(), 1);
        stop(service);
    });
}
