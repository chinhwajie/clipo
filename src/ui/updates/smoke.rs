use std::{path::PathBuf, time::Instant};

use super::*;

#[test]
#[ignore = "requires an installed fixture and local release server"]
fn install_and_restart() {
    #[cfg(target_os = "windows")]
    {
        use crate::platform::launch_at_login;
        assert!(!launch_at_login::registered().unwrap());
        launch_at_login::register().unwrap();
        assert!(launch_at_login::registered().unwrap());
    }
    let marker = PathBuf::from(std::env::var_os("CLIPO_UPDATE_TEST_MARKER").unwrap());
    let deadline = Instant::now() + Duration::from_secs(90);
    gpui_platform::headless()
        .with_quit_mode(::gpui::QuitMode::Explicit)
        .run(move |cx| {
            cx.set_global(Settings::default());
            initialize(cx);
            cx.set_restart_arguments(
                ["--ignored", "--exact", "ui::updates::smoke::relaunched"]
                    .into_iter()
                    .map(Into::into)
                    .collect(),
            );
            cx.spawn(async move |cx| {
                loop {
                    let finishing = cx.update(|cx| match cx.global::<UpdateStatus>() {
                        UpdateStatus::Downloaded { failed: false, .. } => {
                            install(cx);
                            false
                        }
                        UpdateStatus::Ready(version, _) => {
                            std::fs::write(marker.with_extension("installed"), version.to_string())
                                .unwrap();
                            assert!(restart_if_ready(cx));
                            true
                        }
                        UpdateStatus::Failed
                        | UpdateStatus::Manual { .. }
                        | UpdateStatus::Downloaded { failed: true, .. } => {
                            panic!("{}", cx.global::<UpdateStatus>().description());
                        }
                        _ => false,
                    });
                    if finishing {
                        break;
                    }
                    assert!(Instant::now() < deadline, "Update did not finish in time");
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                }
            })
            .detach();
        });
}

#[test]
#[ignore = "run by the restarted application during the update smoke test"]
fn relaunched() {
    #[cfg(target_os = "windows")]
    updates::remove_previous_executable();

    let marker = PathBuf::from(std::env::var_os("CLIPO_UPDATE_TEST_MARKER").unwrap());
    let pending = marker.with_extension("pid");
    std::fs::write(&pending, std::process::id().to_string()).unwrap();
    std::fs::rename(pending, marker).unwrap();
}
