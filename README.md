<p align="center">
  <img src="docs/media/icon.png" width="96" height="96" alt="Iris icon">
</p>

<h1 align="center">Iris</h1>
<p align="center">A screen-aware voice companion for your Mac. Ask about anything on screen, out loud or typed.</p>
<p align="center">
  <a href="https://github.com/Henriqueprodr/iris-assistant/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Henriqueprodr/iris-assistant"></a>
  <img alt="macOS" src="https://img.shields.io/badge/macOS-13%2B-black">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-blue">
</p>

<p align="center"><img src="docs/media/demo.gif" alt="Iris demo" width="800"></p>

Iris sits in a slim bar at the top of your screen and in the menu bar. Hold a key and talk, or type: it looks at what's on your screen, answers out loud, flies a little cursor to the thing it's talking about and draws circles, boxes and arrows over it. It can also do the clicking for you, run longer research as background jobs, and remember what matters to you. It thinks through your **Claude subscription** (via Claude Code), so no API key is needed. Your own Anthropic or OpenAI key works too.

> **Unofficial rebuild.** Iris is an independent, open-source app inspired by [HeyClicky](https://heyclicky.com) and the always-on-screen panel of [Cluely](https://cluely.com). It is not affiliated with or endorsed by either and contains none of their code, sounds or artwork. See [DISCLAIMER.md](DISCLAIMER.md).

## Features
- **Talk about your screen.** Hold ⌃ Control + ⌥ Option, speak and let go. Iris sees the screen and the full text of the windows on it (through Accessibility), including what's scrolled out of view.
- **Points and draws.** A companion cursor flies to what it means and marks it with circles, boxes, arrows and highlights.
- **Type instead.** Double-tap ⌃ Control, or press ⌘↩ from any app to ask about the screen.
- **Dictate anywhere.** Hold ⇧ Shift + ⌃ Control and speak; the text goes into the app you're in.
- **Uses your Mac when you let it.** In *Full Access* chats it clicks, types, presses shortcuts, switches apps and windows, runs AppleScript or terminal commands and reads/writes files. Each ability has its own switch, plus when it asks first (never, risky actions only, or every step). Esc stops it.
- **Background jobs.** Bigger asks ("research…", "every Monday…") become jobs that write you a note, once or on a schedule.
- **Projects, skills and memory.** Group chats by project, with instructions, notes and HTTP APIs it may call. Skills are Markdown instructions that can improve themselves. Memory is global and per project, and you can edit it.
- **Invisible to screen sharing** (on by default). Its windows stay out of screenshots, recordings and shares.
- **On-device voice.** Apple Speech for hearing and the Mac's voices for speaking. An OpenAI key switches both to OpenAI.

## Install
```sh
brew trust henriqueprodr/tap        # Homebrew asks you to trust third-party taps once
brew install --cask henriqueprodr/tap/iris-assistant
```
The cask clears the quarantine flag for you, so the first-launch step below only applies to the zip.
Or download the latest `Iris-<version>.zip` from [Releases](https://github.com/Henriqueprodr/iris-assistant/releases/latest) and drag **Iris.app** to Applications. Release builds are for Apple silicon; on an Intel Mac, build from source.

**First launch:** builds are ad-hoc signed, not notarized. macOS will say it "can't verify the developer". Right-click the app → **Open** → **Open**, or run:
```sh
xattr -dr com.apple.quarantine /Applications/Iris.app
```
On first run Iris opens **Settings → Permissions**, with a button for each pane below.

## Shortcuts
| Do | Keys |
|---|---|
| Talk about your screen | hold ⌃ + ⌥, speak, let go |
| Type instead | double-tap ⌃ |
| Dictate into any app | hold ⇧ + ⌃, speak, let go |
| Ask about your screen | ⌘↩ |
| Show / hide | ⌘\ |
| Move the bar or chat (while focused) | ⌘ + arrows |
| Stop talking, drawing or acting | esc |

The talk and dictation keys can be changed in Settings → Shortcuts.

## Permissions
| Permission | Why | Without it |
|---|---|---|
| Microphone | Hears you while you hold the talk keys | Voice and dictation don't work; typing still does |
| Speech Recognition | Turns speech into text on this Mac | Voice needs an OpenAI key instead |
| Screen Recording | Sees your screen when you ask | It can't see or point at anything |
| Accessibility | Reads whole windows, scrolls for a closer look, pastes dictation, clicks and types for you | Screenshot only; dictation is copied to the clipboard; no computer control |
| Automation | Scripts other apps and switches their windows when you ask it to do things | App-specific actions fail |

## Brains
- **Claude subscription (recommended).** Install [Claude Code](https://claude.com/claude-code) and sign in (`claude auth login`, or the button in Settings → Brain). Iris runs `claude -p` and uses your plan's limits. It never sees your login.
- **A custom Claude endpoint.** If `ANTHROPIC_BASE_URL` (and a token) are set in Iris's environment, Iris sends questions there directly. To use the endpoint configured in Claude Code's `~/.claude/settings.json`, turn on *Use Claude Code's custom endpoint* in Settings → Brain. Iris only reads that file when this is on.
- **Anthropic or OpenAI API key.** Paste it in Settings → Brain, or set `ANTHROPIC_API_KEY` / `OPENAI_API_KEY`.

## Privacy
- Everything is stored on your Mac in `~/Library/Application Support/Iris/`: settings, chats, memory, projects, skills and a timing log (`turns.log`). Job notes go to `~/Documents/Iris Jobs/`.
- A screenshot and the text of the windows on screen go to the brain you chose **only when you ask something**. Web search runs only when *Search the web* is on.
- **My Device** (a built-in project) describes your Mac's setup for better answers: apps, default browser, folders and developer tools. Your most-visited sites from browser history (domains and visit counts only) are included only if you turn that on in Settings → General.
- Iris has no analytics, accounts or servers of its own.

## Build from source
Requirements: macOS 13+, Xcode Command Line Tools (`swiftc`), Rust stable, Node.js 20+.
```sh
git clone https://github.com/Henriqueprodr/iris-assistant.git
cd iris-assistant/app
sh bundle.sh                    # output: app/build/Iris.app (ad-hoc signed)
sh bundle.sh --install          # also installs to /Applications and starts it
cargo test --manifest-path src-tauri/Cargo.toml
```
Ad-hoc builds change signature every time, so macOS may ask for permissions again after each rebuild. Sign with your own identity to avoid that: copy `app/.env.example` to `app/.env.local` and set `CODESIGN_IDENTITY`. For UI work, `npm run dev` serves the windows at http://localhost:1420. Add `?preview` to render them with sample data.

## Contributing
See [CONTRIBUTING.md](CONTRIBUTING.md). Bugs and ideas → [Issues](https://github.com/Henriqueprodr/iris-assistant/issues).

## Credits
Built with [Tauri](https://tauri.app), [React](https://react.dev), [Tailwind CSS](https://tailwindcss.com) and [Lucide](https://lucide.dev). The shimmer effect is adapted from tw-shimmer (MIT). Full list: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License
MIT © 2026 Henrique Rodrigues
