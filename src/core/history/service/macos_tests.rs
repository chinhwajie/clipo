use super::*;
use crate::{
    core::history::{EntryKind, storage::test_db},
    platform::clipboard::Board,
};
use objc2::rc::Retained;
use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use url::Url;

fn test_pasteboard(root: &Path) -> Retained<NSPasteboard> {
    // Derive the board name from the test's unique temp directory so parallel
    // tests always use distinct names when reconnecting from worker threads.
    let suffix = root.file_name().unwrap().to_str().unwrap();
    let name = NSString::from_str(&format!("app.clipo.tests.{suffix}"));
    NSPasteboard::pasteboardWithName(&name)
}

fn wait(service: &HistoryService, ready: impl Fn(&HistorySnapshot) -> bool) -> HistorySnapshot {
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

fn start(root: &Path, name: &str) -> HistoryService {
    let (service, _) =
        HistoryService::start(root.to_owned(), Settings::default(), Some(name.into()));
    service.check_now();
    let state = wait(&service, |s| !s.checking);
    assert!(state.warning.is_none(), "{:?}", state.warning);
    service
}

fn stop(service: HistoryService) {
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
        let board = test_pasteboard(root.path());
        let service = start(root.path(), &board.name().to_string());
        let mut db = test_db::connect(root.path()).unwrap();
        test_db::execute(&mut db, "BEGIN IMMEDIATE").unwrap();
        let timer = Instant::now();
        let mut first_times = Vec::new();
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
            let first = state.page.rows[0].first_copied_ms;
            assert_eq!(first, Some(state.page.rows[0].copied_ms));
            first_times.push(first);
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
        test_db::execute(&mut db, "COMMIT").unwrap();
        service.check_now();
        let saved = wait(&service, |s| {
            !s.checking && s.pending == 0 && s.saved.count == 2
        });
        assert_eq!(saved.page.rows.len(), 2);
        assert!(saved.page.rows[0].row_preview.starts_with("Version 1"));
        for (row, first) in saved.page.rows.iter().zip(first_times.into_iter().rev()) {
            assert_eq!(row.first_copied_ms, first);
            assert!(row.copied_ms >= first.unwrap());
        }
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
        let board = test_pasteboard(root.path());
        let name = board.name().to_string();
        let service = start(root.path(), &name);
        let png = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/clipo-icon.png"
        ));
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
        let Some(Payload::Files(result)) = native
            .capture(root.path(), &Settings::default(), native.version())
            .unwrap()
            .1
            .unwrap()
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
            crate::core::settings::file::load(root.path())
                .unwrap()
                .max_entries,
            1
        );
    });
}

#[test]
fn queue_trims_oldest_without_evicting_the_active_batch() {
    let mut state = HistoryState::new(Settings {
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
        let board = test_pasteboard(root.path());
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
            !crate::core::settings::file::load(root.path())
                .unwrap()
                .save_text
        );
    });
}

#[test]
fn tiff_screenshot_round_trips_without_a_source_file() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = test_pasteboard(root.path());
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

#[test]
fn finder_file_reference_urls_are_captured_and_replayed_as_file_paths() {
    use crate::core::history::file_path;
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::NSPasteboardItem;
    use objc2_foundation::{NSArray, NSURL};

    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("报告 #1.txt");
        let folder = root.path().join("Project folder");
        fs::write(&file, "original file content").unwrap();
        fs::create_dir(&folder).unwrap();
        let references: Vec<_> = [&file, &folder]
            .into_iter()
            .map(|path| {
                let path_url = Url::from_file_path(path).unwrap();
                NSURL::URLWithString(&NSString::from_str(path_url.as_str()))
                    .unwrap()
                    .fileReferenceURL()
                    .unwrap()
                    .absoluteString()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(references.iter().all(|url| url.contains("/.file/id=")));

        let board = test_pasteboard(root.path());
        let native = Board::open(Some(&board.name().to_string()));
        let service = start(root.path(), &board.name().to_string());
        let kind = NSString::from_str("public.file-url");
        let items: Vec<_> = references
            .iter()
            .map(|url| {
                let item = NSPasteboardItem::new();
                assert!(item.setString_forType(&NSString::from_str(url), &kind));
                ProtocolObject::from_retained(item)
            })
            .collect();
        board.clearContents();
        assert!(board.writeObjects(&NSArray::from_retained_slice(&items)));
        service.check_now();
        let captured = wait(&service, |state| {
            !state.checking && state.pending == 0 && state.saved.count == 1
        });
        let entry = &captured.page.rows[0];
        assert_eq!(&*entry.row_preview, "报告 #1.txt +1");
        assert!(!entry.preview.contains("/.file/id="));
        let search = service
            .page(
                i64::MAX as u64,
                "Project folder".into(),
                SearchMode::Contains,
            )
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(search.rows[0].id, entry.id);
        service.copy(entry.id).recv_blocking().unwrap().unwrap();
        let Some(Payload::Files(urls)) = native
            .capture(root.path(), &Settings::default(), native.version())
            .unwrap()
            .1
            .unwrap()
        else {
            panic!("expected native file URLs after replay");
        };
        let actual: Vec<_> = urls
            .iter()
            .map(|url| {
                assert!(!url.contains("/.file/id="));
                file_path(url).unwrap().canonicalize().unwrap()
            })
            .collect();
        assert_eq!(
            actual,
            [file.canonicalize().unwrap(), folder.canonicalize().unwrap()]
        );
        stop(service);
    });
}

