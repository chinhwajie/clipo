pub(super) mod gpui;
#[cfg(target_os = "linux")]
pub(super) mod gtk;

use std::{path::PathBuf, time::Duration};

use ::gpui::{App, Global};
use async_channel::Sender;
use semver::Version;

use crate::{
    core::{
        settings::Settings,
        updates::{self, DownloadedUpdate, Update},
    },
    platform::desktop,
};

#[cfg(all(test, any(target_os = "windows", target_os = "linux")))]
mod smoke;

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub(super) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Downloading(Version),
    Installing(Version),
    Downloaded {
        package: DownloadedUpdate,
        target: PathBuf,
        failed: bool,
    },
    Ready(Version, PathBuf),
    Manual {
        update: Update,
        failed: bool,
    },
    Failed,
}

impl Global for UpdateStatus {}

type UpdateAction = (&'static str, fn(&mut App));

impl UpdateStatus {
    fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(_) | Self::Installing(_)
        )
    }

    pub fn description(&self) -> String {
        match self {
            Self::Idle => "Check for a new version of Clipo.".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::UpToDate => "You’re up to date.".into(),
            Self::Downloading(version) => format!("Downloading version {version}…"),
            Self::Installing(version) => format!("Installing version {version}…"),
            Self::Downloaded { failed: true, .. } => "Installation failed. Try again.".into(),
            Self::Downloaded { package, .. } => {
                format!("Version {} is ready to install.", package.update.version)
            }
            Self::Ready(version, _) => format!("Restart to use version {version}."),
            Self::Manual { failed: true, .. } => {
                "Could not install the update automatically.".into()
            }
            Self::Manual { update, .. } => format!("Version {} is available.", update.version),
            Self::Failed => "Could not check for updates.".into(),
        }
    }

    pub fn can_check(&self) -> bool {
        matches!(
            self,
            Self::Idle | Self::UpToDate | Self::Manual { .. } | Self::Failed
        )
    }

    pub fn action(&self) -> Option<UpdateAction> {
        match self {
            Self::Downloaded { .. } => Some(("Install Update", install)),
            Self::Ready(..) => Some(("Restart Now", |cx| {
                restart_if_ready(cx);
            })),
            Self::Manual { .. } => Some(("Download", open_download)),
            _ => None,
        }
    }
}

pub(super) fn initialize(cx: &mut App) {
    cx.set_global(UpdateStatus::default());

    let mut automatic = cx.global::<Settings>().auto_check_updates;
    cx.observe_global::<Settings>(move |cx| {
        let enabled = cx.global::<Settings>().auto_check_updates;
        if enabled && !automatic {
            check(cx);
        }
        automatic = enabled;
    })
    .detach();

    cx.spawn(async move |cx| {
        let mut delay = FIRST_CHECK_DELAY;
        loop {
            cx.background_executor().timer(delay).await;
            cx.update(|cx| {
                if cx.global::<Settings>().auto_check_updates {
                    check(cx);
                }
            });
            delay = AUTO_CHECK_INTERVAL;
        }
    })
    .detach();
}

pub(crate) fn check_for_updates(cx: &mut App) {
    check(cx);
    super::show_about(cx);
}

pub(crate) fn open_update_from_tray(cx: &mut App) {
    if !restart_if_ready(cx) {
        check_for_updates(cx);
    }
}

pub(super) fn check(cx: &mut App) {
    if !cx.global::<UpdateStatus>().can_check() {
        return;
    }
    set_status(UpdateStatus::Checking, cx);
    run_worker(cx, |sender| {
        let update = match updates::check() {
            Ok(Some(update)) => update,
            Ok(None) => return UpdateStatus::UpToDate,
            Err(error) => {
                eprintln!("Clipo update check failed: {error:#}");
                return UpdateStatus::Failed;
            }
        };
        let target = match updates::install_target() {
            Ok(target) if update.can_download() => target,
            _ => {
                return UpdateStatus::Manual {
                    update,
                    failed: false,
                };
            }
        };
        let _ = sender.try_send(UpdateStatus::Downloading(update.version.clone()));
        let package = match update.download() {
            Ok(package) => package,
            Err(error) => {
                eprintln!("Clipo update download failed: {error:#}");
                return UpdateStatus::Manual {
                    update,
                    failed: true,
                };
            }
        };

        if cfg!(target_os = "linux") {
            UpdateStatus::Downloaded {
                package,
                target,
                failed: false,
            }
        } else {
            let _ = sender.try_send(UpdateStatus::Installing(package.update.version.clone()));
            install_package(package, target, InstallFailure::ManualDownload)
        }
    });
}

fn install(cx: &mut App) {
    let status = cx.global_mut::<UpdateStatus>();
    if !matches!(status, UpdateStatus::Downloaded { .. }) {
        return;
    }
    let UpdateStatus::Downloaded {
        package, target, ..
    } = std::mem::take(status)
    else {
        unreachable!();
    };
    set_status(UpdateStatus::Installing(package.update.version.clone()), cx);
    run_worker(cx, move |_| {
        install_package(package, target, InstallFailure::Retry)
    });
}

enum InstallFailure {
    Retry,
    ManualDownload,
}

fn install_package(
    package: DownloadedUpdate,
    target: PathBuf,
    failure: InstallFailure,
) -> UpdateStatus {
    match package.install(&target) {
        Ok(path) => UpdateStatus::Ready(package.update.version, path),
        Err(error) => {
            eprintln!("Clipo update installation failed: {error:#}");
            match failure {
                InstallFailure::Retry => UpdateStatus::Downloaded {
                    package,
                    target,
                    failed: true,
                },
                InstallFailure::ManualDownload => UpdateStatus::Manual {
                    update: package.update,
                    failed: true,
                },
            }
        }
    }
}

pub(super) fn restart_if_ready(cx: &mut App) -> bool {
    let UpdateStatus::Ready(_, path) = cx.global::<UpdateStatus>() else {
        return false;
    };
    cx.set_restart_path(path.clone());
    cx.restart();
    true
}

fn open_download(cx: &mut App) {
    if let UpdateStatus::Manual { update, .. } = cx.global::<UpdateStatus>() {
        cx.open_url(&update.installer_url.clone());
    }
}

fn set_status(status: UpdateStatus, cx: &mut App) {
    let menu_label = match &status {
        UpdateStatus::Ready(..) => "Restart to Update",
        UpdateStatus::Downloaded { .. } | UpdateStatus::Manual { .. } => "Update Available…",
        _ => "Check for Updates…",
    };
    desktop::update_menu_label(menu_label, cx);
    *cx.global_mut::<UpdateStatus>() = status;
}

fn run_worker(
    cx: &mut App,
    work: impl FnOnce(&Sender<UpdateStatus>) -> UpdateStatus + Send + 'static,
) {
    let (sender, receiver) = async_channel::unbounded();
    let worker = std::thread::Builder::new().name("clipo-update".into());
    if let Err(error) = worker.spawn(move || {
        let status = work(&sender);
        let _ = sender.try_send(status);
    }) {
        eprintln!("Clipo could not start its update worker: {error}");
        set_status(UpdateStatus::Failed, cx);
        return;
    }

    cx.spawn(async move |cx| {
        while let Ok(status) = receiver.recv().await {
            let finished = !status.is_busy();
            cx.update(|cx| set_status(status, cx));
            if finished {
                return;
            }
        }
        cx.update(|cx| set_status(UpdateStatus::Failed, cx));
    })
    .detach();
}
