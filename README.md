<div align="center">

<img src="assets/oxify_logo.png" alt="Oxify logo" width="112" />

# Oxify

**A fast, native desktop Spotify client written in Rust.**

Custom glass UI · Pure-Rust audio pipeline · Offline playback · Multi-format audio export

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.2.0--alpha.1-purple.svg)](Cargo.toml)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

</div>

---

## Preview

<!-- Replace this placeholder with your home screen screenshot once ready:
<p align="center">
  <img src="assets/screenshot-home.png" alt="Oxify Home Screen" width="900" />
</p>
-->

> _Home screen screenshot coming soon._

---

## Highlights

- **Native Rust Performance** — Zero Electron or browser runtime. Audio decoding, playback, UI rendering, and disk caching all run natively on Windows, Linux, and macOS.
- **Two Interface Styles** — Switch between the custom **Liquid Glass** interface (with accent-aware controls and translucent panels) and the classic **Spotify** layout, plus shareable **Themes** and custom CSS hot-reload.
- **Instant Startup & Navigation** — A stale-while-revalidate disk page cache loads your sidebar, Home feed, Liked Songs, profile, and previously visited pages immediately while refreshing silently in the background.
- **Offline Listening** — Download tracks, albums, and playlists for offline playback with live per-track download spinners, theme-colored progress badges, and a downloaded album indicator in the sidebar.
- **Pure-Rust Audio Export (10 Formats)** — Export songs, albums, and playlists directly to your folder with **zero external tools (no ffmpeg/ffprobe)**:
  - **Lossy**: Ogg Vorbis (original stream copy), MP3 (`shine-rs`), AAC ADTS (`rusty_aac`), Ogg Opus (`rusty-opus`)
  - **Lossless / Uncompressed**: FLAC, WAV, M4A / ALAC, AIFF, CAF, AU
  - Configurable **bitrate** (`128 / 192 / 256 / 320 kbps`), **sample rate** (`Original / 44.1 / 48 / 96 kHz`), and **bit depth** (`16 / 24-bit`)
  - Complete embedded metadata (`TITLE`, multi-value `ARTIST`, `ALBUM`, `ALBUMARTIST`, track/disc numbers & totals, `DATE`, `YEAR`, `LABEL`, `COPYRIGHT`)
  - High-resolution cover art embedded in supported containers plus `cover.jpg` / `cover.png` saved inside per-album/playlist subfolders
  - Zero-padded filenames matching Spotify order (`01 - Artist - Title.<ext>`, `1-01 - ...` for multi-disc releases)
  - Optional synced **`.lrc` lyrics** sidecar files
- **Lyrics & Readings** — Word- and line-synced lyrics (Spotify + LRCLIB fallback) with animated sweep, offset controls, and romanization/reading support for Japanese, Korean, and Chinese.
- **Listening Tools** — Built-in equalizer, transition/mix editor with waveform view, mini player, Spotify Connect receiver, Discord Rich Presence (with activity choice), DJ X support, local file library, and global hotkeys.
- **Multi-Language UI** — Localized in English, Russian, Polish, German, Spanish, Indonesian, and French.

---

## Building from Source

### Prerequisites

- **Rust** toolchain (2021 edition, latest stable recommended)
- Platform audio/graphics development libraries:
  - **Windows**: MSVC build tools (no extra audio libs required)
  - **Linux**: see [LINUX.md](LINUX.md)
  - **macOS**: see [MACOS.md](MACOS.md)

### Commands

```bash
# Clone the repository
git clone https://github.com/Cynredox/oxify.git
cd oxify

# Run in release mode
cargo run --release -p oxify

# Build the full workspace
cargo build --locked --release --workspace

# Run unit tests
cargo test --locked --workspace
```

---

## Workspace Layout

| Crate | Responsibility |
|---|---|
| `crates/oxify-proto` | GraphQL and protobuf protocol definitions and endpoints |
| `crates/oxify-core` | Auth/session, Spotify clients, catalog, lyrics, canvas, DJ, downloads, tagging, and export converters |
| `crates/oxify-audio` | Audio decoding (Ogg/FLAC/local formats), `cpal` output, equalizer, and effects |
| `crates/oxify-player` | Background player service, queue, autoplay, prefetch, and playback decryption |
| `crates/oxify-cli` | CLI diagnostics and live checks |
| `crates/oxify` | Desktop application UI, controller, settings, page cache, and i18n catalogs |
| `vendor/rust-glass` | Vendored GPU-accelerated glass UI framework |

---

## Runtime Data

Oxify stores its own local configuration, cache, and offline manifest separately from other clients:

| Platform | Path |
|---|---|
| Windows | `%LOCALAPPDATA%\oxify` |
| Linux | `~/.local/share/oxify` |
| macOS | `~/Library/Application Support/oxify` |

Key files include `interface.json`, `prefs.json`, `local_files.json`, `cache/audio`, `cache/pages`, and `connect.log`. Auth tokens and session credentials are never committed or logged.

---

## Contributing

Contributions, bug reports, and feature ideas are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines.

---

## License & Attribution

Oxify is distributed under the [MIT License](LICENSE).

It began as an independent fork of [Rustify](https://github.com/Davidonchik/rustify) (`Copyright (c) 2026 Rustify contributors`) and is now developed independently as Oxify (`Copyright (c) 2026 Oxify contributors`).
