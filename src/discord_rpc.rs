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
/// Minimum drift (in seconds) of the computed track start timestamp before re-sending
/// `SET_ACTIVITY` to Discord IPC (prevents hitting Discord's 5-per-20s IPC rate limit).
const TIMESTAMP_DRIFT_TOLERANCE_SECS: i64 = 3;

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

#[derive(Debug, Clone, PartialEq, Eq)]
struct PublishedActivity {
    title: String,
    subtitle: String,
    cover_url: Option<String>,
    cover_tooltip: String,
    track_url: Option<String>,
    duration_ms: Option<i64>,
    start_secs: Option<i64>,
}

impl PublishedActivity {
    fn from_track(track: &PresenceTrack, timestamps: Option<(i64, i64)>) -> Self {
        Self {
            title: track.title.clone(),
            subtitle: track.subtitle.clone(),
            cover_url: track.cover_url.clone(),
            cover_tooltip: track.cover_tooltip.clone(),
            track_url: track.track_url.clone(),
            duration_ms: track.duration_ms,
            start_secs: timestamps.map(|(start, _)| start),
        }
    }

    fn needs_update(&self, next: &Self) -> bool {
        if self.title != next.title
            || self.subtitle != next.subtitle
            || self.cover_url != next.cover_url
            || self.cover_tooltip != next.cover_tooltip
            || self.track_url != next.track_url
            || self.duration_ms != next.duration_ms
        {
            return true;
        }
        match (self.start_secs, next.start_secs) {
            (Some(a), Some(b)) => (a - b).abs() > TIMESTAMP_DRIFT_TOLERANCE_SECS,
            (None, None) => false,
            _ => true,
        }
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
    let mut published: Option<PublishedActivity> = None;

    loop {
        if enabled && !app_id.trim().is_empty() {
            if client.is_none() {
                let mut ipc = DiscordIpcClient::new(app_id.trim());
                if ipc.connect().is_ok() {
                    tracing::info!("connected to local Discord IPC");
                    client = Some(ipc);
                    published = None;
                    let _ = status_tx.send(DiscordRpcStatus::Connected {
                        activity_summary: None,
                    });
                } else {
                    let _ = status_tx.send(DiscordRpcStatus::WaitingForDiscord);
                }
            }

            if let Some(ipc) = client.as_mut() {
                let next_snapshot = desired_track.as_ref().map(|track| {
                    let ts = compute_timestamps(track.position_ms, track.duration_ms);
                    (track, ts, PublishedActivity::from_track(track, ts))
                });
                let should_push = match (&published, &next_snapshot) {
                    (None, None) => false,
                    (Some(_), None) | (None, Some(_)) => true,
                    (Some(prev), Some((_, _, next))) => prev.needs_update(next),
                };

                if should_push {
                    let result = match next_snapshot.as_ref() {
                        Some((track, ts, _)) => push_track_activity(ipc, track, *ts),
                        None => ipc.clear_activity().map_err(|e| e.to_string()),
                    };

                    match result {
                        Ok(()) => {
                            published = next_snapshot.as_ref().map(|(_, _, snap)| snap.clone());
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
                            published = None;
                            let _ = status_tx.send(DiscordRpcStatus::WaitingForDiscord);
                        }
                    }
                }
            }
        } else {
            if let Some(mut ipc) = client.take() {
                let _ = ipc.clear_activity();
                let _ = ipc.close();
            }
            published = None;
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
                        published = None;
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

fn push_track_activity(
    ipc: &mut DiscordIpcClient,
    track: &PresenceTrack,
    timestamps: Option<(i64, i64)>,
) -> Result<(), String> {
    let details = clamp_discord_field(&track.title, 128);
    let state = clamp_discord_field(&track.subtitle, 128);
    let tooltip = clamp_discord_field(&track.cover_tooltip, 128);

    let mut activity = Activity::new()
        .activity_type(ActivityType::Listening)
        .status_display_type(StatusDisplayType::Details)
        .name("Twir")
        .details(&details)
        .state(&state);

    if let Some((start_secs, end_secs)) = timestamps {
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

    #[test]
    fn published_activity_ignores_small_timestamp_jitter_but_detects_seeks() {
        let track = PresenceTrack {
            title: "Doomed".to_owned(),
            subtitle: "Requested by Viewer".to_owned(),
            cover_url: Some("https://i.ytimg.com/vi/abc/hqdefault.jpg".to_owned()),
            cover_tooltip: "Twir Song Requests".to_owned(),
            track_url: Some("https://youtu.be/abc".to_owned()),
            position_ms: Some(10_000),
            duration_ms: Some(240_000),
        };
        let a = PublishedActivity::from_track(&track, Some((1_700_000_000, 1_700_000_240)));
        let b = PublishedActivity::from_track(&track, Some((1_700_000_002, 1_700_000_242)));
        let seeked = PublishedActivity::from_track(&track, Some((1_700_000_015, 1_700_000_255)));

        assert!(!a.needs_update(&b));
        assert!(a.needs_update(&seeked));
    }
}