#[test]
fn repeated_and_replayed_copies_move_to_the_top_without_duplicates() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = test_pasteboard(root.path());
        let name = board.name().to_string();
        let service = start(root.path(), &name);
        for (value, count) in [("A", 1), ("B", 2)] {
            text(&board, value);
            service.check_now();
            wait(&service, |state| {
                !state.checking && state.pending == 0 && state.saved.count == count
            });
        }
        let labels = |snapshot: &HistorySnapshot| {
            snapshot
                .page
                .rows
                .iter()
                .map(|row| row.row_preview.to_string())
                .collect::<Vec<_>>()
        };
        let original = service.snapshot();
        assert_eq!(labels(&original), ["B", "A"]);
        let a = original.page.rows[1].id;
        let b = original.page.rows[0].id;
        let old_a_order = original.page.rows[1].copy_order;

        let mut db = test_db::connect(root.path()).unwrap();
        test_db::execute(
            &mut db,
            "CREATE TRIGGER reject_reinsert BEFORE INSERT ON payload
                BEGIN SELECT RAISE(ABORT, 'payload rewritten'); END;
             CREATE TRIGGER reject_delete BEFORE DELETE ON payload
                BEGIN SELECT RAISE(ABORT, 'payload deleted'); END;
             CREATE TRIGGER reject_update BEFORE UPDATE ON payload
                BEGIN SELECT RAISE(ABORT, 'payload updated'); END;",
        )
        .unwrap();
        test_db::execute(&mut db, "BEGIN IMMEDIATE").unwrap();
        text(&board, "A");
        service.check_now();
        let pending = wait(&service, |state| !state.checking && state.pending == 1);
        assert_eq!(labels(&pending), ["A", "B"]);
        assert_eq!(pending.page.rows[0].id, a);
        assert!(pending.page.rows[0].copy_order > old_a_order);
        assert_eq!(
            pending.page.rows[0].first_copied_ms,
            original.page.rows[1].first_copied_ms
        );
        let searched = service
            .page(i64::MAX as u64, "A".into(), SearchMode::Contains)
            .recv_blocking()
            .unwrap()
            .unwrap();
        assert_eq!(searched.rows.len(), 1);
        assert_eq!(searched.rows[0].id, pending.page.rows[0].id);
        test_db::execute(&mut db, "COMMIT").unwrap();
        let saved = wait(&service, |state| state.pending == 0);
        assert_eq!(saved.saved.count, 2);
        assert_eq!(labels(&saved), ["A", "B"]);

        service
            .copy(saved.page.rows[1].id)
            .recv_blocking()
            .unwrap()
            .unwrap();
        let moved = wait(&service, |state| {
            state.pending == 0 && labels(state) == ["B", "A"]
        });
        assert_eq!(moved.saved.count, 2);
        assert_eq!(moved.page.rows[0].id, b);
        assert_eq!(moved.page.rows[1].id, a);
        stop(service);

        let service = start(root.path(), &name);
        assert_eq!(labels(&service.snapshot()), ["B", "A"]);
        stop(service);
    });
}

#[test]
fn identical_images_are_kept_and_replay_moves_only_the_selected_record() {
    objc2::rc::autoreleasepool(|_| {
        let root = tempfile::tempdir().unwrap();
        let board = test_pasteboard(root.path());
        let name = board.name().to_string();
        let service = start(root.path(), &name);
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/clipo-icon.png"
        ));
        let format = NSString::from_str("public.png");
        let data = NSData::with_bytes(bytes);
        for count in 1..=2 {
            board.clearContents();
            assert!(board.setData_forType(Some(&data), &format));
            service.check_now();
            wait(&service, |state| {
                !state.checking && state.pending == 0 && state.saved.count == count
            });
        }
        let state = service.snapshot();
        let selected = state.page.rows[1].id;
        let other = state.page.rows[0].id;
        let previous_order = state.page.rows[0].copy_order;
        service.copy(selected).recv_blocking().unwrap().unwrap();
        let replayed =
            wait(&service, |state| {
                state.pending == 0
                    && state.page.rows.first().is_some_and(|entry| {
                        entry.id == selected && entry.copy_order > previous_order
                    })
            });
        assert_eq!(replayed.saved.count, 2);
        assert_eq!(replayed.page.rows[1].id, other);
        assert_eq!(replayed.page.rows[0].id, selected);
        assert_eq!(board.dataForType(&format).unwrap().to_vec(), bytes);
        stop(service);

        let service = start(root.path(), &name);
        let saved = service.snapshot();
        assert_eq!(saved.page.rows[0].id, replayed.page.rows[0].id);
        assert_eq!(saved.page.rows[1].id, other);
        assert_eq!(
            fs::read_dir(root.path().join("objects")).unwrap().count(),
            2
        );
        stop(service);
    });
}
