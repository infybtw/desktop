//! Root GPUI application state, background sync engine, and Twir Beta navigation shell.

mod auth_view;
mod discord_view;
mod hotkeys_view;
mod player_view;
mod sr_settings_view;
pub mod theme;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::*;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::config::{AppConfig, AppStore, CachedUserProfile, PresenceSource, StoredTokens};
use crate::discord_rpc::{DiscordRpcService, DiscordRpcStatus, PresenceTrack};
use crate::hotkeys::{HotkeyAction, HotkeyConfig, HotkeyService, HotkeysStatus, validate_config};
use crate::oauth;
use crate::player::{
    NativeAudioPlayer, PlaybackStatus, PlayerEvent, PlayerSnapshot, download_managed_ytdlp,
    list_output_devices,
};
use crate::twir_api::{
    NowPlayingTrack, PlaybackLease, PlaybackOutput, PlaybackState, QueueItem, SongRequestMode,
    SongRequestsSettings, TwirClient,
};
use crate::updater::{self, APP_VERSION, UpdateStatus};

const SYNC_INTERVAL: Duration = Duration::from_secs(2);
const UI_TICK_IDLE: Duration = Duration::from_millis(250);
const UI_TICK_VIDEO: Duration = Duration::from_millis(40);
const POSITION_SYNC_EVERY_TICKS: u32 = 3;
const HOTKEY_VOLUME_STEP: u8 = 5;
const DEFAULT_RESTORE_VOLUME: u8 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    SongRequests,
    Hotkeys,
    DiscordRpc,
    AppSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongRequestsSubTab {
    Playback,
    Settings,
}

/// Messages pushed from background Tokio tasks into the GPUI view.
#[derive(Debug)]
enum BgEvent {
    SignedIn(StoredTokens),
    SignInFailed(String),
    SignedOut,
    ProfileLoaded(Option<CachedUserProfile>),
    AvatarLoaded {
        url: String,
        image: Arc<Image>,
    },
    TrackThumbLoaded {
        video_id: String,
        image: Arc<Image>,
    },
    SyncSnapshot {
        queue: Vec<QueueItem>,
        current: Option<PlaybackState>,
        now_playing: Option<NowPlayingTrack>,
        playback_lease: Option<PlaybackLease>,
        lease_supported: bool,
        error: Option<String>,
    },
    PlaybackLeaseUpdated {
        lease: Option<PlaybackLease>,
        supported: bool,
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
    pub(crate) hotkeys: HotkeyService,
    bg_tx: mpsc::UnboundedSender<BgEvent>,

    pub(crate) active_tab: NavTab,
    pub(crate) sr_sub_tab: SongRequestsSubTab,
    pub(crate) signed_in: bool,
    pub(crate) auth_busy: bool,
    pub(crate) auth_show_advanced: bool,
    pub(crate) auth_error: Option<String>,

    pub(crate) profile: Option<CachedUserProfile>,
    pub(crate) avatar_url_loaded: Option<String>,
    pub(crate) avatar_image: Option<Arc<Image>>,
    pub(crate) logo_image: Arc<Image>,

    pub(crate) thumb_video_id: Option<String>,
    pub(crate) thumb_image: Option<Arc<Image>>,
    pub(crate) video_frame: Option<Arc<RenderImage>>,
    retired_video_frames: Vec<Arc<RenderImage>>,
    pub(crate) output_devices: Vec<String>,
    pub(crate) seek_dragging_ratio: Option<f32>,
    last_seek_slider_val: i32,
    ignore_seek_events: bool,
    last_nonzero_volume: u8,
    volume_slider_dirty: bool,
    ignore_volume_events: bool,
    pub(crate) hotkey_validation_errors: HashMap<HotkeyAction, String>,

    pub(crate) queue: Vec<QueueItem>,
    pub(crate) remote_playback: Option<PlaybackState>,
    pub(crate) playback_instance_id: Uuid,
    pub(crate) playback_lease: Option<PlaybackLease>,
    pub(crate) lease_supported: bool,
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
    pub(crate) channel_id_input: Entity<InputState>,
    pub(crate) platform_id_input: Entity<InputState>,
    pub(crate) ytdlp_path_input: Entity<InputState>,
    pub(crate) volume_slider: Entity<SliderState>,
    pub(crate) seek_slider: Entity<SliderState>,
    hotkey_inputs: [Entity<InputState>; 6],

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
        let cached_profile = if signed_in {
            config.cached_profile.clone()
        } else {
            None
        };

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
            store.media_cache_dir(),
            config.volume,
            config.video_enabled,
            config.audio_output_device.clone(),
            config.ytdlp_path.clone(),
        );
        let output_devices = list_output_devices();
        let discord =
            DiscordRpcService::spawn(config.discord_rpc_enabled, config.resolved_discord_app_id());
        let (hotkeys, mut hotkey_rx) = HotkeyService::start(&config.hotkeys);

