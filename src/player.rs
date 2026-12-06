//! Native cross-platform YouTube audio player without WebView.
//!
//! Resolves direct audio stream URLs via `yt-dlp` (system PATH or locally managed binary)
//! and streams/decodes them natively with `stream-download` + `rodio` (Symphonia).

use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use rodio::{Decoder, DeviceSinkBuilder, Player};
use stream_download::process::{ProcessStream, ProcessStreamParams, YtDlpCommand};
use stream_download::storage::temp::TempStorageProvider;
use stream_download::{Settings as StreamSettings, StreamDownload};
use tokio::sync::{mpsc, watch};

const AUDIO_POLL_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackStatus {
    Idle,
    Loading(String),
    Playing,
    Paused,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct PlayerSnapshot {
    pub video_id: Option<String>,
    pub status: PlaybackStatus,
    pub position_secs: f64,
    pub volume: u8,
    pub ytdlp_path: Option<PathBuf>,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            video_id: None,
            status: PlaybackStatus::Idle,
            position_secs: 0.0,
            volume: 50,
            ytdlp_path: None,
        }
    }
}

/// Asynchronous events emitted by the native audio engine.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    TrackFinished { video_id: String },
    TrackFailed { video_id: String, reason: String },
}

enum AudioThreadCmd {
    PlayStream {
        video_id: String,
        stream: StreamDownload<TempStorageProvider>,
        start_position: Duration,
        volume: f32,
    },
    Pause,
    Resume,
    Stop,
    SetVolume(f32),
    Seek(Duration),
}

enum ControlCmd {
    Play {
        video_id: String,
        start_position_secs: f64,
    },
    Pause,
    Resume,
    Stop,
    SetVolume(u8),
    Seek(f64),
    SetYtdlpOverride(String),
    RefreshYtdlp,
}

/// Handle to the background native YouTube audio engine.
#[derive(Clone)]
pub struct NativeAudioPlayer {
    tx: mpsc::UnboundedSender<ControlCmd>,
    snapshot_rx: watch::Receiver<PlayerSnapshot>,
}

