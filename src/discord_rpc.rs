//! Cross-platform Discord Rich Presence worker (Windows named pipes, macOS & Linux Unix sockets).
//!
//! Uses `ActivityType::Listening` + `StatusDisplayType::Details` + live start/end timestamps
//! to show a Spotify-style "Listening to <track>" status on the user's Discord profile.

use std::sync::mpsc as std_mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, Button, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc as _, DiscordIpcClient};
use tokio::sync::watch;

const RECONNECT_INTERVAL: Duration = Duration::from_secs(5);

/// Normalized track metadata sent to Discord Rich Presence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceTrack {
    /// Song title (shown as the primary "Listening to ..." text).
    pub title: String,
    /// Artist name or requester line.
    pub subtitle: String,
    /// Optional cover image URL (`https://...`) or Discord asset key.
    pub cover_url: Option<String>,
    /// Hover tooltip for the cover art.
    pub cover_tooltip: String,
    /// Optional external link (YouTube / Spotify) for the action button.
    pub track_url: Option<String>,
    /// Current playback position in milliseconds.
    pub position_ms: Option<i64>,
    /// Total track duration in milliseconds.
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscordRpcStatus {
    Disabled,
    MissingAppId,
    WaitingForDiscord,
    Connected { activity_summary: Option<String> },
}

impl DiscordRpcStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Disabled => "Disabled".to_owned(),
            Self::MissingAppId => "Set Discord Application ID".to_owned(),
            Self::WaitingForDiscord => "Waiting for Discord desktop client...".to_owned(),
            Self::Connected {
                activity_summary: Some(summary),
            } => format!("Connected — Listening: {summary}"),
            Self::Connected {
                activity_summary: None,
            } => "Connected (idle)".to_owned(),
        }
    }
}

enum RpcCmd {
    Configure { enabled: bool, app_id: String },
    SetTrack(Option<PresenceTrack>),
}

/// Cloneable handle to the background Discord Rich Presence worker thread.
#[derive(Clone)]
pub struct DiscordRpcService {
    tx: std_mpsc::Sender<RpcCmd>,
    status_rx: watch::Receiver<DiscordRpcStatus>,
}

impl DiscordRpcService {
    pub fn spawn(initial_enabled: bool, initial_app_id: String) -> Self {
        let initial_status = if !initial_enabled {
            DiscordRpcStatus::Disabled
        } else if initial_app_id.trim().is_empty() {
            DiscordRpcStatus::MissingAppId
        } else {
            DiscordRpcStatus::WaitingForDiscord
        };

        let (tx, rx) = std_mpsc::channel();
        let (status_tx, status_rx) = watch::channel(initial_status);

        let _ = std::thread::Builder::new()
            .name("twir-discord-rpc".to_owned())
            .spawn(move || {
                run_rpc_thread(rx, status_tx, initial_enabled, initial_app_id);
            });

        Self { tx, status_rx }
    }

    pub fn configure(&self, enabled: bool, app_id: String) {
        let _ = self.tx.send(RpcCmd::Configure { enabled, app_id });
    }

    pub fn set_track(&self, track: Option<PresenceTrack>) {
        let _ = self.tx.send(RpcCmd::SetTrack(track));
    }

    pub fn status(&self) -> DiscordRpcStatus {
        self.status_rx.borrow().clone()
    }
}

