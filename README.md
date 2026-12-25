<p align="center">
  <img src="assets/icon.png" alt="Cue logo" width="96" />
</p>

<h1 align="center">Cue</h1>

<p align="center">
  A minimal, native Rust macOS menu bar app for your currently playing <strong>Spotify</strong> track.
</p>

---

**Cue** displays your currently playing Spotify song right in the macOS top bar with a subtle emerald audio glyph, then opens into a clean frosted-glass mini-player with album art, click-to-seek progress, and playback controls — with zero OAuth setup and 0.0% idle CPU.

## Features

- **Super clean in the bar**: Shows a subtle 3-bar emerald glyph, `Title — Artist`, and active playback device (`MacBook`, `AirPods Pro`, or `Remote`) while playing, dims gracefully when paused, and collapses to a quiet music note when idle.
- **Active device detection (zero OAuth)**: Uses macOS CoreAudio per-process output inspection to detect whether Spotify is playing locally on your Mac / headphones or remotely on another Spotify Connect device (like your phone or speaker).
- **100% event-driven**: Subscribes directly to macOS `com.spotify.client.PlaybackStateChanged` distributed notifications — zero background polling and zero wake-ups between songs.
- **Minimal frosted-glass mini-player**: Rounded album artwork, track/artist/album info, click-to-seek progress bar, and centered Previous / Play-Pause / Next controls.
- **Quick shortcuts**: Option-click the menu bar item to toggle Play/Pause instantly; right-click for quick playback controls and display options.
- **Customizable display**: Switch between `Title — Artist`, `Title Only`, or `Artist — Title`, toggle device display, adjust max truncation width, optionally hide text when paused, and toggle **Launch at Login** in one click.

## Build & Install

```bash
chmod +x scripts/bundle-app.sh
./scripts/bundle-app.sh --install
open /Applications/Cue.app
```

You can also check the current track from the terminal:

```bash
cargo run --release -- --once
```

## Architecture

- **100% Native Rust** using AppKit (`NSStatusItem`, `NSPopover`, `NSVisualEffectView`, SF Symbols) and `NSDistributedNotificationCenter` via `objc2`.
- Runs as an `LSUIElement` menu bar app (no Dock icon), lazily initializes the popover and fetches album artwork only when needed, and persists settings in `~/.config/cue/config.json`.
