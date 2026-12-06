//! Root GPUI application state, background sync engine, and navigation shell.

mod auth_view;
mod discord_view;
mod player_view;
mod sr_settings_view;

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::*;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::config::{AppConfig, AppStore, PresenceSource, StoredTokens};
use crate::discord_rpc::{DiscordRpcService, DiscordRpcStatus, PresenceTrack};
use crate::oauth;
use crate::player::{
    NativeAudioPlayer, PlaybackStatus, PlayerEvent, PlayerSnapshot, download_managed_ytdlp,
};
use crate::twir_api::{
    NowPlayingTrack, PlaybackState, QueueItem, SongRequestMode, SongRequestsSettings, TwirClient,
};
use crate::updater::{self, APP_VERSION, UpdateStatus};

const SYNC_INTERVAL: Duration = Duration::from_secs(2);
const UI_TICK_INTERVAL: Duration = Duration::from_millis(500);
const POSITION_SYNC_EVERY_TICKS: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Player,
    SongRequestSettings,
    DiscordRpc,
    AppSettings,
}

/// Messages pushed from background Tokio tasks into the GPUI view.
#[derive(Debug)]
enum BgEvent {
    SignedIn(StoredTokens),
    SignInFailed(String),
    SignedOut,
    SyncSnapshot {
        queue: Vec<QueueItem>,
        current: Option<PlaybackState>,
        now_playing: Option<NowPlayingTrack>,
        error: Option<String>,
    },
    SrSettingsLoaded(Box<SongRequestsSettings>),
    SrSettingsSaved(Result<(), String>),
    ChannelResolved {
        channel_id: Uuid,
        label: String,
    },
    YtdlpInstalled(Result<String, String>),
    UpdateStatus(UpdateStatus),
    ActionError(String),
}

pub struct TwirDesktopApp {
    pub(crate) store: AppStore,
    pub(crate) rt: Arc<tokio::runtime::Runtime>,
    pub(crate) config: AppConfig,
    pub(crate) api: TwirClient,
    pub(crate) audio: NativeAudioPlayer,
    pub(crate) discord: DiscordRpcService,
    bg_tx: mpsc::UnboundedSender<BgEvent>,

    pub(crate) active_tab: NavTab,
    pub(crate) signed_in: bool,
    pub(crate) auth_busy: bool,
    pub(crate) auth_show_advanced: bool,
    pub(crate) auth_error: Option<String>,

    pub(crate) queue: Vec<QueueItem>,
    pub(crate) remote_playback: Option<PlaybackState>,
    pub(crate) now_playing: Option<NowPlayingTrack>,
    pub(crate) sr_settings: Option<SongRequestsSettings>,
    pub(crate) sr_settings_saving: bool,
    pub(crate) sr_settings_dirty: bool,
    pub(crate) audio_snapshot: PlayerSnapshot,
    pub(crate) discord_status: DiscordRpcStatus,
    pub(crate) update_status: UpdateStatus,
    pub(crate) ytdlp_installing: bool,

    pub(crate) banner_info: Option<String>,
    pub(crate) banner_error: Option<String>,
    pub(crate) last_synced_video_id: Option<String>,
    pub(crate) last_synced_playing: bool,
    position_sync_counter: u32,

    // Reusable GPUI component states
    pub(crate) origin_input: Entity<InputState>,
    pub(crate) client_id_input: Entity<InputState>,
    pub(crate) discord_app_id_input: Entity<InputState>,
    pub(crate) channel_id_input: Entity<InputState>,
    pub(crate) platform_id_input: Entity<InputState>,
    pub(crate) ytdlp_path_input: Entity<InputState>,
    pub(crate) update_url_input: Entity<InputState>,
    pub(crate) volume_slider: Entity<SliderState>,

    // SR settings numeric inputs
    pub(crate) sr_max_requests_input: Entity<InputState>,
    pub(crate) sr_skip_votes_input: Entity<InputState>,
    pub(crate) sr_user_max_input: Entity<InputState>,
    pub(crate) sr_user_watch_input: Entity<InputState>,
    pub(crate) sr_user_messages_input: Entity<InputState>,
    pub(crate) sr_user_follow_input: Entity<InputState>,
    pub(crate) sr_song_min_len_input: Entity<InputState>,
    pub(crate) sr_song_max_len_input: Entity<InputState>,
    pub(crate) sr_song_min_views_input: Entity<InputState>,

