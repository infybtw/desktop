//! Persistent application configuration and OAuth token storage.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use chrono::{DateTime, Utc};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::hotkeys::HotkeyConfig;

/// Default Twir base URL. Can be overridden via `.env` / `TWIR_ORIGIN` or in Settings.
pub const DEFAULT_TWIR_ORIGIN: &str = "https://twir.app";

/// Default Twir origin baked at build time (via `.env` or `TWIR_ORIGIN`).
pub const COMPILED_TWIR_ORIGIN: Option<&str> = option_env!("TWIR_ORIGIN");

/// Default Twir OAuth client ID baked at build time (via `.env` or `TWIR_OAUTH_CLIENT_ID`).
pub const COMPILED_OAUTH_CLIENT_ID: Option<&str> = option_env!("TWIR_OAUTH_CLIENT_ID");

/// Default Discord Application ID baked at build time (via `.env` or `TWIR_DISCORD_APP_ID`).
pub const COMPILED_DISCORD_APP_ID: Option<&str> = option_env!("TWIR_DISCORD_APP_ID");

/// Default Velopack S3/HTTP feed URL baked at build time (via `.env` or `TWIR_UPDATE_URL`).
pub const COMPILED_UPDATE_URL: Option<&str> = option_env!("TWIR_UPDATE_URL");

fn env_or_compiled(key: &str, compiled: Option<&str>) -> Option<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            compiled
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned)
        })
}

/// Which music source drives Discord Rich Presence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceSource {
    /// Prefer active Song Requests playback; fall back to Twir Now Playing (Spotify/Last.fm/VK/Trula).
    #[default]
    Auto,
    /// Only show active YouTube Song Requests playback.
    SongRequests,
    /// Only show Twir Now Playing overlay sources (Spotify, Last.fm, VK, Trula).
    NowPlaying,
}

impl PresenceSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto (SR -> Now Playing)",
            Self::SongRequests => "Song Requests only",
            Self::NowPlaying => "Twir Now Playing only",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::SongRequests,
            Self::SongRequests => Self::NowPlaying,
            Self::NowPlaying => Self::Auto,
        }
    }
}

/// Cached profile metadata for the signed-in Twir user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedUserProfile {
    pub id: Option<String>,
    pub channel_id: Option<Uuid>,
    pub platform: String,
    pub login: String,
    pub display_name: String,
    pub avatar: Option<String>,
    #[serde(default)]
    pub is_live: bool,
}

/// User-editable application configuration persisted in the OS config directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Twir origin (e.g. `https://twir.app`).
    pub twir_origin: String,
    /// Public OAuth client ID registered in Twir Dashboard -> Applications.
    pub oauth_client_id: String,
    /// Optional Twir channel UUID (used for `X-Channel-ID` and Now Playing polling).
    pub channel_id: Option<Uuid>,
    /// Optional channel display label (e.g. resolved Twitch login).
    pub channel_label: Option<String>,
    /// Last fetched profile of the signed-in user (shown immediately on launch).
    pub cached_profile: Option<CachedUserProfile>,
    /// Whether this desktop app outputs Song Requests YouTube audio locally.
    pub local_audio_enabled: bool,
    /// Whether native GPU video frames are rendered inside the Player card (requires `ffmpeg`).
    pub video_enabled: bool,
    /// Optional OS audio output device name (`None` = system default).
    pub audio_output_device: Option<String>,
    /// Local volume multiplier (0..=100), kept in sync with Twir SR volume.
    pub volume: u8,
    /// Optional custom path to the `yt-dlp` binary; auto-detected from PATH if empty.
    pub ytdlp_path: String,
    /// Discord Rich Presence enabled toggle.
    pub discord_rpc_enabled: bool,
    /// Discord Application ID used for Rich Presence IPC.
    pub discord_app_id: String,
    /// Source selection for Discord Rich Presence.
    pub presence_source: PresenceSource,
    /// Optional Velopack HTTP/S3 update feed URL.
    pub update_feed_url: String,
    /// Global desktop hotkeys configuration.
    #[serde(default)]
    pub hotkeys: HotkeyConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            twir_origin: env_or_compiled("TWIR_ORIGIN", COMPILED_TWIR_ORIGIN)
                .unwrap_or_else(|| DEFAULT_TWIR_ORIGIN.to_owned()),
            oauth_client_id: env_or_compiled("TWIR_OAUTH_CLIENT_ID", COMPILED_OAUTH_CLIENT_ID)
                .unwrap_or_default(),
            channel_id: None,
            channel_label: None,
            cached_profile: None,
            local_audio_enabled: true,
            video_enabled: true,
            audio_output_device: None,
            volume: 50,
            ytdlp_path: String::new(),
            discord_rpc_enabled: true,
            discord_app_id: env_or_compiled("TWIR_DISCORD_APP_ID", COMPILED_DISCORD_APP_ID)
                .unwrap_or_default(),
            presence_source: PresenceSource::Auto,
            update_feed_url: env_or_compiled("TWIR_UPDATE_URL", COMPILED_UPDATE_URL)
                .unwrap_or_default(),
            hotkeys: HotkeyConfig::default(),
        }
    }
}

