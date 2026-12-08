use tauri::AppHandle;

pub fn configured(app: &AppHandle) -> bool {
    cfg!(target_os = "macos")
        && app.config().plugins.0.get("updater").is_some_and(|config| {
            config["pubkey"]
                .as_str()
                .is_some_and(|key| !key.trim().is_empty())
        })
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Installing,
    UpToDate,
    Failed(String),
    Restarting,
}

impl Phase {
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading | Self::Installing | Self::Restarting
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub offered_version: Option<String>,
    pub installed_version: Option<String>,
}

impl Snapshot {
    pub fn can_restart(&self) -> bool {
        self.installed_version.is_some() && !self.phase.busy()
    }
}

pub fn snapshot(app: &AppHandle) -> Snapshot {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        if let Some(updater) = app.try_state::<macos::Coordinator>() {
            return updater.snapshot();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    Snapshot::default()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{path::Path, sync::Mutex, time::Duration};

    use objc2_foundation::{NSFileManager, NSString};
    use serde_json::Value;
    use tauri::{AppHandle, Emitter, Manager};
    use tauri_plugin_updater::UpdaterExt;
    use tokio::sync::watch;
    use tray_core::storage::Store;

    use super::{Phase, Snapshot, snapshot};
    use crate::local_views::{PREFERENCES, locale};
    use crate::settings::{data::Toggle, view};

    const INTERVAL: Duration = Duration::from_secs(30 * 60);
    const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
    const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(5 * 60);

    pub struct Coordinator {
        snapshot: Mutex<Snapshot>,
        periodic: watch::Sender<bool>,
    }

    impl Coordinator {
        fn new(periodic: bool) -> Self {
            Self {
                snapshot: Mutex::default(),
                periodic: watch::channel(periodic).0,
            }
        }

        pub(super) fn snapshot(&self) -> Snapshot {
            self.snapshot.lock().unwrap().clone()
        }

        fn begin_check(&self) -> bool {
            let mut state = self.snapshot.lock().unwrap();
            if state.phase.busy() {
                return false;
            }
            state.phase = Phase::Checking;
            true
        }

        fn set_phase(&self, phase: Phase) {
            self.snapshot.lock().unwrap().phase = phase;
        }
    }

    pub fn start(app: &AppHandle) {
        let periodic = app.state::<Store>().read().is_ok_and(|config| {
            config
                .get(PREFERENCES)
                .is_some_and(|prefs| Toggle::CheckUpdatesInBackground.value(prefs))
        });
        let coordinator = Coordinator::new(periodic);
        let receiver = coordinator.periodic.subscribe();
        app.manage(coordinator);
        request_check(app);
        let app = app.clone();
        tauri::async_runtime::spawn(run_periodically(receiver, INTERVAL, move || {
            request_check(&app)
        }));
    }

    async fn run_periodically(
        mut enabled: watch::Receiver<bool>,
        interval: Duration,
        mut check: impl FnMut(),
    ) {
        loop {
            let active = *enabled.borrow_and_update();
            if !active {
                if enabled.changed().await.is_err() {
                    break;
                }
                continue;
            }
            match tokio::time::timeout(interval, enabled.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => break,
                Err(_) if *enabled.borrow() => check(),
                Err(_) => {}
            }
        }
    }

    pub fn set_periodic(app: &AppHandle, enabled: bool) {
        if let Some(updater) = app.try_state::<Coordinator>() {
            updater.periodic.send_if_modified(|previous| {
                let changed = *previous != enabled;
                *previous = enabled;
                changed
            });
        }
    }

    pub fn request_check(app: &AppHandle) {
        if !app.state::<Coordinator>().begin_check() {
            return;
        }
        publish(app);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = check_and_install(&app).await {
                eprintln!("Tray Link update failed: {error}");
                app.state::<Coordinator>().set_phase(Phase::Failed(error));
                publish(&app);
            }
        });
    }

    async fn check_and_install(app: &AppHandle) -> Result<(), String> {
        let coordinator = app.state::<Coordinator>();
        let installed = coordinator.snapshot().installed_version;
        let update = app
            .updater_builder()
            .timeout(CHECK_TIMEOUT)
            .version_comparator(move |running, release| {
                release.version.pre.is_empty()
                    && release.version
                        > installed
                            .as_deref()
                            .and_then(|version| version.parse().ok())
                            .unwrap_or(running)
            })
            .build()
            .map_err(|error| error.to_string())?
            .check()
            .await
            .map_err(|error| error.to_string())?;
        let Some(mut update) = update else {
            let mut state = coordinator.snapshot.lock().unwrap();
            state.offered_version = None;
            state.phase = Phase::UpToDate;
            drop(state);
            publish(app);
            return Ok(());
        };

        {
            let mut state = coordinator.snapshot.lock().unwrap();
            state.offered_version = Some(update.version.clone());
            state.phase = Phase::Downloading;
        }
        publish(app);
        let executable =
            tauri::process::current_binary(&app.env()).map_err(|error| error.to_string())?;
        check_install_location(&executable)?;
        update.timeout = Some(DOWNLOAD_TIMEOUT);
        let bytes = update
            .download(|_, _| (), || ())
            .await
            .map_err(|error| error.to_string())?;
        coordinator.set_phase(Phase::Installing);
        publish(app);

        let version = update.version.clone();
        tauri::async_runtime::spawn_blocking(move || update.install(bytes))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;

        {
            let mut state = coordinator.snapshot.lock().unwrap();
            state.installed_version = Some(version);
            state.phase = Phase::Idle;
        }
        publish(app);
        Ok(())
    }

    fn check_install_location(executable: &Path) -> Result<(), String> {
        let bundle = executable
            .ancestors()
            .nth(3)
            .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
            .ok_or("Open Tray Link from its installed application bundle to update it.")?;
        let parent = bundle
            .parent()
            .ok_or("Could not locate the application folder.")?;
        let file_manager = NSFileManager::defaultManager();
        if !file_manager.isWritableFileAtPath(&NSString::from_str(&parent.to_string_lossy()))
            || !file_manager.isDeletableFileAtPath(&NSString::from_str(&bundle.to_string_lossy()))
        {
            return Err("Tray Link could not replace the installed app. Move it to a writable Applications folder or update it manually.".into());
        }
        Ok(())
    }

    pub fn restart(app: &AppHandle) -> Result<(), String> {
        let coordinator = app
            .try_state::<Coordinator>()
            .ok_or("Updates are unavailable in this build")?;
        {
            let mut state = coordinator.snapshot.lock().unwrap();
            if !state.can_restart() {
                return Err("An update is not ready to restart".into());
            }
            state.phase = Phase::Restarting;
        }
        app.request_restart();
        Ok(())
    }

    pub fn check_legacy(
        app: &AppHandle,
        store: &Store,
        release: Option<&Value>,
    ) -> Result<(), String> {
        crate::popover::cache_release(store, release, &app.package_info().version.to_string())?;
        app.emit("appUpdateChanged", ())
            .map_err(|error| error.to_string())
    }

    pub fn refresh_tray(app: &AppHandle) {
        let state = snapshot(app);
        if state.installed_version.is_none() {
            return;
        }
        let config = app.state::<Store>().read().ok();
        let language = locale(config.as_ref().and_then(|config| config.get(PREFERENCES)));
        let restart_label = view::text(language, "restartToUpdate");
        if let Err(error) = crate::tray::show_update_ready(app, restart_label, state.can_restart())
        {
            eprintln!("Could not update tray menu: {error}");
        }
    }

    fn publish(app: &AppHandle) {
        refresh_tray(app);
        if let Err(error) = app.emit("appUpdateChanged", ()) {
            eprintln!("Could not refresh update status: {error}");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn coalesces_checks_and_keeps_readiness_after_a_later_failure() {
            let coordinator = Coordinator::new(false);
            assert!(coordinator.begin_check());
            assert!(!coordinator.begin_check());
            {
                let mut state = coordinator.snapshot.lock().unwrap();
                state.installed_version = Some("4.1.0".into());
                state.phase = Phase::Installing;
                assert!(!state.can_restart());
            }
            coordinator.set_phase(Phase::Failed("offline".into()));
            assert!(coordinator.snapshot().can_restart());
            assert!(coordinator.begin_check());
        }

        #[tokio::test(start_paused = true)]
        async fn periodic_checks_follow_the_switch_and_full_interval() {
            let (enabled, receiver) = watch::channel(false);
            let (request, mut requests) = tokio::sync::mpsc::unbounded_channel();
            let task = tokio::spawn(run_periodically(receiver, INTERVAL, move || {
                request.send(()).unwrap();
            }));
            tokio::task::yield_now().await;
            tokio::time::advance(INTERVAL * 2).await;
            assert!(requests.try_recv().is_err());

            enabled.send(true).unwrap();
            tokio::task::yield_now().await;
            tokio::time::advance(INTERVAL - Duration::from_secs(1)).await;
            assert!(requests.try_recv().is_err());
            tokio::time::advance(Duration::from_secs(1)).await;
            requests.recv().await.unwrap();
            tokio::time::advance(INTERVAL).await;
            requests.recv().await.unwrap();

            enabled.send(false).unwrap();
            tokio::task::yield_now().await;
            tokio::time::advance(INTERVAL * 2).await;
            assert!(requests.try_recv().is_err());
            drop(enabled);
            task.await.unwrap();
        }
    }
}

#[cfg(target_os = "macos")]
pub use macos::{check_legacy, refresh_tray, request_check, restart, set_periodic, start};