    _subscriptions: Vec<Subscription>,
}

impl TwirDesktopApp {
    pub fn new(
        store: AppStore,
        rt: Arc<tokio::runtime::Runtime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = store.load_config();
        let tokens = store.load_tokens();
        let signed_in = tokens.is_some();

        let api = TwirClient::new(
            store.clone(),
            config.normalized_origin(),
            config.oauth_client_id.clone(),
            config.channel_id,
            tokens,
        );
        let (audio, mut player_events) = NativeAudioPlayer::spawn(
            rt.handle(),
            store.bin_dir(),
            config.volume,
            config.ytdlp_path.clone(),
        );
        let discord =
            DiscordRpcService::spawn(config.discord_rpc_enabled, config.discord_app_id.clone());

        let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<BgEvent>();

        // Forward native audio finish/failure events to Twir REST API.
        let event_api = api.clone();
        let event_bg_tx = bg_tx.clone();
        rt.spawn(async move {
            while let Some(ev) = player_events.recv().await {
                match ev {
                    PlayerEvent::TrackFinished { video_id } => {
                        tracing::info!(video_id = %video_id, "local track finished; advancing Twir queue");
                        if let Err(err) = event_api.song_requests_skip().await {
                            let _ = event_bg_tx.send(BgEvent::ActionError(format!(
                                "Auto-skip failed: {err}"
                            )));
                        }
                    }
                    PlayerEvent::TrackFailed { video_id, reason } => {
                        tracing::warn!(video_id = %video_id, error = %reason, "local playback failed");
                        let _ = event_bg_tx.send(BgEvent::ActionError(format!(
                            "Playback error ({video_id}): {reason}"
                        )));
                    }
                }
            }
        });

        let origin_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://twir.app")
                .default_value(config.twir_origin.clone())
        });
        let client_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Public OAuth Client ID from Twir -> Applications")
                .default_value(config.oauth_client_id.clone())
        });
        let discord_app_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Discord Application ID (e.g. 1234567890123456789)")
                .default_value(config.discord_app_id.clone())
        });
        let channel_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional Twir Channel UUID (for Spotify/Last.fm Now Playing)")
                .default_value(
                    config
                        .channel_id
                        .map(|id| id.to_string())
                        .unwrap_or_default(),
                )
        });
        let platform_id_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Twitch numeric user ID (to resolve UUID)")
        });
        let ytdlp_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Leave empty to auto-detect yt-dlp")
                .default_value(config.ytdlp_path.clone())
        });
        let update_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://your-bucket.s3.amazonaws.com/twir-desktop/")
                .default_value(config.update_feed_url.clone())
        });

        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(f32::from(config.volume))
        });

        let sr_max_requests_input = cx.new(|cx| InputState::new(window, cx).default_value("100"));
        let sr_skip_votes_input = cx.new(|cx| InputState::new(window, cx).default_value("3"));
        let sr_user_max_input = cx.new(|cx| InputState::new(window, cx).default_value("5"));
        let sr_user_watch_input = cx.new(|cx| InputState::new(window, cx).default_value("0"));
        let sr_user_messages_input = cx.new(|cx| InputState::new(window, cx).default_value("0"));
        let sr_user_follow_input = cx.new(|cx| InputState::new(window, cx).default_value("0"));
        let sr_song_min_len_input = cx.new(|cx| InputState::new(window, cx).default_value("0"));
        let sr_song_max_len_input = cx.new(|cx| InputState::new(window, cx).default_value("600"));
        let sr_song_min_views_input = cx.new(|cx| InputState::new(window, cx).default_value("0"));

        let volume_sub = cx.subscribe(&volume_slider, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = event {
                let vol = val.start().round().clamp(0.0, 100.0) as u8;
                this.on_volume_changed(vol, cx);
            }
        });

        // Drain background events & refresh live snapshots smoothly on GPUI executor.
        cx.spawn(async move |this, cx| {
            let mut sync_elapsed = Duration::from_secs(10);
            loop {
                cx.background_executor().timer(UI_TICK_INTERVAL).await;
                sync_elapsed += UI_TICK_INTERVAL;

                let mut drained = Vec::new();
                while let Ok(ev) = bg_rx.try_recv() {
                    drained.push(ev);
                }

                let should_sync = sync_elapsed >= SYNC_INTERVAL;
                if should_sync {
                    sync_elapsed = Duration::ZERO;
                }

                let alive = this.update(cx, |app, cx| {
                    for ev in drained {
                        app.handle_bg_event(ev, cx);
                    }
                    app.audio_snapshot = app.audio.snapshot();
                    app.discord_status = app.discord.status();
                    if should_sync {
                        app.trigger_background_sync();
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let audio_snapshot = audio.snapshot();
        let discord_status = discord.status();

        let auth_show_advanced = config.oauth_client_id.trim().is_empty();

        let app = Self {
            store,
            rt,
            config,
            api,
            audio,
            discord,
            bg_tx,
            active_tab: NavTab::Player,
            signed_in,
            auth_busy: false,
            auth_show_advanced,
            auth_error: None,
            queue: Vec::new(),
            remote_playback: None,
            now_playing: None,
            sr_settings: None,
            sr_settings_saving: false,
            sr_settings_dirty: false,
            audio_snapshot,
            discord_status,
            update_status: UpdateStatus::Idle,
            ytdlp_installing: false,
            banner_info: None,
            banner_error: None,
            last_synced_video_id: None,
            last_synced_playing: false,
            position_sync_counter: 0,
            origin_input,
            client_id_input,
            discord_app_id_input,
            channel_id_input,
            platform_id_input,
            ytdlp_path_input,
            update_url_input,
            volume_slider,
            sr_max_requests_input,
            sr_skip_votes_input,
            sr_user_max_input,
            sr_user_watch_input,
            sr_user_messages_input,
            sr_user_follow_input,
            sr_song_min_len_input,
            sr_song_max_len_input,
            sr_song_min_views_input,
            _subscriptions: vec![volume_sub],
        };

        if app.signed_in {
            app.fetch_sr_settings();
            app.trigger_background_sync();
        }
        app
    }

    fn handle_bg_event(&mut self, event: BgEvent, _cx: &mut Context<Self>) {
        match event {
            BgEvent::SignedIn(tokens) => {
                self.auth_busy = false;
                self.auth_error = None;
                self.signed_in = true;
                self.banner_error = None;
                self.banner_info = Some("Signed in to Twir!".to_owned());
                if let Err(err) = self.store.save_tokens(&tokens) {
                    self.banner_error = Some(format!("Failed to save tokens: {err}"));
                }
                let api = self.api.clone();
                self.rt.spawn(async move {
                    api.set_tokens(Some(tokens)).await;
                });
                self.fetch_sr_settings();
                self.trigger_background_sync();
            }
            BgEvent::SignInFailed(msg) => {
                self.auth_busy = false;
                self.auth_error = Some(msg);
            }
            BgEvent::SignedOut => {
                self.signed_in = false;
                self.queue.clear();
                self.remote_playback = None;
                self.sr_settings = None;
                self.audio.stop();
                self.discord.set_track(None);
                self.banner_info = Some("Signed out of Twir.".to_owned());
            }
            BgEvent::SyncSnapshot {
                queue,
                current,
                now_playing,
                error,
            } => {
                self.queue = queue;
                self.remote_playback = current;
                self.now_playing = now_playing;
                if let Some(err) = error {
                    self.banner_error = Some(err);
                } else {
                    self.banner_error = None;
                }
                self.reconcile_local_audio();
                self.reconcile_discord_presence();
            }
            BgEvent::SrSettingsLoaded(settings) => {
                self.sr_settings = Some(*settings);
                self.sr_settings_dirty = true;
            }
            BgEvent::SrSettingsSaved(res) => {
                self.sr_settings_saving = false;
                match res {
                    Ok(()) => {
                        self.banner_error = None;
                        self.banner_info = Some("Song Requests settings saved to Twir.".to_owned());
                    }
                    Err(err) => {
                        self.banner_error = Some(format!("Failed to save SR settings: {err}"));
                    }
                }
            }
            BgEvent::ChannelResolved { channel_id, label } => {
                self.config.channel_id = Some(channel_id);
                self.config.channel_label = Some(label.clone());
                let _ = self.store.save_config(&self.config);
                let api = self.api.clone();
                let origin = self.config.normalized_origin();
                let client_id = self.config.oauth_client_id.clone();
                self.rt.spawn(async move {
                    api.update_connection(origin, client_id, Some(channel_id))
                        .await;
                });
                self.banner_info = Some(format!("Resolved channel {label} -> {channel_id}"));
            }
            BgEvent::YtdlpInstalled(res) => {
                self.ytdlp_installing = false;
                match res {
                    Ok(path) => {
                        self.audio.refresh_ytdlp();
                        self.banner_error = None;
                        self.banner_info = Some(format!("Installed yt-dlp at {path}"));
                    }
                    Err(err) => {
                        self.banner_error = Some(format!("Failed to install yt-dlp: {err}"));
                    }
                }
            }
            BgEvent::UpdateStatus(status) => {
                self.update_status = status;
            }
            BgEvent::ActionError(err) => {
                self.banner_error = Some(err);
            }
        }
    }

    pub(crate) fn trigger_background_sync(&self) {
        let signed_in = self.signed_in;
        let channel_id = self.config.channel_id;
        let source = self.config.presence_source;
        let api = self.api.clone();
        let tx = self.bg_tx.clone();

        if !signed_in && channel_id.is_none() {
            return;
        }

        self.rt.spawn(async move {
            let mut error = None;
            let (queue, current) = if signed_in {
                let q = match api.song_requests_queue().await {
                    Ok(items) => items,
                    Err(err) => {
                        error = Some(err.to_string());
                        Vec::new()
                    }
                };
                let c = match api.song_requests_current().await {
                    Ok(state) => state,
                    Err(err) => {
                        if error.is_none() {
                            error = Some(err.to_string());
                        }
                        None
                    }
                };
                (q, c)
            } else {
                (Vec::new(), None)
            };

            let should_fetch_np = channel_id.is_some()
                && matches!(source, PresenceSource::Auto | PresenceSource::NowPlaying);
            let now_playing = if should_fetch_np && let Some(cid) = channel_id {
                api.now_playing(cid).await.ok().flatten()
            } else {
                None
            };

            let _ = tx.send(BgEvent::SyncSnapshot {
                queue,
                current,
                now_playing,
                error,
            });
        });
    }

    fn reconcile_local_audio(&mut self) {
        let is_youtube_mode = self
            .sr_settings
            .as_ref()
            .is_none_or(|s| s.mode == SongRequestMode::Youtube);

        if !self.config.local_audio_enabled || !is_youtube_mode {
            if self.audio_snapshot.status != PlaybackStatus::Idle {
                self.audio.stop();
            }
            self.last_synced_video_id = None;
            self.last_synced_playing = false;
            return;
        }

        let Some(remote) = &self.remote_playback else {
            if self.last_synced_video_id.is_some() {
                self.audio.stop();
                self.last_synced_video_id = None;
                self.last_synced_playing = false;
            }
            return;
        };

        let same_video = self.last_synced_video_id.as_deref() == Some(remote.video_id.as_str());
        if remote.is_playing {
            if !same_video {
                self.audio.play(remote.video_id.clone(), remote.position);
            } else if !self.last_synced_playing {
                match self.audio_snapshot.status {
                    PlaybackStatus::Paused => self.audio.resume(),
                    PlaybackStatus::Idle | PlaybackStatus::Error(_) => {
                        self.audio.play(remote.video_id.clone(), remote.position);
                    }
                    PlaybackStatus::Playing | PlaybackStatus::Loading(_) => {}
                }
            } else if self.audio_snapshot.status == PlaybackStatus::Playing {
                let drift = (remote.position - self.audio_snapshot.position_secs).abs();
                if drift > 6.0 && remote.position > 0.0 {
                    self.audio.seek(remote.position);
                } else {
                    self.position_sync_counter += 1;
                    if self.position_sync_counter >= POSITION_SYNC_EVERY_TICKS {
                        self.position_sync_counter = 0;
                        let pos = self.audio_snapshot.position_secs;
                        let api = self.api.clone();
                        self.rt.spawn(async move {
                            let _ = api.song_requests_update_position(pos).await;
                        });
                    }
                }
            }
        } else if same_video && self.last_synced_playing {
            self.audio.pause();
        }

        self.last_synced_video_id = Some(remote.video_id.clone());
        self.last_synced_playing = remote.is_playing;
    }

    fn reconcile_discord_presence(&self) {
        if !self.config.discord_rpc_enabled {
            self.discord.set_track(None);
            return;
        }

        let sr_track = self.build_sr_presence_track();
        let np_track = self.build_now_playing_presence_track();

        let selected = match self.config.presence_source {
            PresenceSource::Auto => sr_track.or(np_track),
            PresenceSource::SongRequests => sr_track,
            PresenceSource::NowPlaying => np_track,
        };
        self.discord.set_track(selected);
    }

    fn build_sr_presence_track(&self) -> Option<PresenceTrack> {
        let state = self.remote_playback.as_ref()?;
        if !state.is_playing || state.video_id.is_empty() {
            return None;
        }
        let queued = self.queue.iter().find(|item| item.id == state.video_id);
        let subtitle = queued
            .map(|q| {
                let name = if q.ordered_by_display_name.is_empty() {
                    &q.ordered_by_name
                } else {
                    &q.ordered_by_display_name
                };
                format!("Requested by {name}")
            })
            .unwrap_or_else(|| "Twir Song Requests".to_owned());

        let pos_secs = if self.audio_snapshot.video_id.as_deref() == Some(state.video_id.as_str())
            && self.audio_snapshot.status == PlaybackStatus::Playing
        {
            self.audio_snapshot.position_secs
        } else {
            state.position
        };

        Some(PresenceTrack {
            title: state.title.clone(),
            subtitle,
            cover_url: Some(format!(
                "https://i.ytimg.com/vi/{}/hqdefault.jpg",
                state.video_id
            )),
            cover_tooltip: "Twir Song Requests".to_owned(),
            track_url: Some(format!("https://youtu.be/{}", state.video_id)),
            position_ms: Some((pos_secs.max(0.0) * 1000.0) as i64),
            duration_ms: queued.map(|q| q.duration_seconds * 1000).filter(|&d| d > 0),
        })
    }

    fn build_now_playing_presence_track(&self) -> Option<PresenceTrack> {
        let track = self.now_playing.as_ref()?;
        if track.title.trim().is_empty() {
            return None;
        }
        Some(PresenceTrack {
            title: track.title.clone(),
            subtitle: if track.artist.trim().is_empty() {
                "Twir Now Playing".to_owned()
            } else {
                track.artist.clone()
            },
            cover_url: track.image_url.clone(),
            cover_tooltip: "Twir Now Playing".to_owned(),
            track_url: track.url.clone(),
            position_ms: track.progress_ms,
            duration_ms: track.duration_ms,
        })
    }

    pub(crate) fn start_oauth_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.auth_busy {
            return;
        }
        let origin = self.origin_input.read(cx).value().to_string();
        let client_id = self.client_id_input.read(cx).value().to_string();
        self.config.twir_origin = if origin.trim().is_empty() {
            crate::config::DEFAULT_TWIR_ORIGIN.to_owned()
        } else {
            origin.trim().to_owned()
        };
        self.config.oauth_client_id = client_id.trim().to_owned();
        let _ = self.store.save_config(&self.config);

        let normalized_origin = self.config.normalized_origin();
        let cid = self.config.oauth_client_id.clone();
        let api = self.api.clone();
        let http = api.http().clone();
        let tx = self.bg_tx.clone();
        let channel_id = self.config.channel_id;

        self.auth_busy = true;
        self.auth_error = None;
        cx.notify();

        self.rt.spawn(async move {
            api.update_connection(normalized_origin.clone(), cid.clone(), channel_id)
                .await;
            match oauth::sign_in_interactive(&http, &normalized_origin, &cid).await {
                Ok(tokens) => {
                    let _ = tx.send(BgEvent::SignedIn(tokens));
                }
                Err(err) => {
                    let _ = tx.send(BgEvent::SignInFailed(err.to_string()));
                }
            }
        });
    }

    pub(crate) fn sign_out(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            let _ = api.sign_out().await;
            let _ = tx.send(BgEvent::SignedOut);
        });
        cx.notify();
    }

    pub(crate) fn fetch_sr_settings(&self) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            match api.song_requests_settings().await {
                Ok(settings) => {
                    let _ = tx.send(BgEvent::SrSettingsLoaded(Box::new(settings)));
                }
                Err(err) => {
                    let _ = tx.send(BgEvent::ActionError(format!(
                        "Could not load Song Requests settings: {err}"
                    )));
                }
            }
        });
    }

    pub(crate) fn on_volume_changed(&mut self, volume: u8, cx: &mut Context<Self>) {
        if self.config.volume == volume {
            return;
        }
        self.config.volume = volume;
        self.audio.set_volume(volume);
        let _ = self.store.save_config(&self.config);
        if self.signed_in {
            let api = self.api.clone();
            self.rt.spawn(async move {
                let _ = api.song_requests_set_volume(i64::from(volume)).await;
            });
        }
        cx.notify();
    }

    pub(crate) fn toggle_local_audio(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.config.local_audio_enabled = enabled;
        let _ = self.store.save_config(&self.config);
        if !enabled {
            self.audio.stop();
        } else {
            self.reconcile_local_audio();
        }
        cx.notify();
    }

    pub(crate) fn play_video(&self, video_id: String) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Err(err) = api.song_requests_play(&video_id).await {
                let _ = tx.send(BgEvent::ActionError(format!("Play failed: {err}")));
            }
        });
    }

    pub(crate) fn pause_playback(&self) {
        self.audio.pause();
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Err(err) = api.song_requests_pause().await {
                let _ = tx.send(BgEvent::ActionError(format!("Pause failed: {err}")));
            }
        });
    }

    pub(crate) fn skip_track(&self) {
        self.audio.stop();
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Err(err) = api.song_requests_skip().await {
                let _ = tx.send(BgEvent::ActionError(format!("Skip failed: {err}")));
            }
        });
    }

    pub(crate) fn delete_queue_item(&self, video_id: String) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Err(err) = api.song_requests_delete(&video_id).await {
                let _ = tx.send(BgEvent::ActionError(format!("Delete failed: {err}")));
            }
        });
    }

    pub(crate) fn clear_queue(&self) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Err(err) = api.song_requests_clear_queue().await {
                let _ = tx.send(BgEvent::ActionError(format!("Clear queue failed: {err}")));
            }
        });
    }

    pub(crate) fn save_discord_and_app_settings(&mut self, cx: &mut Context<Self>) {
        let app_id = self.discord_app_id_input.read(cx).value().trim().to_owned();
        let raw_channel = self.channel_id_input.read(cx).value().trim().to_owned();
        let ytdlp_path = self.ytdlp_path_input.read(cx).value().trim().to_owned();
        let update_url = self.update_url_input.read(cx).value().trim().to_owned();

        let channel_id = if raw_channel.is_empty() {
            None
        } else {
            match Uuid::parse_str(&raw_channel) {
                Ok(id) => Some(id),
                Err(_) => {
                    self.banner_error = Some("Invalid Channel UUID format".to_owned());
                    cx.notify();
                    return;
                }
            }
        };

        self.config.discord_app_id = app_id.clone();
        self.config.channel_id = channel_id;
        self.config.ytdlp_path = ytdlp_path.clone();
        self.config.update_feed_url = update_url;

        if let Err(err) = self.store.save_config(&self.config) {
            self.banner_error = Some(format!("Failed to save config: {err}"));
            cx.notify();
            return;
        }

        self.discord
            .configure(self.config.discord_rpc_enabled, app_id);
        self.audio.set_ytdlp_override(ytdlp_path);

        let api = self.api.clone();
        let origin = self.config.normalized_origin();
        let client_id = self.config.oauth_client_id.clone();
        self.rt.spawn(async move {
            api.update_connection(origin, client_id, channel_id).await;
        });

        self.banner_error = None;
        self.banner_info = Some("Settings saved.".to_owned());
        self.reconcile_discord_presence();
        cx.notify();
    }

    pub(crate) fn resolve_twitch_channel(&mut self, cx: &mut Context<Self>) {
        let platform_id = self.platform_id_input.read(cx).value().trim().to_owned();
        if platform_id.is_empty() {
            self.banner_error = Some("Enter a Twitch numeric user ID first.".to_owned());
            cx.notify();
            return;
        }
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            match api
                .resolve_channel_by_platform("twitch", &platform_id)
                .await
            {
                Ok(channel_id) => {
                    let _ = tx.send(BgEvent::ChannelResolved {
                        channel_id,
                        label: format!("twitch:{platform_id}"),
                    });
                }
                Err(err) => {
                    let _ = tx.send(BgEvent::ActionError(format!(
                        "Could not resolve channel: {err}"
                    )));
                }
            }
        });
    }

    pub(crate) fn install_managed_ytdlp(&mut self, cx: &mut Context<Self>) {
        if self.ytdlp_installing {
            return;
        }
        self.ytdlp_installing = true;
        let http = self.api.http().clone();
        let bin_dir = self.store.bin_dir();
        let tx = self.bg_tx.clone();
        cx.notify();

        self.rt.spawn(async move {
            let result = download_managed_ytdlp(&http, &bin_dir)
                .await
                .map(|p| p.display().to_string())
                .map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::YtdlpInstalled(result));
        });
    }

    pub(crate) fn check_velopack_updates(&mut self, cx: &mut Context<Self>) {
        let url = self.update_url_input.read(cx).value().trim().to_owned();
        self.config.update_feed_url = url.clone();
        let _ = self.store.save_config(&self.config);
        self.update_status = UpdateStatus::Checking;
        let tx = self.bg_tx.clone();
        cx.notify();

        self.rt.spawn_blocking(move || {
            let status = updater::check_for_updates(&url);
            let _ = tx.send(BgEvent::UpdateStatus(status));
        });
    }

    pub(crate) fn apply_velopack_update(&mut self, cx: &mut Context<Self>) {
        let url = self.config.update_feed_url.clone();
        self.update_status = UpdateStatus::Downloading;
        let tx = self.bg_tx.clone();
        cx.notify();

        self.rt.spawn_blocking(move || {
            if let Err(err) = updater::download_and_apply(&url) {
                let _ = tx.send(BgEvent::UpdateStatus(UpdateStatus::Error(err)));
            }
        });
    }

    pub(crate) fn save_sr_settings(&mut self, cx: &mut Context<Self>) {
        let Some(mut settings) = self.sr_settings.clone() else {
            return;
        };

        let parse_i64 = |input: &Entity<InputState>, fallback: i64| -> i64 {
            input
                .read(cx)
                .value()
                .trim()
                .parse::<i64>()
                .unwrap_or(fallback)
                .max(0)
        };

        settings.max_requests = parse_i64(&self.sr_max_requests_input, settings.max_requests);
        settings.needed_votes_for_skip =
            parse_i64(&self.sr_skip_votes_input, settings.needed_votes_for_skip);
        settings.user.max_requests = parse_i64(&self.sr_user_max_input, settings.user.max_requests);
        settings.user.min_watch_time =
            parse_i64(&self.sr_user_watch_input, settings.user.min_watch_time);
        settings.user.min_messages =
            parse_i64(&self.sr_user_messages_input, settings.user.min_messages);
        settings.user.min_follow_time =
            parse_i64(&self.sr_user_follow_input, settings.user.min_follow_time);
        settings.song.min_length = parse_i64(&self.sr_song_min_len_input, settings.song.min_length);
        settings.song.max_length = parse_i64(&self.sr_song_max_len_input, settings.song.max_length);
        settings.song.min_views = parse_i64(&self.sr_song_min_views_input, settings.song.min_views);
        settings.volume = i64::from(self.config.volume);

        self.sr_settings = Some(settings.clone());
        self.sr_settings_saving = true;
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        cx.notify();

        self.rt.spawn(async move {
            let res = api
                .update_song_requests_settings(&settings)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::SrSettingsSaved(res));
        });
    }

    fn sync_sr_inputs_if_dirty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sr_settings_dirty {
            return;
        }
        self.sr_settings_dirty = false;
        let Some(s) = self.sr_settings.clone() else {
            return;
        };

        let mut set = |entity: &Entity<InputState>, val: i64| {
            entity.update(cx, |state, cx| {
                state.set_value(val.to_string(), window, cx);
            });
        };
        set(&self.sr_max_requests_input, s.max_requests);
        set(&self.sr_skip_votes_input, s.needed_votes_for_skip);
        set(&self.sr_user_max_input, s.user.max_requests);
        set(&self.sr_user_watch_input, s.user.min_watch_time);
        set(&self.sr_user_messages_input, s.user.min_messages);
        set(&self.sr_user_follow_input, s.user.min_follow_time);
        set(&self.sr_song_min_len_input, s.song.min_length);
        set(&self.sr_song_max_len_input, s.song.max_length);
        set(&self.sr_song_min_views_input, s.song.min_views);
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let bg = theme.sidebar;
        let border = theme.border;
        let muted = theme.muted_foreground;

        let nav_button = |id: &'static str, label: &'static str, tab: NavTab| {
            let active = self.active_tab == tab;
            let btn = Button::new(id).label(label).w_full().on_click(cx.listener(
                move |this, _, _, cx| {
                    this.active_tab = tab;
                    if tab == NavTab::SongRequestSettings && this.signed_in {
                        this.fetch_sr_settings();
                    }
                    cx.notify();
                },
            ));
            if active { btn.primary() } else { btn.ghost() }
        };

        let discord_ok = matches!(self.discord_status, DiscordRpcStatus::Connected { .. });
        let ytdlp_ok = self.audio_snapshot.ytdlp_path.is_some();

        div()
            .w(px(224.))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(bg)
            .border_r_1()
            .border_color(border)
            .p_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child("Twir Desktop"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("Native GPUI • v{APP_VERSION}")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(nav_button("nav-player", "Song Requests", NavTab::Player))
                            .child(nav_button(
                                "nav-sr-settings",
                                "SR Settings",
                                NavTab::SongRequestSettings,
                            ))
                            .child(nav_button("nav-discord", "Discord RPC", NavTab::DiscordRpc))
                            .child(nav_button("nav-app", "App & Updates", NavTab::AppSettings)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(border)
                    .child(status_pill(
                        "Twir OAuth",
                        if self.signed_in {
                            "Signed in"
                        } else {
                            "Signed out"
                        },
                        self.signed_in,
                        muted,
                    ))
                    .child(status_pill(
                        "Discord IPC",
                        if discord_ok {
                            "Connected"
                        } else if self.config.discord_rpc_enabled {
                            "Waiting"
                        } else {
                            "Off"
                        },
                        discord_ok,
                        muted,
                    ))
                    .child(status_pill(
                        "yt-dlp",
                        if ytdlp_ok { "Ready" } else { "Missing" },
                        ytdlp_ok,
                        muted,
                    )),
            )
    }

    fn render_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        if let Some(err) = &self.banner_error {
            return Some(
                div()
                    .w_full()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(theme.danger.opacity(0.18))
                    .border_1()
                    .border_color(theme.danger)
                    .text_sm()
                    .child(err.clone()),
            );
        }
        if let Some(info) = &self.banner_info {
            return Some(
                div()
                    .w_full()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(theme.primary.opacity(0.16))
                    .border_1()
                    .border_color(theme.primary)
                    .text_sm()
                    .child(info.clone()),
            );
        }
        None
    }
}

