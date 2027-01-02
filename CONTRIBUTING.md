# Contributing

You need Rust 1.90 or newer and the libraries listed in
[Building from source](README.md#building-from-source).

```sh
cargo test --locked --workspace
```

The tests need no Spotify account, network, or sound card. Those marked
`#[ignore]` do, or need files named in the reason given there. The **Test**
workflow runs the others on Linux, Windows, and macOS for every push and pull
request.

| Path | Contents |
| --- | --- |
| `crates/oxify` | Desktop app |
| `crates/oxify-cli` | Command-line client |
| `crates/oxify-player` | Queue, playback, and track loading |
| `crates/oxify-audio` | Decoding, output, and effects |
| `crates/oxify-core` | Sign-in, Spotify requests, and the audio cache |
| `crates/oxify-proto` | Spotify message definitions |
| `vendor/rust-glass` | UI library |
| `themes` | Color themes of the gallery and the guides for themes, see its [README](themes/README.md) |

Please add a test for a bug you fix, and keep tokens, account names, and device
IDs out of issues and logs. New text in the app needs a translation in every
file of `crates/oxify/src/i18n`. If your own language is missing, copy a pair
of these files and add it in `i18n/mod.rs`.

Keep licensing and attribution notices intact. The Oxify Stem feature is covered
by [`LICENSE-STEM`](LICENSE-STEM); do not remove or alter `LICENSE-STEM` or the
required SPDX/copyright headers in the Stem-scoped files listed there.

On Linux, `scripts/ui-lab.sh walk` clicks through the interface on made-up data
and saves pictures of it, and `scripts/ui-lab.sh run` opens it in a window.

## With an AI assistant

- For a theme, which is written in Rust, or a color theme, which is a CSS file
  with colors, give it [themes/AGENTS.md](themes/AGENTS.md).
- For the rest of the code, give it the
  [Oxify skill](.agents/skills/oxify/SKILL.md). Assistants that know skills
  find it on their own. It has the map of the code and the rules a change has to
  follow.

Read what it wrote before you open the pull request, and try it in the app.

Releases are described in [MACOS.md](MACOS.md#building-with-github-actions).