impl NativeAudioPlayer {
    /// Spawns the audio thread and async stream loader on `rt`.
    pub fn spawn(
        rt: &tokio::runtime::Handle,
        bin_dir: PathBuf,
        initial_volume: u8,
        initial_ytdlp_override: String,
    ) -> (Self, mpsc::UnboundedReceiver<PlayerEvent>) {
        let initial_ytdlp = locate_ytdlp(&initial_ytdlp_override, &bin_dir);
        let initial_snapshot = PlayerSnapshot {
            volume: initial_volume.min(100),
            ytdlp_path: initial_ytdlp.clone(),
            ..PlayerSnapshot::default()
        };

        let (snapshot_tx, snapshot_rx) = watch::channel(initial_snapshot);
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (ctrl_tx, ctrl_rx) = mpsc::unbounded_channel();
        let (audio_tx, audio_rx) = std_mpsc::channel::<AudioThreadCmd>();

        // Dedicated OS thread for rodio's MixerDeviceSink (which is !Send on some OSes).
        let audio_snapshot_tx = snapshot_tx.clone();
        let audio_event_tx = event_tx.clone();
        let _ = std::thread::Builder::new()
            .name("twir-audio".to_owned())
            .spawn(move || {
                run_audio_thread(audio_rx, audio_snapshot_tx, audio_event_tx);
            });

        rt.spawn(run_control_loop(
            ctrl_rx,
            audio_tx,
            snapshot_tx,
            event_tx,
            bin_dir,
            initial_volume.min(100),
            initial_ytdlp_override,
        ));

        (
            Self {
                tx: ctrl_tx,
                snapshot_rx,
            },
            event_rx,
        )
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn play(&self, video_id: String, start_position_secs: f64) {
        let _ = self.tx.send(ControlCmd::Play {
            video_id,
            start_position_secs,
        });
    }

    pub fn pause(&self) {
        let _ = self.tx.send(ControlCmd::Pause);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(ControlCmd::Resume);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(ControlCmd::Stop);
    }

    pub fn set_volume(&self, volume: u8) {
        let _ = self.tx.send(ControlCmd::SetVolume(volume.min(100)));
    }

    pub fn seek(&self, position_secs: f64) {
        let _ = self.tx.send(ControlCmd::Seek(position_secs.max(0.0)));
    }

    pub fn set_ytdlp_override(&self, path: String) {
        let _ = self.tx.send(ControlCmd::SetYtdlpOverride(path));
    }

    pub fn refresh_ytdlp(&self) {
        let _ = self.tx.send(ControlCmd::RefreshYtdlp);
    }
}

async fn run_control_loop(
    mut ctrl_rx: mpsc::UnboundedReceiver<ControlCmd>,
    audio_tx: std_mpsc::Sender<AudioThreadCmd>,
    snapshot_tx: watch::Sender<PlayerSnapshot>,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
    bin_dir: PathBuf,
    mut volume: u8,
    mut ytdlp_override: String,
) {
    let mut load_task: Option<tokio::task::JoinHandle<()>> = None;

    while let Some(cmd) = ctrl_rx.recv().await {
        match cmd {
            ControlCmd::Play {
                video_id,
                start_position_secs,
            } => {
                if let Some(prev) = load_task.take() {
                    prev.abort();
                }
                let _ = audio_tx.send(AudioThreadCmd::Stop);

                let Some(ytdlp) = locate_ytdlp(&ytdlp_override, &bin_dir) else {
                    let msg =
                        "yt-dlp not found — install yt-dlp or click 'Install yt-dlp' in Settings"
                            .to_owned();
                    snapshot_tx.send_modify(|snap| {
                        snap.video_id = Some(video_id.clone());
                        snap.status = PlaybackStatus::Error(msg.clone());
                        snap.ytdlp_path = None;
                    });
                    continue;
                };

                snapshot_tx.send_modify(|snap| {
                    snap.video_id = Some(video_id.clone());
                    snap.status = PlaybackStatus::Loading(video_id.clone());
                    snap.position_secs = start_position_secs.max(0.0);
                    snap.ytdlp_path = Some(ytdlp.clone());
                });

                let vol_f32 = volume_to_linear(volume);
                let audio_tx_clone = audio_tx.clone();
                let snap_tx_clone = snapshot_tx.clone();
                let ev_tx_clone = event_tx.clone();

                load_task = Some(tokio::spawn(async move {
                    match resolve_and_open_stream(&ytdlp, &video_id).await {
                        Ok(stream) => {
                            let _ = audio_tx_clone.send(AudioThreadCmd::PlayStream {
                                video_id,
                                stream,
                                start_position: Duration::from_secs_f64(
                                    start_position_secs.max(0.0),
                                ),
                                volume: vol_f32,
                            });
                        }
                        Err(err) => {
                            let reason = err.to_string();
                            tracing::warn!(video_id = %video_id, error = %reason, "failed to load YouTube audio stream");
                            snap_tx_clone.send_modify(|snap| {
                                snap.status = PlaybackStatus::Error(reason.clone());
                            });
                            let _ = ev_tx_clone.send(PlayerEvent::TrackFailed { video_id, reason });
                        }
                    }
                }));
            }
            ControlCmd::Pause => {
                let _ = audio_tx.send(AudioThreadCmd::Pause);
            }
            ControlCmd::Resume => {
                let _ = audio_tx.send(AudioThreadCmd::Resume);
            }
            ControlCmd::Stop => {
                if let Some(prev) = load_task.take() {
                    prev.abort();
                }
                let _ = audio_tx.send(AudioThreadCmd::Stop);
            }
            ControlCmd::SetVolume(vol) => {
                volume = vol.min(100);
                snapshot_tx.send_modify(|snap| {
                    snap.volume = volume;
                });
                let _ = audio_tx.send(AudioThreadCmd::SetVolume(volume_to_linear(volume)));
            }
            ControlCmd::Seek(secs) => {
                let _ = audio_tx.send(AudioThreadCmd::Seek(Duration::from_secs_f64(secs.max(0.0))));
            }
            ControlCmd::SetYtdlpOverride(path) => {
                ytdlp_override = path;
                let found = locate_ytdlp(&ytdlp_override, &bin_dir);
                snapshot_tx.send_modify(|snap| {
                    snap.ytdlp_path = found;
                });
            }
            ControlCmd::RefreshYtdlp => {
                let found = locate_ytdlp(&ytdlp_override, &bin_dir);
                snapshot_tx.send_modify(|snap| {
                    snap.ytdlp_path = found;
                });
            }
        }
    }
}

fn run_audio_thread(
    rx: std_mpsc::Receiver<AudioThreadCmd>,
    snapshot_tx: watch::Sender<PlayerSnapshot>,
    event_tx: mpsc::UnboundedSender<PlayerEvent>,
) {
    let mut device_sink = DeviceSinkBuilder::open_default_sink().ok();
    let mut player: Option<Player> = device_sink
        .as_ref()
        .map(|sink| Player::connect_new(sink.mixer()));
    let mut active_video_id: Option<String> = None;
    let mut is_paused = false;
    let mut base_position = Duration::ZERO;
    let mut started_at: Option<Instant> = None;

    loop {
        match rx.recv_timeout(AUDIO_POLL_INTERVAL) {
            Ok(cmd) => match cmd {
                AudioThreadCmd::PlayStream {
                    video_id,
                    stream,
                    start_position,
                    volume,
                } => {
                    if device_sink.is_none() {
                        match DeviceSinkBuilder::open_default_sink() {
                            Ok(sink) => {
                                player = Some(Player::connect_new(sink.mixer()));
                                device_sink = Some(sink);
                            }
                            Err(err) => {
                                let msg = format!("audio device unavailable: {err}");
                                snapshot_tx.send_modify(|snap| {
                                    snap.status = PlaybackStatus::Error(msg.clone());
                                });
                                let _ = event_tx.send(PlayerEvent::TrackFailed {
                                    video_id,
                                    reason: msg,
                                });
                                continue;
                            }
                        }
                    }

                    if let Some(p) = &player {
                        p.stop();
                    }
                    if let Some(sink) = &device_sink {
                        let new_player = Player::connect_new(sink.mixer());
                        new_player.set_volume(volume);
                        match Decoder::try_from(std::io::BufReader::new(stream)) {
                            Ok(source) => {
                                new_player.append(source);
                                if start_position > Duration::from_secs(1) {
                                    let _ = new_player.try_seek(start_position);
                                }
                                new_player.play();
                                player = Some(new_player);
                                active_video_id = Some(video_id.clone());
                                is_paused = false;
                                base_position = start_position;
                                started_at = Some(Instant::now());
                                snapshot_tx.send_modify(|snap| {
                                    snap.video_id = Some(video_id);
                                    snap.status = PlaybackStatus::Playing;
                                    snap.position_secs = start_position.as_secs_f64();
                                });
                            }
                            Err(err) => {
                                let msg = format!("audio decode failed: {err}");
                                tracing::warn!(video_id = %video_id, error = %msg, "decoder failed");
                                active_video_id = None;
                                started_at = None;
                                snapshot_tx.send_modify(|snap| {
                                    snap.status = PlaybackStatus::Error(msg.clone());
                                });
                                let _ = event_tx.send(PlayerEvent::TrackFailed {
                                    video_id,
                                    reason: msg,
                                });
                            }
                        }
                    }
                }
                AudioThreadCmd::Pause => {
                    if let Some(p) = &player
                        && !is_paused
                    {
                        if let Some(t) = started_at.take() {
                            base_position += t.elapsed();
                        }
                        p.pause();
                        is_paused = true;
                        snapshot_tx.send_modify(|snap| {
                            snap.status = PlaybackStatus::Paused;
                            snap.position_secs = base_position.as_secs_f64();
                        });
                    }
                }
                AudioThreadCmd::Resume => {
                    if let Some(p) = &player
                        && is_paused
                    {
                        p.play();
                        is_paused = false;
                        started_at = Some(Instant::now());
                        snapshot_tx.send_modify(|snap| {
                            snap.status = PlaybackStatus::Playing;
                        });
                    }
                }
                AudioThreadCmd::Stop => {
                    if let Some(p) = &player {
                        p.stop();
                    }
                    active_video_id = None;
                    is_paused = false;
                    base_position = Duration::ZERO;
                    started_at = None;
                    snapshot_tx.send_modify(|snap| {
                        snap.video_id = None;
                        snap.status = PlaybackStatus::Idle;
                        snap.position_secs = 0.0;
                    });
                }
                AudioThreadCmd::SetVolume(vol) => {
                    if let Some(p) = &player {
                        p.set_volume(vol);
                    }
                }
                AudioThreadCmd::Seek(target) => {
                    if let Some(p) = &player
                        && p.try_seek(target).is_ok()
                    {
                        base_position = target;
                        if !is_paused {
                            started_at = Some(Instant::now());
                        }
                        snapshot_tx.send_modify(|snap| {
                            snap.position_secs = target.as_secs_f64();
                        });
                    }
                }
            },
            Err(std_mpsc::RecvTimeoutError::Timeout) => {
                if let (Some(p), Some(vid)) = (&player, active_video_id.as_ref()) {
                    if p.empty() {
                        let finished_id = vid.clone();
                        active_video_id = None;
                        started_at = None;
                        base_position = Duration::ZERO;
                        is_paused = false;
                        snapshot_tx.send_modify(|snap| {
                            snap.video_id = None;
                            snap.status = PlaybackStatus::Idle;
                            snap.position_secs = 0.0;
                        });
                        let _ = event_tx.send(PlayerEvent::TrackFinished {
                            video_id: finished_id,
                        });
                    } else if !is_paused && let Some(t) = started_at {
                        let pos = (base_position + t.elapsed()).as_secs_f64();
                        snapshot_tx.send_modify(|snap| {
                            snap.position_secs = pos;
                        });
                    }
                }
            }
            Err(std_mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

async fn resolve_and_open_stream(
    ytdlp_path: &Path,
    video_id: &str,
) -> Result<StreamDownload<TempStorageProvider>> {
    let youtube_url = format!("https://www.youtube.com/watch?v={video_id}");
    // Stream audio directly through yt-dlp so YouTube's headers, JS n-sig/PO-token
    // challenges, and throttling workarounds are handled natively (direct HTTP URLs
    // fetched outside yt-dlp frequently return 403 Forbidden).
    let cmd = YtDlpCommand::new(youtube_url)
        .yt_dlp_path(ytdlp_path.as_os_str())
        .format("bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio[ext=mp3]/bestaudio")
        .into_command()
        .args(["--no-playlist", "--no-warnings"]);

    let params = ProcessStreamParams::new(cmd).context("failed to spawn yt-dlp")?;
    let reader = StreamDownload::new::<ProcessStream>(
        params,
        TempStorageProvider::default(),
        StreamSettings::default().cancel_on_drop(false),
    )
    .await
    .map_err(|err| anyhow::anyhow!("failed to start yt-dlp audio stream: {err}"))?;

    Ok(reader)
}

/// Converts a 0..=100 UI percentage to a perceptually smooth amplitude gain.
pub fn volume_to_linear(percent: u8) -> f32 {
    let normalized = f32::from(percent.min(100)) / 100.0;
    normalized * normalized
}

/// Finds `yt-dlp` from an explicit override, the app's managed `bin/` dir, or system `PATH`.
pub fn locate_ytdlp(override_path: &str, bin_dir: &Path) -> Option<PathBuf> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }

    let binary_name = if cfg!(target_os = "windows") {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };

    let managed = bin_dir.join(binary_name);
    if managed.is_file() {
        return Some(managed);
    }

    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Downloads the official standalone `yt-dlp` release binary into `bin_dir`.
pub async fn download_managed_ytdlp(http: &reqwest::Client, bin_dir: &Path) -> Result<PathBuf> {
    let (asset, target_name) = if cfg!(target_os = "windows") {
        ("yt-dlp.exe", "yt-dlp.exe")
    } else if cfg!(target_os = "macos") {
        ("yt-dlp_macos", "yt-dlp")
    } else {
        ("yt-dlp_linux", "yt-dlp")
    };

    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    let response = http
        .get(&url)
        .send()
        .await
        .context("failed to download yt-dlp")?;
    if !response.status().is_success() {
        bail!("yt-dlp download failed with HTTP {}", response.status());
    }
    let bytes = response.bytes().await.context("read yt-dlp binary")?;

    std::fs::create_dir_all(bin_dir)?;
    let target = bin_dir.join(target_name);
    std::fs::write(&target, &bytes)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = std::fs::metadata(&target)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&target, perms)?;
    }

    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_curve_is_monotonic_and_bounded() {
        assert_eq!(volume_to_linear(0), 0.0);
        assert!((volume_to_linear(50) - 0.25).abs() < f32::EPSILON);
        assert_eq!(volume_to_linear(100), 1.0);
        assert_eq!(volume_to_linear(150), 1.0);
    }

    #[tokio::test]
    #[ignore = "requires network and yt-dlp"]
    async fn streams_and_decodes_youtube_audio() -> Result<()> {
        let ytdlp = locate_ytdlp("", Path::new("/nonexistent")).context("yt-dlp not in PATH")?;
        let stream = resolve_and_open_stream(&ytdlp, "r6L-GUOAhGo").await?;
        let mut decoder =
            tokio::task::spawn_blocking(move || Decoder::try_from(std::io::BufReader::new(stream)))
                .await??;
        let sample = decoder.next();
        assert!(sample.is_some(), "expected decoded PCM sample");
        Ok(())
    }
}