fn run_rpc_thread(
    rx: std_mpsc::Receiver<RpcCmd>,
    status_tx: watch::Sender<DiscordRpcStatus>,
    mut enabled: bool,
    mut app_id: String,
) {
    let mut client: Option<DiscordIpcClient> = None;
    let mut desired_track: Option<PresenceTrack> = None;
    let mut published_track: Option<PresenceTrack> = None;

    loop {
        if enabled && !app_id.trim().is_empty() {
            if client.is_none() {
                let mut ipc = DiscordIpcClient::new(app_id.trim());
                if ipc.connect().is_ok() {
                    tracing::info!("connected to local Discord IPC");
                    client = Some(ipc);
                    published_track = None;
                    let _ = status_tx.send(DiscordRpcStatus::Connected {
                        activity_summary: None,
                    });
                } else {
                    let _ = status_tx.send(DiscordRpcStatus::WaitingForDiscord);
                }
            }

            if let Some(ipc) = client.as_mut()
                && published_track != desired_track
            {
                let result = match desired_track.as_ref() {
                    Some(track) => push_track_activity(ipc, track),
                    None => ipc.clear_activity().map_err(|e| e.to_string()),
                };

                match result {
                    Ok(()) => {
                        published_track = desired_track.clone();
                        let summary = desired_track
                            .as_ref()
                            .map(|t| format!("{} — {}", t.title, t.subtitle));
                        let _ = status_tx.send(DiscordRpcStatus::Connected {
                            activity_summary: summary,
                        });
                    }
                    Err(err) => {
                        tracing::debug!(error = %err, "Discord IPC write failed; will reconnect");
                        let _ = ipc.close();
                        client = None;
                        published_track = None;
                        let _ = status_tx.send(DiscordRpcStatus::WaitingForDiscord);
                    }
                }
            }
        } else {
            if let Some(mut ipc) = client.take() {
                let _ = ipc.clear_activity();
                let _ = ipc.close();
            }
            published_track = None;
            let status = if !enabled {
                DiscordRpcStatus::Disabled
            } else {
                DiscordRpcStatus::MissingAppId
            };
            let _ = status_tx.send(status);
        }

        match rx.recv_timeout(RECONNECT_INTERVAL) {
            Ok(cmd) => match cmd {
                RpcCmd::Configure {
                    enabled: next_enabled,
                    app_id: next_app_id,
                } => {
                    let id_changed = app_id.trim() != next_app_id.trim();
                    enabled = next_enabled;
                    app_id = next_app_id;
                    if (!enabled || id_changed)
                        && let Some(mut ipc) = client.take()
                    {
                        let _ = ipc.clear_activity();
                        let _ = ipc.close();
                        published_track = None;
                    }
                }
                RpcCmd::SetTrack(track) => {
                    desired_track = track;
                }
            },
            Err(std_mpsc::RecvTimeoutError::Timeout) => {}
            Err(std_mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(mut ipc) = client.take() {
                    let _ = ipc.clear_activity();
                    let _ = ipc.close();
                }
                break;
            }
        }
    }
}

fn push_track_activity(ipc: &mut DiscordIpcClient, track: &PresenceTrack) -> Result<(), String> {
    let details = clamp_discord_field(&track.title, 128);
    let state = clamp_discord_field(&track.subtitle, 128);
    let tooltip = clamp_discord_field(&track.cover_tooltip, 128);

    let mut activity = Activity::new()
        .activity_type(ActivityType::Listening)
        .status_display_type(StatusDisplayType::Details)
        .name("Twir")
        .details(&details)
        .state(&state);

    if let Some((start_secs, end_secs)) = compute_timestamps(track.position_ms, track.duration_ms) {
        activity = activity.timestamps(Timestamps::new().start(start_secs).end(end_secs));
    }

    if let Some(cover) = track.cover_url.as_deref().filter(|s| !s.is_empty()) {
        activity = activity.assets(Assets::new().large_image(cover).large_text(&tooltip));
    }

    let button_url = track
        .track_url
        .as_deref()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    if let Some(url) = button_url {
        activity = activity.buttons(vec![Button::new("Open Track", url)]);
    }

    ipc.set_activity(activity).map_err(|err| err.to_string())
}

/// Computes Unix-second start/end timestamps for Discord's live listening progress bar.
pub fn compute_timestamps(
    position_ms: Option<i64>,
    duration_ms: Option<i64>,
) -> Option<(i64, i64)> {
    let duration = duration_ms.filter(|&d| d > 1_000)?;
    let position = position_ms.unwrap_or(0).clamp(0, duration);
    let now_ms = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis(),
    )
    .ok()?;
    let start_secs = (now_ms - position) / 1_000;
    let end_secs = (now_ms + (duration - position)) / 1_000;
    if end_secs <= start_secs {
        return None;
    }
    Some((start_secs, end_secs))
}

/// Discord requires presence strings to be 2..=max_chars characters long.
pub fn clamp_discord_field(value: &str, max_chars: usize) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return "Twir".to_owned();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    if out.chars().count() < 2 {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_fields_and_timestamps_respect_limits() {
        assert_eq!(clamp_discord_field("", 128), "Twir");
        assert_eq!(clamp_discord_field("A", 128), "A ");
        assert_eq!(clamp_discord_field(&"x".repeat(200), 128).len(), 128);

        let (start, end) = compute_timestamps(Some(30_000), Some(180_000)).unwrap_or((0, 0));
        assert!(end - start >= 179 && end - start <= 181);
        assert!(compute_timestamps(Some(0), Some(0)).is_none());
    }
}
