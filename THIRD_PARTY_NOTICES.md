# Third-party notices

Iris is MIT-licensed (see [LICENSE](LICENSE)). It builds on the components below; each keeps its own licence.

## Bundled or adapted code

| Component | Source | Licence | Where |
|---|---|---|---|
| tw-shimmer (shimmer text effect, adapted) | [assistant-ui/assistant-ui](https://github.com/assistant-ui/assistant-ui) | MIT | `app/ui/styles.css` (`.shimmer`) |

### tw-shimmer — MIT License

```
MIT License

Copyright (c) 2026 AgentbaseAI Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Libraries (dependencies, not vendored)

| Component | Licence |
|---|---|
| [Tauri](https://tauri.app) 2 and its plugins (autostart, global-shortcut) | MIT or Apache-2.0 |
| [React](https://react.dev) 19 | MIT |
| [Lucide](https://lucide.dev) icons (`lucide-react`) | ISC |
| [Tailwind CSS](https://tailwindcss.com) 4, [Vite](https://vite.dev) | MIT |
| Rust crates: serde, serde_json, ureq, base64, image, cpal, arboard, chrono, dirs, rand, flate2, core-graphics, objc2 and their dependencies | MIT and/or Apache-2.0 (see `app/src-tauri/Cargo.lock`) |

The full dependency trees are pinned in `app/package-lock.json` and `app/src-tauri/Cargo.lock`.

## Assets

| Asset | Origin |
|---|---|
| App icons (`app/src-tauri/icons/`, `app/ui/assets/`) | Original, drawn from code in `app/design/icon/` |
| UI sounds (`app/src-tauri/resources/sounds/`) | Original, synthesised by `app/scripts/make-sounds.sh` |
| Fonts | None bundled; the system font stack is used |
