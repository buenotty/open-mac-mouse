<div align="center">

<img src="docs/icon.png" width="128" alt="Open Mac Mouse icon">

# Open Mac Mouse

**Smooth scrolling and useful side buttons for any mouse on macOS.**
Free, open source, written in Rust and SwiftUI.

[![CI](https://github.com/buenotty/open-mac-mouse/actions/workflows/ci.yml/badge.svg)](https://github.com/buenotty/open-mac-mouse/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/buenotty/open-mac-mouse)](https://github.com/buenotty/open-mac-mouse/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-35d0a5)](LICENSE)
![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon-1b2535)

[Download](https://github.com/buenotty/open-mac-mouse/releases/latest) · [Português](README.pt-BR.md)

<img src="docs/wheel.jpg" width="49%" alt="Wheel page"> <img src="docs/gestures.jpg" width="49%" alt="Gestures page">

</div>

## Why

On macOS a normal mouse wheel jumps line by line and the side buttons mostly do nothing. Open Mac Mouse fixes both, then stays out of your way in the menu bar.

## Features

- **Fluid wheel** with 0–100 sliders for Glide and Reach, optionally delivered as a trackpad swipe
- **Flip wheel direction** for the mouse only; your trackpad is left alone
- **Button gestures**: tap, double tap, long press, press + move and press + wheel
- **Actions**: Back, Forward, Mission Control, desktops, App Launcher, Magnify and more
- **Key + wheel** for Sideways, Turbo, Fine steps and Magnify
- **Custom cursor speed** and raw movement without acceleration
- **Per App** rules, for games and other apps that want raw input
- **Runs in the background** and starts with the Mac
- **English and Portuguese**

<div align="center">
<img src="docs/cursor.jpg" width="49%" alt="Cursor page">
</div>

## Install

1. Download the `.dmg` from the [latest release](https://github.com/buenotty/open-mac-mouse/releases/latest) and drag the app to **Applications**.
2. The app is not notarized by Apple, so the first launch is blocked. Go to **System Settings > Privacy & Security** and click **Open Anyway**.
3. Allow it under **Privacy & Security > Accessibility**. Without this permission macOS does not let an app change mouse input.

After installing an update you may need to remove the app from the Accessibility list and add it again.

To uninstall: turn off **Start with the Mac**, quit from the menu bar, and delete the app and `~/.config/open-mac-mouse`.

## Build from source

Needs macOS 14 or newer, [Rust](https://rustup.rs) 1.89 or newer and the Xcode command line tools.

```bash
git clone https://github.com/buenotty/open-mac-mouse.git
cd open-mac-mouse
cargo test
sh build-dmg.sh   # dist/OpenMacMouse-<version>-<arch>.dmg
```

## How it works

Two small programs. The background agent owns a Core Graphics event tap and the menu bar icon. The settings window only edits `~/.config/open-mac-mouse/config.json`, which the agent picks up within half a second.

| File | Role |
|---|---|
| `src/engine.rs` | Event tap and smooth-scroll animation |
| `src/buttons.rs` | Click, hold, drag and scroll gestures |
| `src/system.rs` | macOS calls: synthetic events, keyboard layout, pointer |
| `src/agent.rs` | Background process, menu bar, login item |
| `settings/Settings.swift` | Settings window (SwiftUI) |

## Privacy and security

No telemetry, no analytics, no account. The only network request is the optional update check against the GitHub API. Input events are processed in memory and never stored. See [SECURITY.md](SECURITY.md).

## Status

Young project, developed on recent macOS on Apple Silicon; there is no Intel build yet. Back and Forward are sent as ⌘[ and ⌘], and moving between Spaces uses the default ⌃← and ⌃→ shortcuts. Bug reports with your mouse model and macOS version are very welcome.

## License

[MIT](LICENSE)
