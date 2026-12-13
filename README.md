# Glint

> A native Rust + Win32 / Direct3D 11 / Direct2D / DirectComposition **Liquid Glass Dynamic Island** for Windows — combining real-time optical refraction, system controls, hardware telemetry, clipboard & LocalSend transfer, AI agent status orbs, AI quota tracking, synced music lyrics, and built-in Everything-style instant full-disk search.

![Glint Overview](docs/screenshots/overview.png)

---

## ✨ Core Features

### 🫧 Liquid Glass Optical Engine (`shaders/liquid_glass.hlsl`)
- **True 3D Snell Refraction & RGB Dispersion**: Zero-CPU-copy GPU-to-GPU DXGI Desktop Duplication (`WDA_EXCLUDEFROMCAPTURE` enforced so the island never refracts itself) with quarter-circle bevel refraction, chromatic dispersion, 5-tap micro-frost, and arched obsidian-to-crystal feathering.
- **Flexible Dock Shapes**: Notch, floating Capsule, or slim Indicator Line; dockable to Top / Bottom / Left / Right edges with multi-monitor profiles, fullscreen avoidance, and smooth `Soft.Drawer` resize transitions.

### 🔍 Built-in Instant Full-Disk Search (`Alt + Space`)
- **Zero External Dependencies**: No need to install Everything — Glint maintains a lightweight background filename index cached in `%LOCALAPPDATA%\Glint\quick_search_index.bin` plus **real-time `ReadDirectoryChangesW` watchers** per drive so newly created/downloaded files appear immediately.
- **Spotlight Floating Window**: Centered in the upper-middle of the active monitor with Windows 11 Acrylic backdrop, native Chinese IME input, real Windows Shell file/app icons, Start Menu app search, and an instant math calculator (`(128+32)*1.5`, `2^10`).
- **Power Syntax & Keys**: Multi-token AND search, wildcards (`*.pdf`, `report?.*`), extension filters (`ext:pdf,docx`), `Enter` to open / copy calc result, `Ctrl + Enter` (or right-click) to reveal in Explorer, `Esc` to close.

### 🎛️ Control Center
- Real-time volume & per-app audio mixer, multi-monitor brightness (DDC/CI & WMI), Wi-Fi, Bluetooth, Power Plan switcher, Keep-Awake timer, Bluetooth/HID device battery dials, and embedded music card (click card body to wake/focus the active music player, even from the system tray).

### 📊 Hardware Monitor
- Live CPU, GPU, Memory, Disk, and Network sparklines with hover crosshairs, process sorting (CPU / Memory), and customizable compact telemetry pills.

### 📂 Hub: Clipboard History & LocalSend v2.1
- Persistent clipboard history with categories, drag-and-drop file staging tray, and native **LocalSend v2.1** LAN discovery & HTTPS/HTTP file/text transfer.
- **GPU Liquid Conduit Animation**: Physical bottom-edge SDF surge bulge + 4-layer additive cyan/mint liquid wave and emerald completion sheen rendered directly inside `liquid_glass.hlsl`.

### 🤖 AI Agent Orbs & AI Usage Dashboard
- **8-State Organic Fluid Orbs**: Live floating 3D glass droplets beside the island reflecting AI coding agent states (`Thinking`, `Tool`, `Replying`, `Approval`, `Done`, `Failed`, `Interrupted`, `WaitingInput`), with a live animation preview in **Settings › Agent**.
- **AI Quota & Balance Tracking**: Unified tracking for Claude, Codex, Antigravity, Cursor, DeepSeek, OpenRouter, Kimi, GLM, New API, and more.

### 🎵 Music & Synced Lyrics
- Supports Windows SMTC, native **QQ Music** named pipe, and **NetEase Cloud Music** CDP full-control bridge (`127.0.0.1:19222`, no DLL patching required) for real-time position, playback speed tracking, seeking, and play mode control.
- Automatic synced lyrics (local `.lrc` / NetEase / LRCLIB) on both expanded Music page and collapsed bar with smooth width-following animation.

### 🧭 Assistant (WIP)
- Reserved page & shortcut slot (`Alt + A`) for upcoming AI quick-assistant workflow.

---

## ⌨️ Default Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt + Space` | Toggle built-in Full-Disk Quick Search (customizable in **Settings › Hotkeys**) |
| `Mouse Wheel` (over expanded island) | Switch pages (clamps cleanly at leftmost / rightmost tab) |
| `Enter` / `Ctrl + Enter` (in Quick Search) | Open item (or copy calc result) / Reveal in File Explorer |
| `Esc` | Dismiss Quick Search / popups / collapse island |

> All global hotkeys can be customized or cleared in **Settings › 快捷键**.

---

## 🏗️ Architecture

```text
Glint/
├── shaders/
│   └── liquid_glass.hlsl      # D3D11 SM 5.0 liquid glass, refraction, orbs & LocalSend conduit
├── crates/
│   ├── glint-core/            # Config, physics/easing curves, themes, music/LRC, agent/usage models
│   ├── glint-platform/        # Win32 host, DXGI capture, WASAPI/SMTC/NetEase/QQ, LocalSend, Quick Search
│   ├── glint-render/          # Direct3D 11 + Direct2D + DirectWrite + DirectComposition renderer
│   ├── glint-ui/              # Island shell, compact bar, Controls, Monitor, Hub, Usage, Agents, Music
│   └── glint-app/             # Binary entry point & multi-monitor event loop
└── docs/                      # Design references & screenshots
```

---

## 🛠️ Build from Source

**Requirements**: Windows 10 / 11 (x64), Rust toolchain (Edition 2024), Windows SDK (for `fxc` HLSL shader compilation).

```powershell
# Run unit tests
cargo test -p glint-core -p glint-render -p glint-ui --lib

# Build optimized release binary
cargo build --release -p glint-app

# Launch
.\target\release\glint.exe
```

---

## 📄 Notices & Credits

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [`LICENSES/`](LICENSES/) for third-party license attributions.
