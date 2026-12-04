use serde_json::Value;
use tauri::AppHandle;

pub fn configured(app: &AppHandle) -> bool {
    cfg!(target_os = "macos")
        && app.config().plugins.0.get("updater").is_some_and(|config| {
            config["pubkey"]
                .as_str()
                .is_some_and(|key| !key.trim().is_empty())
        })
}

pub fn signed_version(updater: &Value, configured: bool) -> Option<&str> {
    if configured {
        updater["signedVersion"].as_str()
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use serde_json::{Value, json};
    use tauri::{AppHandle, Emitter, Manager};
    use tauri_plugin_updater::{Update, UpdaterExt};
    use tray_core::storage::Store;

    use super::configured;
    use crate::popover::data::date;

    async fn latest(app: &AppHandle) -> Result<Option<Update>, String> {
        app.updater()
            .map_err(|error| error.to_string())?
            .check()
            .await
            .map_err(|error| error.to_string())
    }

    pub fn check_on_launch(app: &AppHandle) {
        if configured(app) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = check(&app, &app.state::<Store>(), None).await {
                    eprintln!("Could not check for updates: {error}");
                }
            });
        }
    }

    pub fn cache_legacy_release(
        app: &AppHandle,
        store: &Store,
        release: Option<&Value>,
    ) -> Result<(), String> {
        if !configured(app) {
            crate::popover::cache_release(store, release, &app.package_info().version.to_string())?;
            notify_settings(app)?;
        }
        Ok(())
    }

    pub async fn check(
        app: &AppHandle,
        store: &Store,
        release: Option<&Value>,
    ) -> Result<(), String> {
        if !configured(app) {
            return cache_legacy_release(app, store, release);
        }
        let update = latest(app).await?;
        store.edit(|config| {
            let updater = config
                .entry("app-updater-state")
                .or_insert_with(|| json!({}));
            if !updater.is_object() {
                *updater = json!({});
            }
            updater["lastCheckedAt"] = json!(date());
            updater["signedVersion"] = json!(update.as_ref().map(|update| &update.version));
            if let Some(update) = update {
                updater["latestVersion"] = json!(update.version);
                updater["releasePageUrl"] =
                    json!("https://github.com/thejoaov/tray-link/releases/latest");
            }
            Ok(())
        })?;
        notify_settings(app)
    }

    fn notify_settings(app: &AppHandle) -> Result<(), String> {
        app.emit("appUpdateChanged", ())
            .map_err(|error| error.to_string())
    }

    pub async fn install(app: &AppHandle, store: &Store) -> Result<(), String> {
        if !configured(app) {
            return Err("Signed updates are unavailable in this build".into());
        }
        let config = store.read()?;
        let expected = config
            .get("app-updater-state")
            .and_then(|state| super::signed_version(state, true))
            .ok_or("Check for an update before installing")?;
        let update = latest(app)
            .await?
            .filter(|update| update.version == expected)
            .ok_or("The available version changed. Check for updates again.")?;

        update
            .download_and_install(|_, _| (), || ())
            .await
            .map_err(|error| error.to_string())?;
        app.restart();
    }
}

#[cfg(target_os = "macos")]
pub use macos::{cache_legacy_release, check, check_on_launch, install};