impl AppConfig {
    /// Returns the build-time or runtime-env Discord Application ID (not user-editable).
    pub fn resolved_discord_app_id(&self) -> String {
        env_or_compiled("TWIR_DISCORD_APP_ID", COMPILED_DISCORD_APP_ID).unwrap_or_default()
    }

    /// Returns the build-time or runtime-env Velopack update feed URL (not user-editable).
    pub fn resolved_update_feed_url(&self) -> String {
        env_or_compiled("TWIR_UPDATE_URL", COMPILED_UPDATE_URL).unwrap_or_default()
    }

    /// Fills any empty connection/app IDs from runtime env or build-time `.env` defaults.
    pub fn apply_compiled_defaults(&mut self) {
        if self.twir_origin.trim().is_empty() {
            self.twir_origin = env_or_compiled("TWIR_ORIGIN", COMPILED_TWIR_ORIGIN)
                .unwrap_or_else(|| DEFAULT_TWIR_ORIGIN.to_owned());
        }
        if self.oauth_client_id.trim().is_empty()
            && let Some(id) = env_or_compiled("TWIR_OAUTH_CLIENT_ID", COMPILED_OAUTH_CLIENT_ID)
        {
            self.oauth_client_id = id;
        }
        self.discord_app_id = self.resolved_discord_app_id();
        self.update_feed_url = self.resolved_update_feed_url();
    }
    /// Returns the normalized Twir origin without a trailing slash.
    pub fn normalized_origin(&self) -> String {
        let trimmed = self.twir_origin.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            DEFAULT_TWIR_ORIGIN.to_owned()
        } else {
            trimmed.to_owned()
        }
    }
}

/// Stored OAuth tokens (redacted in `Debug` output).
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub scope: String,
    pub expires_at: DateTime<Utc>,
}

impl std::fmt::Debug for StoredTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredTokens")
            .field("scope", &self.scope)
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl StoredTokens {
    /// Returns `true` when the access token is expired or will expire within 60 seconds.
    pub fn needs_refresh(&self) -> bool {
        Utc::now() + chrono::Duration::seconds(60) >= self.expires_at
    }
}

/// File-backed store for [`AppConfig`] and [`StoredTokens`].
#[derive(Debug, Clone)]
pub struct AppStore {
    config_dir: PathBuf,
    data_dir: PathBuf,
}

impl AppStore {
    /// Opens the default platform config/data directories for `twir-desktop`.
    pub fn open_default() -> Result<Self> {
        let dirs = ProjectDirs::from("app", "twir", "twir-desktop")
            .context("could not determine platform configuration directory")?;
        Self::from_dirs(
            dirs.config_dir().to_path_buf(),
            dirs.data_local_dir().to_path_buf(),
        )
    }

