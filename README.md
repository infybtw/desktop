# Twir Desktop

Native [GPUI](https://www.gpui.rs/) desktop companion for [Twir](https://twir.app) — zero WebView, low memory footprint, cross-platform (Windows, macOS, Linux).

## Features

- **Twir OAuth 2.0 (PKCE S256):** Public native client sign-in via system browser + loopback `127.0.0.1` callback, with atomic refresh-token rotation.
- **Native Song Requests Player:** Plays YouTube song requests natively without WebView (`yt-dlp` stream resolution + `stream-download` + `rodio`/Symphonia), synced with Twir's queue, volume, skip, and unplayable-track handling. Includes 1-click managed `yt-dlp` installation.
- **Song Requests Settings:** Full editor synced with `GET/PUT /api/v1/song-requests/settings` (mode, toggles, queue limits, viewer limits, track limits).
- **Cross-Platform Discord Rich Presence:** Local Discord IPC (`ActivityType::Listening`, `StatusDisplayType::Details`, cover art, live progress bar, track link button) across Windows, macOS, and Linux. Supports Song Requests playback and Twir Now Playing (Spotify, Last.fm, VK, Trula).
- **Velopack.io Auto-Updates:** Integrated `VelopackApp` bootstrap and S3/HTTP feed updater (`UpdateManager` + `HttpSource`).

## Setup

### 1. Create a Twir Public OAuth Application

1. Open **Twir Dashboard -> Applications** (`https://twir.app/dashboard/applications`).
2. Create a **Public** OAuth application (no client secret).
3. Add redirect URI:
   ```
   http://127.0.0.1/callback
   ```
   *(Twir allows any ephemeral loopback port for a registered `127.0.0.1` callback.)*
4. Copy the **Client ID** and paste it in the sign-in screen (or export `TWIR_OAUTH_CLIENT_ID`).

### 2. Create a Discord Application (for Rich Presence)

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and create an app named **Twir** (or your preferred display name).
2. Copy the **Application ID** and enter it in **Discord RPC** settings (or export `TWIR_DISCORD_APP_ID`).

### 3. Configure `.env` (baked at build time)

Copy `.env.example` to `.env` and set your public OAuth Client ID and Discord Application ID:

```bash
cp .env.example .env
```

`build.rs` reads `.env` (or shell environment variables) at compile time so official builds ship pre-configured:

- `TWIR_ORIGIN` — default `https://twir.app`
- `TWIR_OAUTH_CLIENT_ID` — public OAuth Client ID
- `TWIR_DISCORD_APP_ID` — Discord Application ID
- `TWIR_UPDATE_URL` — Velopack S3/HTTP update feed URL

### 4. Run Locally

```bash
cargo run
```

## Packaging with Velopack

Install the Velopack CLI:

```bash
dotnet tool update -g vpk
```

Build and package for the current OS:

```bash
./scripts/pack-velopack.sh
```

Upload `./Releases` to any S3-compatible bucket (AWS S3, Cloudflare R2, MinIO, etc.) and point `TWIR_UPDATE_URL` to its public URL.
