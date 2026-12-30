<div align="center">

<img src="assets/oxify_logo.png" alt="Oxify logo" width="112" />

# Oxify

**A fast, native desktop Spotify client written in Rust.**

Custom glass UI · Pure-Rust audio pipeline · Offline playback · Multi-format audio export

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.2.4-purple.svg)](Cargo.toml)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

</div>

---

## Preview

<p align="center">
  <img src="docs/screenshots/home.png" alt="Oxify Home Screen" width="900" />
</p>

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
- **Lyrics & Readings** — Word- and line-synced lyrics from Spotify, LyricsPlus, lrc.red, AMLL, and LRCLIB, with animated sweep, offset controls, backing vocals, and romanization/reading support for Japanese, Korean, and Chinese.
- **Listening Tools** — Built-in equalizer, transition/mix editor with waveform view, mini player, Spotify Connect receiver, Discord Rich Presence (with activity choice), DJ X support, local file library, and global hotkeys.
- **Multi-Language UI** — Localized in English, Russian, Polish, German, Spanish, Indonesian, and French.

---

## Download

<!-- downloads:start -->
<table align="center">
  <tr>
    <td align="center" valign="top" width="30%">
      <br>
      <img src="docs/downloads/windows.svg" width="60" alt=""><br>
      <strong>Windows</strong><br>
      <sub>x64 · Setup</sub><br><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-windows-x86_64-Setup.exe"><img src="docs/downloads/download.svg" width="154" alt="Download Oxify for Windows"></a>
      <br><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-windows-x86_64.exe">Portable EXE</a>
    </td>
    <td align="center" valign="top" width="30%">
      <br>
      <img src="docs/downloads/macos.svg" width="60" alt=""><br>
      <strong>macOS</strong><br>
      <sub>Apple silicon &amp; Intel · 12+</sub><br><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-macos-universal.dmg"><img src="docs/downloads/download.svg" width="154" alt="Download Oxify for macOS (DMG)"></a>
      <br><br>
      <a href="MACOS.md#running-on-a-mac">First launch</a>
    </td>
    <td align="center" valign="top" width="40%">
      <br>
      <img src="docs/downloads/linux.svg" width="60" alt=""><br>
      <strong>Linux</strong><br>
      <sub>x86_64 · glibc 2.39+</sub><br><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/oxify_0.2.4_amd64.deb"><b>Ubuntu / Debian</b> · DEB</a><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/oxify-0.2.4-1.x86_64.rpm"><b>Fedora</b> · RPM</a><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/oxify-0.2.4-1-x86_64.pkg.tar.zst"><b>Arch / Manjaro</b> · PKG</a><br>
      <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-x86_64.AppImage"><b>Other distros</b> · AppImage</a>
    </td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/Cynredox/oxify/releases/tag/v0.2.4">Oxify 0.2.4</a>
  &nbsp;·&nbsp; <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-windows-x86_64.exe">Windows Portable</a>
  &nbsp;·&nbsp; <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/Oxify-0.2.4-macos-universal.zip">macOS ZIP</a>
  &nbsp;·&nbsp; <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/oxify-0.2.4-linux-x86_64.tar.gz">Linux tar.gz</a>
  &nbsp;·&nbsp; <a href="https://github.com/Cynredox/oxify/releases/download/v0.2.4/SHA256SUMS.txt">SHA-256 checksums</a>
</p>
<!-- downloads:end -->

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

When Spotify does not have the lyrics, Oxify also asks the open lyrics sources LyricsPlus, lrc.red, AMLL, and LRCLIB. Those requests send only the metadata needed to find the song: title, artist, album, track length, and — where available — ISRC and Spotify track ID. No account or listening data is sent.

---

## Install count

Official builds send one empty request a day, so the number of installs in use can be counted. It says only whether it is the first one this month and the first one ever. It carries no ID and no account or song data, and the server keeps only totals. Builds made without `OXIFY_PING_URL` never send it.

## Contributing

Contributions, bug reports, and feature ideas are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines.

---

## License

Oxify is distributed under the [MIT License](LICENSE).