fn status_pill(name: &str, value: &str, ok: bool, muted: Hsla) -> Div {
    let dot_color = if ok { rgb(0x22c55e) } else { rgb(0xf59e0b) };
    div()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().size(px(8.)).rounded_full().bg(dot_color))
                .child(div().text_color(muted).child(name.to_owned())),
        )
        .child(div().child(value.to_owned()))
}

impl Render for TwirDesktopApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_sr_inputs_if_dirty(window, cx);

        let theme = cx.theme();
        let bg = theme.background;
        let fg = theme.foreground;

        if !self.signed_in
            && self.active_tab != NavTab::DiscordRpc
            && self.active_tab != NavTab::AppSettings
        {
            return div()
                .size_full()
                .flex()
                .bg(bg)
                .text_color(fg)
                .child(self.render_sidebar(cx))
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .p_6()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .children(self.render_banner(cx))
                        .child(self.render_auth_view(cx)),
                );
        }

        let content: AnyElement = match self.active_tab {
            NavTab::Player => self.render_player_view(cx).into_any_element(),
            NavTab::SongRequestSettings => self.render_sr_settings_view(cx).into_any_element(),
            NavTab::DiscordRpc => self.render_discord_view(cx).into_any_element(),
            NavTab::AppSettings => self.render_app_settings_view(cx).into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .bg(bg)
            .text_color(fg)
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_6()
                    .overflow_hidden()
                    .children(self.render_banner(cx))
                    .child(content),
            )
    }
}
