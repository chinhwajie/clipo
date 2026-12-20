use std::time::Duration;

use gpui::{App, Global};

use crate::{
    core::{
        settings::Settings,
        updates::{self, Update},
    },
    platform::desktop,
};

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub(super) enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Update),
    Failed,
}

impl Global for UpdateStatus {}

impl UpdateStatus {
    pub fn description(&self) -> String {
        match self {
            Self::Idle => "Check GitHub Releases for a new version.".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::UpToDate => "You’re up to date.".into(),
            Self::Available(update) => format!("Version {} is available.", update.version),
            Self::Failed => "Could not check for updates.".into(),
        }
    }

    pub fn download(&self) -> Option<&str> {
        match self {
            Self::Available(update) => Some(&update.installer_url),
            _ => None,
        }
    }

    pub fn checking(&self) -> bool {
        matches!(self, Self::Checking)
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

pub(super) fn check(cx: &mut App) {
    if cx.global::<UpdateStatus>().checking() {
        return;
    }
    *cx.global_mut::<UpdateStatus>() = UpdateStatus::Checking;
    let (sender, receiver) = async_channel::bounded(1);
    let worker = std::thread::Builder::new().name("clipo-update-check".into());
    if worker
        .spawn(move || {
            let _ = sender.try_send(updates::check());
        })
        .is_err()
    {
        *cx.global_mut::<UpdateStatus>() = UpdateStatus::Failed;
        return;
    }

    cx.spawn(async move |cx| {
        let status = match receiver.recv().await {
            Ok(Ok(Some(update))) => UpdateStatus::Available(update),
            Ok(Ok(None)) => UpdateStatus::UpToDate,
            Ok(Err(error)) => {
                eprintln!("Clipo update check failed: {error:#}");
                UpdateStatus::Failed
            }
            Err(_) => UpdateStatus::Failed,
        };
        cx.update(|cx| {
            desktop::indicate_update(matches!(status, UpdateStatus::Available(_)), cx);
            *cx.global_mut::<UpdateStatus>() = status;
        });
    })
    .detach();
}
