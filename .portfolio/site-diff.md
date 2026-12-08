# Corrections for ~/projects/open_source/src/data/apps.ts (entry `openclicky`, line ~130)

Replace the whole entry with `.portfolio/app.json`. Factual changes:

| Field | Site says | Real |
|---|---|---|
| slug / name / monogram | openclicky / OpenClicky / Oc | iris-assistant / Iris / Ir (OpenClicky is another project's name) |
| repo | Henriqueprodr/OpenClicky | Henriqueprodr/iris-assistant |
| homebrew | henriqueprodr/tap/openclicky | henriqueprodr/tap/iris-assistant |
| minMacOS | macOS 14.2+ | macOS 13+ (newest speech engine on macOS 26, with a fallback) |
| Capture | ScreenCaptureKit SCScreenshotManager | `screencapture` CLI; the file is read and deleted at once |
| Hotkey | "a global hotkey through an event tap" | modifier-state polling (no keys intercepted) plus Tauri global shortcuts (⌘↩, ⌘\) |
| "Nothing runs until you press the hotkey; looks at one frame" | | Also typed chat, background jobs, scheduled jobs; sends all displays' screenshots plus full window text |
| "Tasks you can follow … a plan you can pause before anything gets clicked" | | No up-front plan: actions are captioned as they happen, approvals per risky action (or every action), Esc stops |
| Model backends | "swappable" | Claude Code CLI (subscription), custom Claude endpoint, Anthropic key, OpenAI key |
| Missing | | voice replies, dictation, jobs, projects/skills/memory, invisibility to screen share |
| Stack | (implied native Swift) | Tauri 2 (Rust + React) with Swift helpers |