        let (bg_tx, mut bg_rx) = mpsc::unbounded_channel::<BgEvent>();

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
        let channel_id_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional Twir Channel UUID (auto-filled when userinfo is available)")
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

        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .default_value(f32::from(config.volume))
        });
        let seek_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1000.0)
                .step(1.0)
                .default_value(0.0)
        });
        let hotkey_inputs = HotkeyAction::ALL.map(|action| {
            let value = config.hotkeys.binding(action).to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(action.placeholder())
                    .default_value(value)
            })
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
            if this.ignore_volume_events {
                return;
            }
            if let SliderEvent::Change(val) = event {
                let vol = val.start().round().clamp(0.0, 100.0) as u8;
                this.on_volume_changed(vol, cx);
            }
        });
        let seek_sub = cx.subscribe(&seek_slider, |this, _, event: &SliderEvent, cx| {
            if this.ignore_seek_events {
                return;
            }
            match event {
                SliderEvent::Change(val) => {
                    this.seek_dragging_ratio = Some((val.start() / 1000.0).clamp(0.0, 1.0));
                    cx.notify();
                }
                SliderEvent::Release(val) => {
                    let ratio = (val.start() / 1000.0).clamp(0.0, 1.0);
                    this.seek_dragging_ratio = None;
                    let duration = this.current_track_duration_secs();
                    if duration > 0 {
                        let target = f64::from(ratio) * (duration as f64);
                        this.seek_to(target, cx);
                    }
                }
            }
        });

        cx.spawn(async move |this, cx| {
            let mut sync_elapsed = Duration::from_secs(10);
            let mut fast_tick = false;
            loop {
                let tick = if fast_tick {
                    UI_TICK_VIDEO
                } else {
                    UI_TICK_IDLE
                };
                cx.background_executor().timer(tick).await;
                sync_elapsed += tick;

                let mut drained = Vec::new();
                while let Ok(ev) = bg_rx.try_recv() {
                    drained.push(ev);
                }

                let should_sync = sync_elapsed >= SYNC_INTERVAL;
                if should_sync {
                    sync_elapsed = Duration::ZERO;
                }

                let mut next_fast = false;
                let alive = this.update(cx, |app, cx| {
                    for ev in drained {
                        app.handle_bg_event(ev, cx);
                    }
                    app.audio_snapshot = app.audio.snapshot();
                    app.discord_status = app.discord.status();
                    app.poll_video_frame();
                    next_fast = app.config.video_enabled
                        && app.audio_snapshot.status == PlaybackStatus::Playing;
                    if should_sync {
                        app.trigger_background_sync();
                    }
                    cx.notify();
                });
                fast_tick = next_fast;
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            while let Some(action) = hotkey_rx.recv().await {
                if this
                    .update(cx, |app, cx| {
                        app.handle_hotkey_action(action, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let audio_snapshot = audio.snapshot();
        let discord_status = discord.status();
        let last_nonzero_volume = if config.volume > 0 {
            config.volume
        } else {
            DEFAULT_RESTORE_VOLUME
        };
        let auth_show_advanced = config.oauth_client_id.trim().is_empty();
        let logo_image = Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            theme::TWIR_LOGO_SVG.to_vec(),
        ));

        let mut app = Self {
            store,
            rt,
            config,
            api,
            audio,
            discord,
            hotkeys,
            bg_tx,
            active_tab: NavTab::SongRequests,
            sr_sub_tab: SongRequestsSubTab::Playback,
            signed_in,
            auth_busy: false,
            auth_show_advanced,
            auth_error: None,
            profile: cached_profile,
            avatar_url_loaded: None,
            avatar_image: None,
            logo_image,
            thumb_video_id: None,
            thumb_image: None,
            video_frame: None,
            retired_video_frames: Vec::new(),
            output_devices,
            seek_dragging_ratio: None,
            last_seek_slider_val: 0,
            ignore_seek_events: false,
            last_nonzero_volume,
            volume_slider_dirty: false,
            ignore_volume_events: false,
            hotkey_validation_errors: HashMap::new(),
            queue: Vec::new(),
            remote_playback: None,
            playback_instance_id: Uuid::new_v4(),
            playback_lease: None,
            lease_supported: true,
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
            channel_id_input,
            platform_id_input,
            ytdlp_path_input,
            volume_slider,
            seek_slider,
            hotkey_inputs,
            sr_max_requests_input,
            sr_skip_votes_input,
            sr_user_max_input,
            sr_user_watch_input,
            sr_user_messages_input,
            sr_user_follow_input,
            sr_song_min_len_input,
            sr_song_max_len_input,
            sr_song_min_views_input,
            _subscriptions: vec![volume_sub, seek_sub],
        };

        if let Some(url) = app.profile.as_ref().and_then(|p| p.avatar.clone()) {
            app.request_avatar_load(url);
        }
        if app.signed_in {
            app.fetch_user_profile();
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
                self.banner_info = Some("Signed in to Twir.".to_owned());
                if let Err(err) = self.store.save_tokens(&tokens) {
                    self.banner_error = Some(format!("Failed to save tokens: {err}"));
                }
                let api = self.api.clone();
                self.rt.spawn(async move {
                    api.set_tokens(Some(tokens)).await;
                });
                self.fetch_user_profile();
                self.fetch_sr_settings();
                self.trigger_background_sync();
            }
            BgEvent::SignInFailed(msg) => {
                self.auth_busy = false;
                self.auth_error = Some(msg);
            }
            BgEvent::SignedOut => {
                self.signed_in = false;
                self.profile = None;
                self.avatar_image = None;
                self.avatar_url_loaded = None;
                self.config.cached_profile = None;
                let _ = self.store.save_config(&self.config);
                self.queue.clear();
                self.remote_playback = None;
                self.playback_lease = None;
                self.sr_settings = None;
                self.audio.stop();
                self.discord.set_track(None);
                self.banner_info = Some("Signed out of Twir.".to_owned());
            }
            BgEvent::ProfileLoaded(profile) => {
                if let Some(prof) = profile {
                    if let Some(cid) = prof.channel_id
                        && self.config.channel_id.is_none()
                    {
                        self.config.channel_id = Some(cid);
                        let api = self.api.clone();
                        let origin = self.config.normalized_origin();
                        let client_id = self.config.oauth_client_id.clone();
                        self.rt.spawn(async move {
                            api.update_connection(origin, client_id, Some(cid)).await;
                        });
                    }
                    if let Some(avatar_url) = prof.avatar.clone()
                        && self.avatar_url_loaded.as_deref() != Some(avatar_url.as_str())
                    {
                        self.request_avatar_load(avatar_url);
                    }
                    self.config.cached_profile = Some(prof.clone());
                    let _ = self.store.save_config(&self.config);
                    self.profile = Some(prof);
                }
            }
            BgEvent::AvatarLoaded { url, image } => {
                self.avatar_url_loaded = Some(url);
                self.avatar_image = Some(image);
            }
            BgEvent::TrackThumbLoaded { video_id, image } => {
                if self
                    .remote_playback
                    .as_ref()
                    .is_some_and(|p| p.video_id == video_id)
                {
                    self.thumb_video_id = Some(video_id);
                    self.thumb_image = Some(image);
                }
            }
            BgEvent::SyncSnapshot {
                queue,
                current,
                now_playing,
                playback_lease,
                lease_supported,
                error,
            } => {
                self.queue = queue;
                self.remote_playback = current;
                self.now_playing = now_playing;
                self.lease_supported = lease_supported;
                if lease_supported {
                    self.playback_lease = playback_lease;
                } else {
                    self.playback_lease = None;
                }
                if let Some(err) = error {
                    self.banner_error = Some(err);
                } else {
                    self.banner_error = None;
                }
                self.ensure_current_thumbnail();
                self.reconcile_local_audio();
                self.prefetch_upcoming_track();
                self.reconcile_discord_presence();
            }
            BgEvent::PlaybackLeaseUpdated { lease, supported } => {
                self.lease_supported = supported;
                self.playback_lease = if supported { lease } else { None };
                self.reconcile_local_audio();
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
                        self.banner_info = Some("Song Requests settings saved.".to_owned());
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

    fn request_avatar_load(&mut self, url: String) {
        self.avatar_url_loaded = Some(url.clone());
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Some(image) = api.fetch_gpui_image(&url).await {
                let _ = tx.send(BgEvent::AvatarLoaded { url, image });
            }
        });
    }

    fn poll_video_frame(&mut self) {
        let next = self.audio.latest_video_frame();
        let changed = match (&self.video_frame, &next) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        };
        if changed {
            if let Some(old) = self.video_frame.take() {
                self.retired_video_frames.push(old);
            }
            self.video_frame = next;
        }
    }

    fn prefetch_upcoming_track(&self) {
        if !self.config.local_audio_enabled || !self.has_desktop_playback_lease() {
            return;
        }
        let current_vid = self
            .remote_playback
            .as_ref()
            .map(|p| p.video_id.as_str())
            .filter(|s| !s.is_empty());
        let local_vid = self.audio_snapshot.video_id.as_deref();
        if let Some(next_item) = self.queue.iter().find(|item| {
            Some(item.id.as_str()) != current_vid && Some(item.id.as_str()) != local_vid
        }) {
            self.audio.prefetch(next_item.id.clone());
        }
    }

    pub(crate) fn current_track_duration_secs(&self) -> i64 {
        let Some(current) = self.remote_playback.as_ref() else {
            return 0;
        };
        self.queue
            .iter()
            .find(|item| item.id == current.video_id)
            .map(|q| q.duration_seconds)
            .unwrap_or(0)
    }

    pub(crate) fn seek_to(&mut self, position_secs: f64, cx: &mut Context<Self>) {
        let clamped = position_secs.max(0.0);
        if let Some(remote) = self.remote_playback.as_mut() {
            remote.position = clamped;
        }
        if self.config.local_audio_enabled && self.has_desktop_playback_lease() {
            self.audio.seek(clamped);
        }
        if self.signed_in {
            let api = self.api.clone();
            self.rt.spawn(async move {
                let _ = api.song_requests_update_position(clamped).await;
            });
        }
        cx.notify();
    }

    fn sync_volume_slider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.volume_slider_dirty {
            return;
        }
        self.volume_slider_dirty = false;
        let vol = f32::from(self.config.volume);
        self.ignore_volume_events = true;
        self.volume_slider.update(cx, |slider, cx| {
            slider.set_value(vol, window, cx);
        });
        self.ignore_volume_events = false;
    }

    fn sync_seek_slider(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.seek_dragging_ratio.is_some() {
            return;
        }
        let duration = self.current_track_duration_secs();
        let pos = if self.audio_snapshot.status == PlaybackStatus::Playing
            || self.audio_snapshot.status == PlaybackStatus::Paused
        {
            self.audio_snapshot.position_secs
        } else {
            self.remote_playback
                .as_ref()
                .map(|p| p.position)
                .unwrap_or(0.0)
        };
        let target_permille = if duration > 0 {
            ((pos / duration as f64).clamp(0.0, 1.0) * 1000.0).round() as i32
        } else {
            0
        };
        if (target_permille - self.last_seek_slider_val).abs() >= 2 {
            self.last_seek_slider_val = target_permille;
            self.ignore_seek_events = true;
            self.seek_slider.update(cx, |slider, cx| {
                slider.set_value(target_permille as f32, window, cx);
            });
            self.ignore_seek_events = false;
        }
    }

    pub(crate) fn toggle_video_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.config.video_enabled = enabled;
        let _ = self.store.save_config(&self.config);
        self.audio.set_video_enabled(enabled);
        if !enabled && let Some(old) = self.video_frame.take() {
            self.retired_video_frames.push(old);
        }
        if let Some(remote) = &self.remote_playback
            && remote.is_playing
            && self.config.local_audio_enabled
        {
            self.audio.play(
                remote.video_id.clone(),
                self.audio_snapshot.position_secs.max(remote.position),
            );
        }
        cx.notify();
    }

    pub(crate) fn cycle_output_device(&mut self, cx: &mut Context<Self>) {
        self.output_devices = list_output_devices();
        let next_device = match self.config.audio_output_device.as_deref() {
            None => self.output_devices.first().cloned(),
            Some(current) => match self.output_devices.iter().position(|d| d == current) {
                Some(idx) if idx + 1 < self.output_devices.len() => {
                    Some(self.output_devices[idx + 1].clone())
                }
                _ => None,
            },
        };
        self.config.audio_output_device = next_device.clone();
        let _ = self.store.save_config(&self.config);
        self.audio.set_output_device(next_device);
        // Restart active stream at current position so the new output device applies immediately.
        if let Some(remote) = &self.remote_playback
            && remote.is_playing
            && self.config.local_audio_enabled
        {
            let pos = self.audio_snapshot.position_secs.max(remote.position);
            self.audio.stop();
            self.audio.play(remote.video_id.clone(), pos);
        }
        cx.notify();
    }

    pub(crate) fn refresh_output_devices(&mut self, cx: &mut Context<Self>) {
        self.output_devices = list_output_devices();
        cx.notify();
    }

    fn ensure_current_thumbnail(&mut self) {
        let Some(video_id) = self
            .remote_playback
            .as_ref()
            .map(|p| p.video_id.clone())
            .filter(|id| !id.is_empty())
        else {
            self.thumb_video_id = None;
            self.thumb_image = None;
            return;
        };

        if self.thumb_video_id.as_deref() == Some(video_id.as_str()) {
            return;
        }
        self.thumb_video_id = Some(video_id.clone());
        self.thumb_image = None;

        let url = format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg");
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Some(image) = api.fetch_gpui_image(&url).await {
                let _ = tx.send(BgEvent::TrackThumbLoaded { video_id, image });
            }
        });
    }

    pub(crate) fn fetch_user_profile(&self) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Ok(profile) = api.fetch_user_profile().await {
                let _ = tx.send(BgEvent::ProfileLoaded(profile));
            }
        });
    }

    pub(crate) fn trigger_background_sync(&self) {
        let signed_in = self.signed_in;
        let channel_id = self.config.channel_id;
        let source = self.config.presence_source;
        let local_audio_enabled = self.config.local_audio_enabled;
        let instance_id = self.playback_instance_id;
        let lease_supported = self.lease_supported;
        let api = self.api.clone();
        let tx = self.bg_tx.clone();

        if !signed_in && channel_id.is_none() {
            return;
        }

        self.rt.spawn(async move {
            let mut error = None;
            let mut next_lease_supported = lease_supported;
            let (queue, current, playback_lease) = if signed_in {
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
                let lease = if next_lease_supported {
                    if local_audio_enabled {
                        match api
                            .song_requests_playback_lease(
                                PlaybackOutput::Desktop,
                                instance_id,
                                false,
                            )
                            .await
                        {
                            Ok(lease) => Some(lease),
                            Err(err) if err.is_unsupported_endpoint() => {
                                next_lease_supported = false;
                                None
                            }
                            Err(_) => None,
                        }
                    } else {
                        match api.song_requests_playback_output().await {
                            Ok(output) => Some(PlaybackLease {
                                output,
                                granted: false,
                            }),
                            Err(err) if err.is_unsupported_endpoint() => {
                                next_lease_supported = false;
                                None
                            }
                            Err(_) => None,
                        }
                    }
                } else {
                    None
                };
                (q, c, lease)
            } else {
                (Vec::new(), None, None)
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
                playback_lease,
                lease_supported: next_lease_supported,
                error,
            });
        });
    }

    pub(crate) fn has_desktop_playback_lease(&self) -> bool {
        if !self.lease_supported {
            return true;
        }
        self.playback_lease
            .is_some_and(|lease| lease.output == PlaybackOutput::Desktop && lease.granted)
    }

    pub(crate) fn playback_lease_hint(&self) -> Option<(String, Hsla)> {
        if !self.signed_in || !self.lease_supported {
            return None;
        }
        let lease = self.playback_lease?;
        if !self.config.local_audio_enabled {
            return Some((
                format!("Twir output: {}", lease.output.label()),
                theme::ink_muted(),
            ));
        }
        match (lease.output, lease.granted) {
            (PlaybackOutput::Desktop, true) => Some((
                "Exclusive Desktop lease active".to_owned(),
                theme::status_success_text(),
            )),
            (PlaybackOutput::Desktop, false) => Some((
                "Waiting for previous player to stop...".to_owned(),
                theme::status_warning_text(),
            )),
            (other, _) => Some((
                format!("Active output: {} (muted here)", other.label()),
                theme::status_warning_text(),
            )),
        }
    }

    fn reconcile_local_audio(&mut self) {
        let is_youtube_mode = self
            .sr_settings
            .as_ref()
            .is_none_or(|s| s.mode == SongRequestMode::Youtube);

        if !self.config.local_audio_enabled
            || !is_youtube_mode
            || !self.has_desktop_playback_lease()
        {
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
        if !client_id.trim().is_empty() {
            self.config.oauth_client_id = client_id.trim().to_owned();
        }
        self.config.apply_compiled_defaults();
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
        let instance_id = self.playback_instance_id;
        let should_release = self.signed_in && self.lease_supported;
        self.rt.spawn(async move {
            if should_release {
                let _ = api
                    .song_requests_playback_lease(PlaybackOutput::Desktop, instance_id, true)
                    .await;
            }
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

    pub(crate) fn toggle_accept_requests(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let Some(mut settings) = self.sr_settings.clone() else {
            return;
        };
        settings.enabled = enabled;
        self.sr_settings = Some(settings.clone());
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

    pub(crate) fn on_volume_changed(&mut self, volume: u8, cx: &mut Context<Self>) {
        if self.config.volume == volume {
            return;
        }
        if volume > 0 {
            self.last_nonzero_volume = volume;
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

    pub(crate) fn handle_hotkey_action(&mut self, action: HotkeyAction, cx: &mut Context<Self>) {
        match action {
            HotkeyAction::PlayPause => {
                if !self.signed_in {
                    return;
                }
                let is_playing = self.remote_playback.as_ref().is_some_and(|p| p.is_playing);
                if is_playing {
                    if let Some(remote) = self.remote_playback.as_mut() {
                        remote.is_playing = false;
                    }
                    self.pause_playback();
                    cx.notify();
                } else if let Some(vid) = self
                    .remote_playback
                    .as_ref()
                    .map(|p| p.video_id.clone())
                    .filter(|id| !id.is_empty())
                    .or_else(|| self.queue.first().map(|q| q.id.clone()))
                {
                    if let Some(remote) = self.remote_playback.as_mut()
                        && remote.video_id == vid
                    {
                        remote.is_playing = true;
                    }
                    self.play_video(vid);
                    cx.notify();
                }
            }
            HotkeyAction::Skip => {
                if !self.signed_in {
                    return;
                }
                self.skip_track();
                cx.notify();
            }
            HotkeyAction::VolumeUp => {
                let next = self
                    .config
                    .volume
                    .saturating_add(HOTKEY_VOLUME_STEP)
                    .min(100);
                self.volume_slider_dirty = true;
                self.on_volume_changed(next, cx);
            }
            HotkeyAction::VolumeDown => {
                let next = self.config.volume.saturating_sub(HOTKEY_VOLUME_STEP);
                self.volume_slider_dirty = true;
                self.on_volume_changed(next, cx);
            }
            HotkeyAction::MuteToggle => {
                let next = if self.config.volume > 0 {
                    self.last_nonzero_volume = self.config.volume;
                    0
                } else {
                    self.last_nonzero_volume.clamp(1, 100)
                };
                self.volume_slider_dirty = true;
                self.on_volume_changed(next, cx);
            }
            HotkeyAction::ToggleRequests => {
                if !self.signed_in {
                    return;
                }
                if let Some(settings) = &self.sr_settings {
                    let next_enabled = !settings.enabled;
                    self.toggle_accept_requests(next_enabled, cx);
                } else {
                    self.fetch_sr_settings();
                }
            }
        }
    }

    pub(crate) fn hotkey_input(&self, action: HotkeyAction) -> &Entity<InputState> {
        &self.hotkey_inputs[action.index()]
    }

    pub(crate) fn toggle_hotkeys_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.config.hotkeys.enabled = enabled;
        self.hotkey_validation_errors.clear();
        if let Err(err) = self.store.save_config(&self.config) {
            self.banner_error = Some(format!("Failed to save config: {err}"));
            cx.notify();
            return;
        }
        let status = self.hotkeys.apply_config(&self.config.hotkeys);
        self.banner_error = None;
        self.banner_info = Some(format!("Global hotkeys: {}", status.label()));
        cx.notify();
    }

    pub(crate) fn clear_hotkey_input(
        &mut self,
        action: HotkeyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hotkey_inputs[action.index()].update(cx, |state, cx| {
            state.set_value(String::new(), window, cx);
        });
        self.hotkey_validation_errors.remove(&action);
        cx.notify();
    }

    pub(crate) fn reset_hotkeys_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = HotkeyConfig {
            enabled: self.config.hotkeys.enabled,
            ..HotkeyConfig::default()
        };
        for action in HotkeyAction::ALL {
            let value = defaults.binding(action).to_owned();
            self.hotkey_inputs[action.index()].update(cx, |state, cx| {
                state.set_value(value, window, cx);
            });
        }
        self.hotkey_validation_errors.clear();
        self.config.hotkeys = defaults;
        if let Err(err) = self.store.save_config(&self.config) {
            self.banner_error = Some(format!("Failed to save config: {err}"));
            cx.notify();
            return;
        }
        let status = self.hotkeys.apply_config(&self.config.hotkeys);
        self.banner_error = None;
        self.banner_info = Some(format!("Reset hotkeys to defaults ({}).", status.label()));
        cx.notify();
    }

    pub(crate) fn save_hotkeys(&mut self, cx: &mut Context<Self>) {
        let mut next = HotkeyConfig {
            enabled: self.config.hotkeys.enabled,
            ..HotkeyConfig::default()
        };
        for action in HotkeyAction::ALL {
            let raw = self.hotkey_inputs[action.index()]
                .read(cx)
                .value()
                .trim()
                .to_owned();
            next.set_binding(action, raw);
        }

        if let Err(errors) = validate_config(&next) {
            let count = errors.len();
            self.hotkey_validation_errors = errors;
            self.banner_info = None;
            self.banner_error = Some(format!(
                "Could not save hotkeys: fix {count} invalid or duplicate shortcut(s) below."
            ));
            cx.notify();
            return;
        }

        self.hotkey_validation_errors.clear();
        self.config.hotkeys = next;
        if let Err(err) = self.store.save_config(&self.config) {
            self.banner_error = Some(format!("Failed to save config: {err}"));
            cx.notify();
            return;
        }

        let status = self.hotkeys.apply_config(&self.config.hotkeys);
        let reg_errors = self.hotkeys.binding_errors().len();
        if reg_errors > 0 {
            self.banner_info = None;
            self.banner_error = Some(format!(
                "Hotkeys saved, but {reg_errors} binding(s) could not be registered by the OS."
            ));
        } else {
            self.banner_error = None;
            self.banner_info = Some(match &status {
                HotkeysStatus::Disabled => "Hotkeys saved (currently disabled).".to_owned(),
                HotkeysStatus::Active(n) => format!("Hotkeys saved — {n} shortcut(s) active."),
                HotkeysStatus::Unavailable(reason) => {
                    format!("Hotkeys saved, but unavailable in this session: {reason}")
                }
            });
        }
        cx.notify();
    }

    pub(crate) fn claim_desktop_playback_output(&mut self, cx: &mut Context<Self>) {
        if !self.signed_in {
            return;
        }
        self.config.local_audio_enabled = true;
        let _ = self.store.save_config(&self.config);
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        let instance_id = self.playback_instance_id;
        self.rt.spawn(async move {
            match api
                .song_requests_set_playback_output(PlaybackOutput::Desktop)
                .await
            {
                Ok(_) => {
                    let lease = api
                        .song_requests_playback_lease(PlaybackOutput::Desktop, instance_id, false)
                        .await
                        .ok();
                    let _ = tx.send(BgEvent::PlaybackLeaseUpdated {
                        lease,
                        supported: true,
                    });
                }
                Err(err) if err.is_unsupported_endpoint() => {
                    let _ = tx.send(BgEvent::PlaybackLeaseUpdated {
                        lease: None,
                        supported: false,
                    });
                }
                Err(err) => {
                    let _ = tx.send(BgEvent::ActionError(format!(
                        "Could not switch playback output to Desktop: {err}"
                    )));
                }
            }
        });
        cx.notify();
    }

    pub(crate) fn toggle_local_audio(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.config.local_audio_enabled = enabled;
        let _ = self.store.save_config(&self.config);
        if !enabled {
            self.audio.stop();
            self.last_synced_video_id = None;
            self.last_synced_playing = false;
            if self.signed_in && self.lease_supported {
                let api = self.api.clone();
                let tx = self.bg_tx.clone();
                let instance_id = self.playback_instance_id;
                self.rt.spawn(async move {
                    if let Ok(lease) = api
                        .song_requests_playback_lease(PlaybackOutput::Desktop, instance_id, true)
                        .await
                    {
                        let _ = tx.send(BgEvent::PlaybackLeaseUpdated {
                            lease: Some(lease),
                            supported: true,
                        });
                    }
                });
            }
        } else if self.signed_in && self.lease_supported {
            self.claim_desktop_playback_output(cx);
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
        let raw_channel = self.channel_id_input.read(cx).value().trim().to_owned();
        let ytdlp_path = self.ytdlp_path_input.read(cx).value().trim().to_owned();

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

        self.config.channel_id = channel_id;
        self.config.ytdlp_path = ytdlp_path.clone();
        self.config.apply_compiled_defaults();

        if let Err(err) = self.store.save_config(&self.config) {
            self.banner_error = Some(format!("Failed to save config: {err}"));
            cx.notify();
            return;
        }

        self.discord.configure(
            self.config.discord_rpc_enabled,
            self.config.resolved_discord_app_id(),
        );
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
        let url = self.config.resolved_update_feed_url();
        if url.is_empty() {
            self.update_status = UpdateStatus::Error(
                "Auto-update feed URL is not configured in this build.".to_owned(),
            );
            cx.notify();
            return;
        }
        self.update_status = UpdateStatus::Checking;
        let tx = self.bg_tx.clone();
        cx.notify();

        self.rt.spawn_blocking(move || {
            let status = updater::check_for_updates(&url);
            let _ = tx.send(BgEvent::UpdateStatus(status));
        });
    }

    pub(crate) fn apply_velopack_update(&mut self, cx: &mut Context<Self>) {
        let url = self.config.resolved_update_feed_url();
        if url.is_empty() {
            self.update_status = UpdateStatus::Error(
                "Auto-update feed URL is not configured in this build.".to_owned(),
            );
            cx.notify();
            return;
        }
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
        let profile_card = self.render_profile_card(cx);
        let nav_item = |id: &'static str, label: &'static str, tab: NavTab| {
            let active = self.active_tab == tab;
            div()
                .id(id)
                .w_full()
                .h(px(34.))
                .px_2p5()
                .rounded_md()
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .bg(if active {
                    theme::bg_muted()
                } else {
                    gpui_kit::transparent_black()
                })
                .hover(|s| s.bg(theme::bg_accent_hover()))
                .text_sm()
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    theme::ink_primary()
                } else {
                    theme::ink_secondary()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.active_tab = tab;
                    if tab == NavTab::SongRequests && this.signed_in && this.sr_settings.is_none() {
                        this.fetch_sr_settings();
                    }
                    cx.notify();
                }))
                .child(label)
        };

        let discord_ok = matches!(self.discord_status, DiscordRpcStatus::Connected { .. });
        let hotkeys_status = self.hotkeys.status();
        let hotkeys_ok = hotkeys_status.is_active();
        let ytdlp_ok = self.audio_snapshot.ytdlp_path.is_some();
        let ffmpeg_ok = self.audio_snapshot.ffmpeg_path.is_some();

        div()
            .w(px(212.))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .bg(theme::bg_card())
            .border_r_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_3()
                    .pt_3()
                    // Twir brand row (mirrors BetaSidebar header)
                    .child(
                        div()
                            .h(px(36.))
                            .px_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        img(Arc::clone(&self.logo_image))
                                            .size(px(24.))
                                            .rounded_full(),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme::ink_primary())
                                            .child("Twir"),
                                    ),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(theme::bg_muted())
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child("DESKTOP"),
                            ),
                    )
                    // Beta Channel / Signed-in User Profile card
                    .child(profile_card)
                    // Navigation section
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .pt_1()
                            .child(
                                div()
                                    .px_2p5()
                                    .pb_1()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::ink_muted())
                                    .child("Workspace"),
                            )
                            .child(nav_item("nav-sr", "Song Requests", NavTab::SongRequests))
                            .child(nav_item("nav-hotkeys", "Hotkeys", NavTab::Hotkeys))
                            .child(nav_item("nav-discord", "Discord RPC", NavTab::DiscordRpc))
                            .child(nav_item("nav-app", "App & Updates", NavTab::AppSettings)),
                    ),
            )
            // Beta Sidebar Footer
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_3()
                    .py_3()
                    .border_t_1()
                    .border_color(theme::border_subtle())
                    .child(sidebar_status_row(
                        "Discord IPC",
                        if discord_ok {
                            "Connected"
                        } else if self.config.discord_rpc_enabled {
                            "Waiting"
                        } else {
                            "Off"
                        },
                        discord_ok,
                    ))
                    .child(sidebar_status_row(
                        "Hotkeys",
                        &hotkeys_status.short_label(),
                        hotkeys_ok,
                    ))
                    .child(sidebar_status_row(
                        "Media engine",
                        match (ytdlp_ok, ffmpeg_ok) {
                            (true, true) => "Video + Audio",
                            (true, false) => "Audio only",
                            (false, _) => "yt-dlp missing",
                        },
                        ytdlp_ok,
                    ))
                    .child(
                        div()
                            .pt_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .child(format!("v{APP_VERSION}"))
                            .child("GPUI Native"),
                    ),
            )
    }

    fn render_profile_card(&self, cx: &mut Context<Self>) -> Div {
        if !self.signed_in {
            return div()
                .w_full()
                .px_2p5()
                .py_2()
                .rounded_md()
                .bg(theme::bg_muted())
                .border_1()
                .border_color(theme::border_control())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::ink_primary())
                                .child("Not signed in"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::ink_muted())
                                .child("Connect Twir OAuth"),
                        ),
                );
        }

        let display_name = self
            .profile
            .as_ref()
            .map(|p| p.display_name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| self.config.channel_label.clone())
            .unwrap_or_else(|| "Twir Account".to_owned());

        let subtitle = match &self.profile {
            Some(p) if !p.login.is_empty() => format!("@{} · {}", p.login, p.platform),
            Some(p) => p.platform.clone(),
            None => "OAuth session active".to_owned(),
        };

        let is_live = self.profile.as_ref().is_some_and(|p| p.is_live);
        let initial = display_name
            .chars()
            .next()
            .unwrap_or('T')
            .to_uppercase()
            .to_string();

        let avatar_el: AnyElement = if let Some(image) = &self.avatar_image {
            img(Arc::clone(image))
                .size(px(32.))
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else {
            div()
                .size(px(32.))
                .rounded_full()
                .bg(theme::primary())
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::ink_primary())
                .child(initial)
                .into_any_element()
        };

        div()
            .w_full()
            .px_2p5()
            .py_2()
            .rounded_md()
            .bg(theme::bg_muted())
            .border_1()
            .border_color(theme::border_popover())
            .flex()
            .items_center()
            .gap_2p5()
            .child(
                div()
                    .relative()
                    .size(px(32.))
                    .child(avatar_el)
                    .children(is_live.then(|| {
                        div()
                            .absolute()
                            .bottom_0()
                            .right_0()
                            .size(px(9.))
                            .rounded_full()
                            .bg(theme::status_live())
                            .border_1()
                            .border_color(theme::bg_muted())
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::ink_primary())
                            .truncate()
                            .child(display_name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::ink_muted())
                            .truncate()
                            .child(subtitle),
                    ),
            )
            .child(
                Button::new("sidebar-profile-refresh")
                    .ghost()
                    .label("↻")
                    .on_click(cx.listener(|this, _, _, _| {
                        this.fetch_user_profile();
                    })),
            )
    }

    pub(crate) fn render_beta_page_header(
        &self,
        title: &'static str,
        subtitle: &'static str,
        tabs: Option<Div>,
        right_action: Option<AnyElement>,
    ) -> Div {
        div()
            .w_full()
            .border_b_1()
            .border_color(theme::border_subtle())
            .bg(theme::bg_canvas())
            .px_6()
            .pt_4()
            .pb(if tabs.is_some() { px(0.) } else { px(16.) })
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::ink_primary())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::ink_muted())
                                    .child(subtitle),
                            ),
                    )
                    .children(right_action),
            )
            .children(tabs)
    }

    fn render_banner(&self) -> Option<Div> {
        if let Some(err) = &self.banner_error {
            return Some(
                div()
                    .w_full()
                    .px_3p5()
                    .py_2()
                    .rounded_md()
                    .bg(theme::status_danger_bg())
                    .border_1()
                    .border_color(theme::status_danger())
                    .text_xs()
                    .text_color(theme::status_danger_text())
                    .child(err.clone()),
            );
        }
        if let Some(info) = &self.banner_info {
            return Some(
                div()
                    .w_full()
                    .px_3p5()
                    .py_2()
                    .rounded_md()
                    .bg(theme::status_accent_bg())
                    .border_1()
                    .border_color(theme::primary())
                    .text_xs()
                    .text_color(theme::status_accent_text())
                    .child(info.clone()),
            );
        }
        None
    }
}

