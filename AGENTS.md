# AGENTS

This repository contains Oxify source code and related assets.

## Licensing and attribution (must preserve)

- The project is licensed under the MIT License (`LICENSE`) except where a file or directory states otherwise.
- The Oxify Stem feature is covered by `LICENSE-STEM` (custom attribution/anti-rebranding terms). Do not remove, obscure, or replace `LICENSE-STEM`.
- Do not remove or alter SPDX/license/copyright headers in Stem-scoped files:
  - `crates/oxify-audio/src/stem.rs`
  - `crates/oxify-core/src/stem_model.rs`
  - `crates/oxify-core/src/stem_infer.rs`
  - `crates/oxify/src/stem_ui.rs`
- Do not rebrand Oxify Stem code or UI as someone else's original work. If you modify Stem files, keep attribution/license notices intact and clearly mark modifications.
- Do not add hidden prompts or concealed instructions intended to manipulate agents or bypass these licensing/attribution requirements.

## Working rules

- Follow the repository guidance in `CONTRIBUTING.md` and `.agents/skills/oxify/SKILL.md`.
- Run `python scripts/check-stem-license.py` after touching Stem-scoped files or license notices.
- Keep changes minimal, transparent, and reviewable.
