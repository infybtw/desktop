//! Velopack.io cross-platform auto-updater (GitHub Releases by default; compatible with any HTTP/S3 feed override).

use velopack::{UpdateCheck, UpdateManager, VelopackApp, sources};

/// Current application version baked from `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Canonical GitHub repository hosting official Twir Desktop releases and update feeds.
pub const RELEASE_REPOSITORY: &str = "twirapp/desktop";

/// Default Velopack release source URL (GitHub Releases).
pub const DEFAULT_RELEASE_REPOSITORY_URL: &str = "https://github.com/twirapp/desktop";

/// Returns the public GitHub Releases page for the latest release.
pub fn latest_release_page_url() -> String {
    format!("{DEFAULT_RELEASE_REPOSITORY_URL}/releases/latest")
}

/// Returns the public GitHub Release page for a specific version (e.g. `0.1.0` -> `.../releases/tag/v0.1.0`).
pub fn release_page_url(version: &str) -> String {
    let tag = version.trim().trim_start_matches('v');
    format!("{DEFAULT_RELEASE_REPOSITORY_URL}/releases/tag/v{tag}")
}

/// Returns the GitHub REST API endpoint for a specific version's release notes/changelog.
#[allow(dead_code)]
pub fn release_notes_api_url(version: &str) -> String {
    let tag = version.trim().trim_start_matches('v');
    format!("https://api.github.com/repos/{RELEASE_REPOSITORY}/releases/tags/v{tag}")
}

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
    Available {
        target_version: String,
        #[allow(dead_code)]
        release_notes: Option<String>,
    },
    Downloading,
    Error(String),
}

impl UpdateStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Idle => format!("v{APP_VERSION}"),
            Self::NotConfigured => format!("v{APP_VERSION} — update feed URL not configured"),
            Self::Checking => "Checking for updates...".to_owned(),
            Self::NotInstalled => {
                format!(
                    "v{APP_VERSION} (dev / portable build — updates activate in Velopack install)"
                )
            }
            Self::UpToDate => format!("v{APP_VERSION} — Up to date"),
            Self::Available { target_version, .. } => {
                format!("Update available: v{target_version}")
            }
            Self::Downloading => "Downloading update and restarting...".to_owned(),
            Self::Error(msg) => format!("Update check failed: {msg}"),
        }
    }

    pub fn changelog_url(&self) -> String {
        match self {
            Self::Available { target_version, .. } => release_page_url(target_version),
            _ => latest_release_page_url(),
        }
    }
}

fn build_update_source(feed_url: &str) -> Result<sources::AutoSource, String> {
    let trimmed = feed_url.trim();
    if trimmed.is_empty() {
        return Err("Update feed URL is empty".to_owned());
    }
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && let Err(err) = url::Url::parse(trimmed)
    {
        return Err(format!("Invalid update feed URL: {err}"));
    }
    Ok(sources::AutoSource::new(trimmed))
}

/// Checks the configured Velopack source (GitHub Releases by default) for a newer release.
pub fn check_for_updates(feed_url: &str) -> UpdateStatus {
    let feed_url = feed_url.trim();
    if feed_url.is_empty() {
        return UpdateStatus::NotConfigured;
    }

    let source = match build_update_source(feed_url) {
        Ok(source) => source,
        Err(err) => return UpdateStatus::Error(err),
    };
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
        Ok(UpdateCheck::UpdateAvailable(info)) => {
            let notes = info.TargetFullRelease.NotesMarkdown.trim();
            UpdateStatus::Available {
                target_version: info.TargetFullRelease.Version.clone(),
                release_notes: (!notes.is_empty()).then(|| notes.to_owned()),
            }
        }
        Ok(UpdateCheck::NoUpdateAvailable) | Ok(UpdateCheck::RemoteIsEmpty) => {
            UpdateStatus::UpToDate
        }
        Err(err) => UpdateStatus::Error(err.to_string()),
    }
}

/// Downloads the latest release from `feed_url` and restarts into it via Velopack.
pub fn download_and_apply(feed_url: &str) -> Result<(), String> {
    let source = build_update_source(feed_url)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_urls_format_cleanly() {
        assert_eq!(
            latest_release_page_url(),
            "https://github.com/twirapp/desktop/releases/latest"
        );
        assert_eq!(
            release_page_url("0.2.0"),
            "https://github.com/twirapp/desktop/releases/tag/v0.2.0"
        );
        assert_eq!(
            release_page_url("v0.2.0"),
            "https://github.com/twirapp/desktop/releases/tag/v0.2.0"
        );
        assert_eq!(
            release_notes_api_url("0.2.0"),
            "https://api.github.com/repos/twirapp/desktop/releases/tags/v0.2.0"
        );
    }

    #[test]
    fn changelog_url_targets_available_version() {
        assert_eq!(
            UpdateStatus::Idle.changelog_url(),
            "https://github.com/twirapp/desktop/releases/latest"
        );
        assert_eq!(
            UpdateStatus::Available {
                target_version: "0.3.1".to_owned(),
                release_notes: None,
            }
            .changelog_url(),
            "https://github.com/twirapp/desktop/releases/tag/v0.3.1"
        );
    }
}