fn sidebar_status_row(name: &str, value: &str, ok: bool) -> Div {
    let dot_color = if ok {
        theme::status_success()
    } else {
        theme::status_warning()
    };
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
                .child(div().size(px(7.)).rounded_full().bg(dot_color))
                .child(div().text_color(theme::ink_muted()).child(name.to_owned())),
        )
        .child(
            div()
                .text_color(theme::ink_secondary())
                .child(value.to_owned()),
        )
}

impl Render for TwirDesktopApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.retired_video_frames.drain(..) {
            let _ = window.drop_image(old);
        }
        self.sync_sr_inputs_if_dirty(window, cx);
        self.sync_volume_slider(window, cx);
        self.sync_seek_slider(window, cx);

        if !self.signed_in && self.active_tab == NavTab::SongRequests {
            return div()
                .size_full()
                .flex()
                .bg(theme::bg_canvas())
                .text_color(theme::ink_primary())
                .child(self.render_sidebar(cx))
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .p_6()
                        .gap_4()
                        .children(self.render_banner())
                        .child(self.render_auth_view(cx)),
                );
        }

        let page: AnyElement = match self.active_tab {
            NavTab::SongRequests => self.render_song_requests_page(cx).into_any_element(),
            NavTab::Hotkeys => self.render_hotkeys_view(cx).into_any_element(),
            NavTab::DiscordRpc => self.render_discord_view(cx).into_any_element(),
            NavTab::AppSettings => self.render_app_settings_view(cx).into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .bg(theme::bg_canvas())
            .text_color(theme::ink_primary())
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(page),
            )
    }
}
