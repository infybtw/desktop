# Twir Desktop

Native [GPUI](https://www.gpui.rs/) desktop companion for [Twir](https://twir.app) — zero WebView, low memory footprint, cross-platform (Windows, macOS, Linux).

## Download

Latest release & changelog: **[GitHub Releases](https://github.com/twirapp/desktop/releases/latest)**

| Platform | Direct Download (Always Latest) |
| --- | --- |
| **Windows (x64)** | [TwirDesktop-win-x64-Setup.exe](https://github.com/twirapp/desktop/releases/latest/download/TwirDesktop-win-x64-Setup.exe) |
| **macOS (Apple Silicon)** | [TwirDesktop-osx-arm64-Setup.pkg](https://github.com/twirapp/desktop/releases/latest/download/TwirDesktop-osx-arm64-Setup.pkg) |
| **Linux (x64)** | [TwirDesktop-linux-x64.AppImage](https://github.com/twirapp/desktop/releases/latest/download/TwirDesktop-linux-x64.AppImage) |

Checksums for every release are published in [`SHA256SUMS`](https://github.com/twirapp/desktop/releases/latest/download/SHA256SUMS).

## Features

- **Twir OAuth 2.0 (PKCE S256):** Public native client sign-in via system browser + loopback `127.0.0.1` callback, with atomic refresh-token rotation.
- **Native Song Requests Player & Fallback Playlist:** Plays YouTube song requests and fallback playlists natively without WebView (`yt-dlp` + `ffmpeg` + `rodio`/Symphonia), with synced Cinema Lyrics mode (LRCLIB), slide-out Up Next drawer, and transparent OBS overlays (`/overlay`, `/overlay?mode=lyrics`).
- **Song Requests Settings:** Full editor synced with `GET/PUT /api/v1/song-requests/settings` (mode, toggles, queue limits, viewer limits, track limits).
- **Cross-Platform Discord Rich Presence:** Local Discord IPC (`ActivityType::Listening`, `StatusDisplayType::Details`, cover art, live progress bar, track link button) across Windows, macOS, and Linux. Works with local playback, Web Dashboard, OBS Overlay, and Twir Now Playing (Spotify, Last.fm, VK, Trula).
- **Automatic Updates via GitHub Releases:** Integrated `VelopackApp` bootstrap and delta updates (`UpdateManager` + `GithubSource` / `AutoSource`), pulling directly from `https://github.com/twirapp/desktop`.

## Development Setup

### 1. Create a Twir Public OAuth Application

1. Open **Twir Dashboard -> Applications** (`https://twir.app/dashboard/applications`).
2. Create a **Public** OAuth application (no client secret).
3. Add redirect URI:
   ```
   http://127.0.0.1/callback
   ```
   *(Twir allows any ephemeral loopback port for a registered `127.0.0.1` callback.)*
4. Copy the **Client ID** and paste it in the sign-in screen (or set `TWIR_OAUTH_CLIENT_ID`).

### 2. Create a Discord Application (for Rich Presence)

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and create an app named **Twir** (or your preferred display name).
2. Copy the **Application ID** and set `TWIR_DISCORD_APP_ID`.

### 3. Configure `.env` (baked at build time)

Copy `.env.example` to `.env` and set your public OAuth Client ID and Discord Application ID:

```bash
cp .env.example .env
```

`build.rs` reads `.env` (or shell environment variables) at compile time so official builds ship pre-configured:

- `TWIR_ORIGIN` — default `https://twir.app`
- `TWIR_OAUTH_CLIENT_ID` — public OAuth Client ID
- `TWIR_DISCORD_APP_ID` — Discord Application ID
- `TWIR_UPDATE_URL` — optional override for the Velopack update source (defaults to `https://github.com/twirapp/desktop`)

### 4. Run Locally

```bash
cargo run
```

## Packaging & Releasing

Releases are built and published automatically by `.github/workflows/release.yml` on `vX.Y.Z` tag pushes (with per-architecture Velopack feeds, delta patches, `SHA256SUMS`, and auto-generated release notes).

To package locally for the current OS:

```bash
dotnet tool install --global vpk --version 1.3.39-g8d2844f
./scripts/pack-velopack.sh
```