    /// Creates a store rooted at explicit directories (used in tests).
    pub fn from_dirs(config_dir: PathBuf, data_dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&config_dir)
            .with_context(|| format!("create config dir {}", config_dir.display()))?;
        fs::create_dir_all(&data_dir)
            .with_context(|| format!("create data dir {}", data_dir.display()))?;
        Ok(Self {
            config_dir,
            data_dir,
        })
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir.join("config.json")
    }

    pub fn tokens_path(&self) -> PathBuf {
        self.data_dir.join("tokens.json")
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
    }

    pub fn media_cache_dir(&self) -> PathBuf {
        self.data_dir.join("media_cache")
    }

    pub fn load_config(&self) -> AppConfig {
        let path = self.config_path();
        let mut cfg = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str(&raw) {
                Ok(cfg) => cfg,
                Err(err) => {
                    tracing::warn!(error = %err, path = %path.display(), "invalid config.json, using defaults");
                    AppConfig::default()
                }
            },
            Err(_) => AppConfig::default(),
        };
        cfg.apply_compiled_defaults();
        cfg
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<()> {
        let json = serde_json::to_string_pretty(config).context("serialize config")?;
        write_atomic(&self.config_path(), json.as_bytes(), false)
    }

    pub fn load_tokens(&self) -> Option<StoredTokens> {
        let path = self.tokens_path();
        let raw = fs::read_to_string(&path).ok()?;
        match serde_json::from_str(&raw) {
            Ok(tokens) => Some(tokens),
            Err(err) => {
                tracing::warn!(error = %err, path = %path.display(), "invalid tokens.json, ignoring");
                None
            }
        }
    }

    /// Atomically replaces the stored token pair (required by Twir refresh-token rotation).
    pub fn save_tokens(&self, tokens: &StoredTokens) -> Result<()> {
        let json = serde_json::to_string_pretty(tokens).context("serialize tokens")?;
        write_atomic(&self.tokens_path(), json.as_bytes(), true)
    }

    pub fn clear_tokens(&self) -> Result<()> {
        let path = self.tokens_path();
        if path.exists() {
            fs::remove_file(&path)
                .with_context(|| format!("remove token file {}", path.display()))?;
        }
        Ok(())
    }
}

fn write_atomic(path: &Path, bytes: &[u8], secret: bool) -> Result<()> {
    let parent = path
        .parent()
        .context("target path has no parent directory")?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        Uuid::new_v4()
    ));

    write_file_with_perms(&tmp, bytes, secret)?;
    fs::rename(&tmp, path).with_context(|| format!("atomically replace {}", path.display()))?;
    Ok(())
}

#[cfg(unix)]
fn write_file_with_perms(path: &Path, bytes: &[u8], secret: bool) -> Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;

    let mode = if secret { 0o600 } else { 0o644 };
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn write_file_with_perms(path: &Path, bytes: &[u8], _secret: bool) -> Result<()> {
    use std::io::Write as _;

    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .with_context(|| format!("create {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn config_and_tokens_roundtrip() -> Result<()> {
        let dir = tempdir()?;
        let store = AppStore::from_dirs(dir.path().join("cfg"), dir.path().join("data"))?;

        let cfg = AppConfig {
            oauth_client_id: "client-123".to_owned(),
            discord_app_id: "1234567890".to_owned(),
            volume: 75,
            hotkeys: HotkeyConfig {
                play_pause: "MediaPlayPause".to_owned(),
                ..HotkeyConfig::default()
            },
            ..AppConfig::default()
        };
        store.save_config(&cfg)?;
        let loaded = store.load_config();
        assert_eq!(loaded.oauth_client_id, "client-123");
        // Discord App ID and Update Feed URL always come from build-time / env configuration.
        assert_eq!(loaded.discord_app_id, loaded.resolved_discord_app_id());
        assert_eq!(loaded.update_feed_url, loaded.resolved_update_feed_url());
        assert_eq!(loaded.volume, 75);
        assert_eq!(loaded.hotkeys.play_pause, "MediaPlayPause");
        assert!(loaded.hotkeys.enabled);

        let tokens = StoredTokens {
            access_token: "at_secret".to_owned(),
            refresh_token: "rt_secret".to_owned(),
            scope: "song_requests:edit".to_owned(),
            expires_at: Utc::now() + chrono::Duration::hours(1),
        };
        store.save_tokens(&tokens)?;
        let loaded_tokens = store.load_tokens().context("expected stored tokens")?;
        assert_eq!(loaded_tokens.access_token, "at_secret");
        assert!(!loaded_tokens.needs_refresh());

        store.clear_tokens()?;
        assert!(store.load_tokens().is_none());
        Ok(())
    }
}
