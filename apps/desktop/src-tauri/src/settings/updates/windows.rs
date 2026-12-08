use std::{sync::Mutex, time::Duration};

use tauri::{AppHandle, Emitter, Manager, async_runtime};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::watch;
use tray_core::storage::Store;

use super::{
    INTERVAL, Phase, Snapshot, UpdateFailure, download_failure, run_periodically, should_install,
};
use crate::local_views::{PREFERENCES, locale};
use crate::settings::data::Toggle;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
struct Staging {
    status: Snapshot,
    package: Option<(Update, Vec<u8>)>,
}

pub(super) struct Coordinator {
    staging: Mutex<Staging>,
    periodic: watch::Sender<bool>,
}

impl Coordinator {
    pub(super) fn snapshot(&self) -> Snapshot {
        self.staging.lock().unwrap().status.clone()
    }
}

fn background_enabled(app: &AppHandle) -> bool {
    app.state::<Store>().read().is_ok_and(|config| {
        config
            .get(PREFERENCES)
            .is_some_and(|prefs| Toggle::CheckUpdatesInBackground.value(prefs))
    })
}

pub fn start(app: &AppHandle) {
    let (periodic, receiver) = watch::channel(background_enabled(app));
    app.manage(Coordinator {
        staging: Mutex::default(),
        periodic,
    });
    request_check(app);
    let app = app.clone();
    async_runtime::spawn(run_periodically(receiver, INTERVAL, move || {
        request_check(&app)
    }));
}

pub fn sync_preferences(app: &AppHandle) {
    if let Some(coordinator) = app.try_state::<Coordinator>() {
        let enabled = background_enabled(app);
        coordinator.periodic.send_if_modified(|previous| {
            let changed = *previous != enabled;
            *previous = enabled;
            changed
        });
    }
    sync_tray(app);
}

pub fn request_check(app: &AppHandle) {
    let coordinator = app.state::<Coordinator>();
    {
        let mut staging = coordinator.staging.lock().unwrap();
        if staging.status.phase.busy() {
            return;
        }
        staging.status.phase = Phase::Checking;
    }
    publish(app);
    let app = app.clone();
    async_runtime::spawn(async move {
        if let Err((failure, error)) = check_and_stage(&app).await {
            eprintln!("Tray Link update failed: {error}");
            app.state::<Coordinator>()
                .staging
                .lock()
                .unwrap()
                .status
                .phase = Phase::Failed(failure);
            publish(&app);
        }
    });
}

async fn check_and_stage(app: &AppHandle) -> Result<(), (UpdateFailure, String)> {
    let coordinator = app.state::<Coordinator>();
    let staged = coordinator
        .snapshot()
        .ready_version
        .and_then(|version| version.parse().ok());
    let update = app
        .updater_builder()
        .timeout(REQUEST_TIMEOUT)
        .version_comparator(move |running, release| {
            should_install(&running, staged.as_ref(), &release.version)
        })
        // This hook runs before ShellExecute succeeds. Keep the current UI usable if launch fails.
        .on_before_exit(|| {})
        .build()
        .map_err(|error| (UpdateFailure::Check, error.to_string()))?
        .check()
        .await
        .map_err(|error| (UpdateFailure::Check, error.to_string()))?;

    let Some(update) = update else {
        let mut staging = coordinator.staging.lock().unwrap();
        staging.status.offered_version = None;
        staging.status.phase = Phase::UpToDate;
        drop(staging);
        publish(app);
        return Ok(());
    };

    if update.download_url.scheme() != "https" {
        return Err((
            UpdateFailure::Download,
            "The update download must use HTTPS".into(),
        ));
    }
    {
        let mut staging = coordinator.staging.lock().unwrap();
        staging.status.offered_version = Some(update.version.clone());
        staging.status.phase = Phase::Downloading;
    }
    publish(app);
    let bytes = update
        .download(|_, _| (), || ())
        .await
        .map_err(|error| (download_failure(&error), error.to_string()))?;
    {
        let mut staging = coordinator.staging.lock().unwrap();
        staging.status.ready_version = Some(update.version.clone());
        staging.status.phase = Phase::Idle;
        staging.package = Some((update, bytes));
    }
    publish(app);
    Ok(())
}

pub fn restart(app: &AppHandle) -> Result<(), String> {
    let coordinator = app
        .try_state::<Coordinator>()
        .ok_or("Updates are unavailable in this build")?;
    let package = {
        let mut staging = coordinator.staging.lock().unwrap();
        if !staging.status.can_restart() {
            return Err("No verified update is ready".into());
        }
        let package = staging
            .package
            .take()
            .ok_or("No verified update is ready")?;
        staging.status.phase = Phase::Restarting;
        package
    };
    // On Windows this launches NSIS and exits only when launching the installer succeeds.
    let result = package.0.install(&package.1);
    if let Err(error) = result {
        {
            let mut staging = coordinator.staging.lock().unwrap();
            staging.package = Some(package);
            staging.status.phase = Phase::Failed(UpdateFailure::Install);
        }
        publish(app);
        return Err(error.to_string());
    }
    Ok(())
}

fn publish(app: &AppHandle) {
    if super::snapshot(app).ready_version.is_some() {
        sync_tray(app);
    }
    let _ = app.emit("appUpdateChanged", ());
}

fn sync_tray(app: &AppHandle) {
    let config = app.state::<Store>().read().ok();
    let language = locale(config.as_ref().and_then(|data| data.get(PREFERENCES)));
    if let Err(error) = crate::tray::refresh_menu(app, language, &super::snapshot(app)) {
        eprintln!("Could not update the tray: {error}");
    }
}
