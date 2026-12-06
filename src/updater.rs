//! Velopack.io cross-platform auto-updater (compatible with any S3/R2/HTTP release feed).

use velopack::{UpdateCheck, UpdateManager, VelopackApp, sources};

/// Current application version baked from `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Must be invoked as the very first call in `main()` so Velopack hooks execute cleanly.
pub fn init_velopack() {
    VelopackApp::build().run();
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    NotConfigured,
    Checking,
    NotInstalled,
    UpToDate,
    Available { target_version: String },
    Downloading,
    Error(String),
}

impl UpdateStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Idle => format!("v{APP_VERSION}"),
            Self::NotConfigured => format!("v{APP_VERSION} — S3 update feed URL not configured"),
            Self::Checking => "Checking for updates...".to_owned(),
            Self::NotInstalled => {
                format!(
                    "v{APP_VERSION} (dev / portable build — updates activate in Velopack install)"
                )
            }
            Self::UpToDate => format!("v{APP_VERSION} — Up to date"),
            Self::Available { target_version } => {
                format!("Update available: v{target_version}")
            }
            Self::Downloading => "Downloading update and restarting...".to_owned(),
            Self::Error(msg) => format!("Update check failed: {msg}"),
        }
    }
}

/// Checks the configured Velopack HTTP/S3 feed for a newer release.
pub fn check_for_updates(feed_url: &str) -> UpdateStatus {
    let feed_url = feed_url.trim();
    if feed_url.is_empty() {
        return UpdateStatus::NotConfigured;
    }

    let source = sources::HttpSource::new(feed_url);
    let manager = match UpdateManager::new(source, None, None) {
        Ok(um) => um,
        Err(err) => {
            let msg = err.to_string();
            if msg.to_lowercase().contains("not installed")
                || msg.to_lowercase().contains("locator")
            {
                return UpdateStatus::NotInstalled;
            }
            return UpdateStatus::Error(msg);
        }
    };

    match manager.check_for_updates() {
        Ok(UpdateCheck::UpdateAvailable(info)) => UpdateStatus::Available {
            target_version: info.TargetFullRelease.Version.clone(),
        },
        Ok(UpdateCheck::NoUpdateAvailable) | Ok(UpdateCheck::RemoteIsEmpty) => {
            UpdateStatus::UpToDate
        }
        Err(err) => UpdateStatus::Error(err.to_string()),
    }
}

/// Downloads the latest release from `feed_url` and restarts into it via Velopack.
pub fn download_and_apply(feed_url: &str) -> Result<(), String> {
    let feed_url = feed_url.trim();
    if feed_url.is_empty() {
        return Err("Update feed URL is empty".to_owned());
    }

    let source = sources::HttpSource::new(feed_url);
    let manager = UpdateManager::new(source, None, None).map_err(|err| err.to_string())?;
    let info = match manager.check_for_updates().map_err(|err| err.to_string())? {
        UpdateCheck::UpdateAvailable(info) => info,
        UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => {
            return Err("No update available".to_owned());
        }
    };

    manager
        .download_updates(&info, None)
        .map_err(|err| err.to_string())?;
    manager
        .apply_updates_and_restart(&info.TargetFullRelease)
        .map_err(|err| err.to_string())?;
    Ok(())
}
