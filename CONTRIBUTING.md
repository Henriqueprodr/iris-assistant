# Contributing to Iris

Thanks for helping! Small, focused pull requests are easiest to review.

## Setup
Requirements: macOS 13+, Xcode Command Line Tools, Rust stable, Node.js 20+.
```sh
git clone https://github.com/Henriqueprodr/iris-assistant.git && cd iris-assistant/app
npm ci
sh bundle.sh                                     # build/Iris.app, ad-hoc signed
cargo test --manifest-path src-tauri/Cargo.toml  # Rust tests
npx tsc --noEmit                                 # UI type check
```
Ad-hoc builds change signature on every rebuild, so macOS may ask you to grant permissions again (Accessibility, Screen Recording…). Signing with your own identity avoids that: copy `.env.example` to `.env.local` (gitignored) and set `CODESIGN_IDENTITY`. `sh bundle.sh --install` installs to `/Applications/Iris.app` and starts it; the new copy tells an older one to quit.

For UI work, `npm run dev` serves the windows at http://localhost:1420; add `?preview` (for example `http://localhost:1420/?preview#/chat`) to render them with sample data instead of the Rust core.

To try Iris without touching your own data, point it at a throwaway folder: `IRIS_DATA_DIR=/tmp/iris-demo /path/to/Iris.app/Contents/MacOS/iris`.

## Project layout
- `app/ui/`: the windows in React + Tailwind: `widget/` (bar and chat), `overlay/` (cursor and drawings), `menu/` (menu-bar popover), `settings/`.
- `app/src-tauri/src/`: the Rust core.
  - `core.rs` is the state machine.
  - `agent.rs` and `ai.rs` are the streaming tool loop and the prompts.
  - `claude.rs` is the Claude Code brain. `control.rs`, `input.rs` and `mcp.rs` handle computer control.
  - `jobs.rs`, `projects.rs`, `skills.rs` and `memory.rs` hold the library.
  - `stt.rs` and `speech.rs` are voice; `screen.rs` and `look.rs` let it see; `windows.rs` and `macos.rs` manage panels.
  - `paths.rs` covers data locations and migration from older names.
- `app/native/`: Swift helpers. `stt-helper.swift` does on-device transcription; `look-helper.swift` reads windows through Accessibility and scrolls views.
- `app/scripts/make-sounds.sh`: synthesises the UI sounds with ffmpeg.
- `app/design/icon/`: the icon sources (SVG plus the generator).

## Guidelines
- Run the tests before opening a PR.
- Keep personal data out of commits: local build settings go in `app/.env.local` (gitignored); never commit API keys, chats or anything from your data folder.
- Only add assets you made or that come with a compatible licence, and list third-party ones in `THIRD_PARTY_NOTICES.md`.
- Describe user-visible changes in `CHANGELOG.md` under *Unreleased*.
- UI changes: include a screenshot or short clip in the PR.

## Releasing (maintainers)
1. Bump the version in `app/src-tauri/tauri.conf.json`, the single source of truth. `app/scripts/check-version.sh` checks that `app/package.json` and `app/src-tauri/Cargo.toml` match. Move the *Unreleased* notes in `CHANGELOG.md`.
2. `git tag vX.Y.Z && git push origin vX.Y.Z`. The release workflow builds `Iris-X.Y.Z.zip` and attaches it with `SHA256SUMS.txt`.
3. Update `version` and `sha256` in the Homebrew cask (`packaging/homebrew/iris-assistant.rb` → `henriqueprodr/homebrew-tap`).
