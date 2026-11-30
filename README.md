<div align="center">
  <img src="https://raw.githubusercontent.com/onursercanyilmaz/memo/main/assets/memo.png" alt="Memo Logo" width="120" height="120" />
  <h1>Memo</h1>
  <p><strong>Ultra-lightweight, blazing-fast native clipboard manager for Windows, macOS &amp; Linux — built with pure Rust.</strong></p>

  <p>
    <a href="https://onursercanyilmaz.github.io/memo/"><img src="https://img.shields.io/badge/Website-GitHub%20Pages-4F8CFF?style=flat-square" alt="Website" /></a>
    <a href="https://github.com/onursercanyilmaz/memo/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/onursercanyilmaz/memo/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
    <a href="https://github.com/onursercanyilmaz/memo/releases"><img src="https://img.shields.io/github/v/release/onursercanyilmaz/memo?style=flat-square&color=blue&label=Release" alt="Release" /></a>
    <a href="https://www.npmjs.com/package/memo-clipboard"><img src="https://img.shields.io/badge/npm-memo--clipboard-CB3837?style=flat-square&logo=npm" alt="npm" /></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-1.80%2B-orange?style=flat-square&logo=rust" alt="Rust" /></a>
    <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20macOS%20%7C%20Linux-0078D4?style=flat-square" alt="Platforms" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-lightgrey?style=flat-square" alt="License" /></a>
  </p>

  <p>
    <a href="#highlights">Highlights</a> •
    <a href="#installation">Installation</a> •
    <a href="#comparison">Comparison</a> •
    <a href="#keyboard-shortcuts">Shortcuts</a> •
    <a href="#privacy--security">Security</a> •
    <a href="#building-from-source">Build</a>
  </p>
</div>

---

**Memo** is a modern, privacy-first, open-source clipboard manager written in **pure Rust** — designed with zero Electron/WebView bloat and instant keyboard-driven workflows across **Windows, macOS, and Linux**:

- **Windows:** Native **Win32 API + Direct2D / DirectWrite** (`~1.5 MB` single `.exe`, `~2.4 MB` idle RAM, `0%` idle CPU via `WM_CLIPBOARDUPDATE`).
- **macOS & Linux:** Native GPU-accelerated **egui (`eframe`)** + dedicated background worker (`0%` idle CPU via `NSPasteboard.changeCount()` on macOS, menu bar / system tray integration, and global hotkeys).
- **Shared Core:** Embedded **SQLite (WAL mode) + FTS5** full-text index with automatic substring fallback, deduplication, and retention protection.

```text
+-------------------------------------------------------------------------+
|  Search clipboard history...                        [⏸] [EN/TR] [☀] [⚙] |
|  [All] [📌 Pinned] [Text] [Image] [Link] [Files] [📁 Work ×] [+ Folder] |
+-------------------------------------+-----------------------------------+
|  [CODE] fn main() { println!... [1] |  fn main() {                      |
|         Code · now                  |      println!("Hello Memo!");     |
|  ---------------------------------- |  }                                |
|  [TXT]  ■ #4F8CFF               [2] |                                   |
|         Figma · 2m                  |  -------------------------------- |
|  ---------------------------------- |  Type: CODE · HTML | 38 chars     |
|  [IMG]  Image (1920×1080)       [3] |  [Paste] [Plain] [Copy] [Edit]    |
|         Screenshot · 12m            |  [Pin] [📁 Folder ▾] [Delete]     |
+-------------------------------------+-----------------------------------+
```

---

## Highlights

- **Zero-Stutter Background Architecture:**
  - **Windows:** Event-driven `AddClipboardFormatListener` (`WM_CLIPBOARDUPDATE`) — zero polling.
  - **macOS:** Dedicated background worker checking `NSPasteboard.changeCount()` in $O(1)$ time with off-thread PNG encoding and zero idle UI repaints.
- **Multi-Format Capture & Restore:**
  - Plain text, source code, URLs, rich text (`HTML` & `RTF`), images (`PNG` stored on disk outside SQLite with bounded GPU texture caching), and file copies (`CF_HDROP` on Windows, `NSFilenamesPboardType` in macOS Finder).
- **Instant Auto-Paste:**
  - Remembers your previously active application, hides on selection, restores focus, and pastes automatically (`SendInput` on Windows, `CGEvent` `Cmd+V` on macOS, `xdotool` / `wtype` on Linux) — or strips formatting on the fly with `Shift + Enter`.
- **Live Shortcut Recorder:**
  - Built-in **Shortcut Recorder** in Settings (`⚙`) lets you record any global toggle shortcut (`Ctrl` / `Shift` / `Alt·Option` / `Win·Cmd` + Key or `F1–F12`) or choose from presets.
- **Folders & Never-Delete Protection:**
  - Organize clips into custom folders or pin (`📌`) important snippets. Pinned and folder-assigned clips are **never** removed by automatic retention limits or *Clear Unpinned History*.
- **Multi-Select Merge Paste & Inline Editor:**
  - Select multiple clips with `Ctrl/Cmd + Click` or `Shift + Click` to merge-paste them in one shot, or press `Ctrl/Cmd + E` to edit any text/code clip inline (`Ctrl/Cmd + S` to save).
- **Smart Previews:**
  - **Hex Colors (`#4F8CFF` / `#f0a`):** Live color swatches in both the clip list and preview pane with RGB values.
  - **JSON:** Automatic pretty-printed formatting.
  - **Images:** Scaled high-DPI preview with dimensions and usage stats.
  - **Links:** One-click `🌐 Open` button to open URLs in your default browser.
- **Bilingual UI & Themes:**
  - Instant **Dark / Light** theme switch (`☀` / `🌙`) and built-in **English / Turkish (`EN` / `TR`)** interface toggle.

---

## Comparison

| Capability | Memo (`v0.2.2`) | Ditto | Electron Clipboard Apps |
| :--- | :---: | :---: | :---: |
| **Platforms** | **Windows, macOS, Linux** | Windows only | Cross-platform |
| **Binary Size** | `~1.5 MB` (Win) / `~4.6 MB` (macOS) | `~14 MB` | `150–300+ MB` |
| **Idle CPU Usage** | **`0%`** (event / `changeCount` driven) | `0%` | `1–5%` |
| **UI Stack** | Native Direct2D (Win) / `egui` (Unix) | Win32 MFC | Chromium / WebView |
| **Rich Text (`HTML` / `RTF`) & Plain Paste** | ✅ | ✅ | Partial |
| **Custom Global Shortcut Recorder** | ✅ | ✅ | ✅ |
| **Folders & Retention Protection** | ✅ | ✅ | Varies |
| **Multi-Select Merge Paste & Inline Edit** | ✅ | ✅ | Partial |
| **Smart Hex Color, JSON & Image Previews** | ✅ | Image only | Partial |
| **OS Concealed Password & App Blacklist** | ✅ | Partial | Partial |
| **Memory-Safe Core** | ✅ Pure Rust | C++ | JS / C++ |

---

## Installation

### Quick Install via npm / npx (Windows, macOS & Linux)

Requires [Node.js 18+](https://nodejs.org/). Automatically detects your OS and CPU architecture (`win32-x64`, `macos-arm64`, `macos-x64`, `linux-x64`) and downloads the matching native binary from GitHub Releases:

```bash
npm install -g memo-clipboard
memo
```

Or launch directly without global installation:

```bash
npx memo-clipboard
```

The npm package ships **prebuilt native binaries** for `macos-arm64`, `macos-x64`, `linux-x64` and `windows-x64`, so it starts right away with no Rust toolchain and no extra download.

| Command | Description |
| :--- | :--- |
| `memo` | Start Memo in the background (it won't start a second copy if one is already running) |
| `memo --status` | Show process status, binary source and database path |
| `memo --doctor` | Check platform, binary, database and auto-paste support |
| `memo --restart` / `memo --stop` | Restart or stop the background instance |
| `memo --foreground` | Run attached to the terminal and show live logs |
| `memo --version` / `memo --help` | Show version / help |

---

### Windows

1. **Installer (Recommended):** Download **`Memo-Setup-<version>.exe`** from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases).
   - Installs per-user to `%LOCALAPPDATA%\Memo` (no administrator rights required).
   - Creates Desktop & Start Menu shortcuts, optional *Start with Windows* entry, and clean uninstaller.
2. **Portable:** Download **`memo-windows-x64.exe`** (or **`Memo-Portable-<version>.exe`**) and run directly.
3. **PowerShell (from source):**
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts/install.ps1
   ```

---

### macOS (Apple Silicon & Intel)

1. Download **`Memo-<version>-arm64.dmg`** (Apple Silicon) or **`Memo-<version>-x64.dmg`** (Intel) from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases) and drag **Memo.app** to `/Applications`.
2. **Unsigned Open-Source App Note:** If macOS Gatekeeper displays an unverified developer prompt on first launch, clear the quarantine attribute once:
   ```bash
   xattr -cr /Applications/Memo.app
   ```
3. **Auto-Paste Permission (Optional):** Memo runs as a clean menu bar app (`LSUIElement`). To enable automatic `Cmd + V` pasting into the previous window on `Enter`, grant permission under **System Settings → Privacy & Security → Accessibility** (a direct shortcut button is available inside Memo `⚙ Settings`).

---

### Linux (Debian / Ubuntu & AppImage)

- **Debian / Ubuntu (`.deb`):**
  ```bash
  sudo dpkg -i memo_<version>_amd64.deb
  ```
- **Universal `.AppImage`:**
  ```bash
  chmod +x memo_<version>_x86_64.AppImage
  ./memo_<version>_x86_64.AppImage
  ```
- *Optional for Linux Auto-Paste:* Install `xdotool` (X11) or `wtype` (Wayland) so Memo can automatically send `Ctrl + V` to the target window.

---

## Keyboard Shortcuts

| Shortcut (Windows / Linux) | Shortcut (macOS) | Action |
| :--- | :--- | :--- |
| `Ctrl + Shift + V` | `Ctrl + Shift + V` *(customizable)* | Toggle Memo window from anywhere |
| `Up` / `Down` | `Up` / `Down` | Navigate clipboard history |
| `Enter` | `Enter` | Paste selected item (or merge-paste multi-selection) |
| `Shift + Enter` | `Shift + Enter` | Paste as **plain text** (strips HTML/RTF or pastes file paths) |
| `Ctrl + C` | `Cmd + C` | Copy selected item without hiding |
| `Ctrl + E` | `Cmd + E` | Edit selected text/code clip inline |
| `Ctrl + S` | `Cmd + S` | Save inline edit |
| `Ctrl + P` | `Cmd + P` | Pin / Unpin selected clip |
| `Alt + 1..9` | `Option + 1..9` | Quick-paste top 9 clips |
| `Ctrl + Click` / `Shift + Click` | `Cmd + Click` / `Shift + Click` | Multi-select clips for merge paste |
| `Delete` | `Delete` / `Cmd + Backspace` | Delete selected clip |
| `Esc` | `Esc` | Cancel edit → clear search → hide window |

---

## Privacy & Security

- **100% Local & Offline:** Memo makes **zero** network requests and collects **zero** telemetry. History is stored exclusively on your device:
  - **Windows:** `%APPDATA%\memo\memo.db` & `%APPDATA%\memo\images\`
  - **macOS:** `~/Library/Application Support/memo/memo.db` & `images/`
  - **Linux:** `${XDG_DATA_HOME:-~/.local/share}/memo/memo.db` & `images/`
- **OS Concealed Clipboard Compliance:**
  - **Windows:** Ignores `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, and `CanIncludeInClipboardHistory = 0`.
  - **macOS:** Ignores `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, `org.nspasteboard.AutoGeneratedType`, and `com.agilebits.onepassword`.
- **Password Manager Blacklist:** Automatically skips captures from `1Password`, `Bitwarden`, `KeePass`, `KeePassXC`, Apple `Passwords`, and `Keychain Access` (fully customizable in `⚙ Settings` or `settings.json`).
- **Policies:** [Privacy Policy](https://onursercanyilmaz.github.io/memo/privacy.html) · [Terms of Use & Disclaimer](https://onursercanyilmaz.github.io/memo/terms.html)

---

## Building from Source

### Prerequisites

- **Rust 1.80+** (`rustup`)
- **Linux (Ubuntu/Debian) system headers:**
  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev
  ```

### Test, Lint & Build

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

The optimized binary is written to `target/release/memo` (`target\release\memo.exe` on Windows).

---

## Project Structure

```text
memo/
├── src/
│   ├── main.rs            # Entry point & Win32 message loop routing
│   ├── db.rs              # SQLite (WAL) + FTS5/LIKE hybrid search, folders & retention
│   ├── config.rs          # Settings, keybindings & cross-platform autostart (Registry / LaunchAgents / XDG)
│   ├── ui.rs              # Windows native Direct2D + DirectWrite two-pane UI
│   ├── clipboard.rs       # Windows clipboard listener, DIB/HTML/RTF/HDROP & privacy filters
│   ├── paste.rs           # Windows RegisterHotKey, focus restore & SendInput Ctrl+V
│   ├── tray.rs            # Windows system tray icon & context menu
│   ├── unix_app.rs        # macOS & Linux egui UI, shortcut recorder, bilingual EN/TR & caching
│   ├── unix_clipboard.rs  # Off-thread clipboard worker, PNG encoder & IgnoreHash loop guard
│   └── unix_platform.rs   # macOS NSPasteboard/NSWorkspace/CGEvent FFI & Linux xdotool/wtype integration
├── assets/                # Application icons (memo.png & memo.ico)
├── bin/memo.js            # Zero-dependency Node.js cross-platform binary launcher
├── docs/                  # GitHub Pages website, privacy policy & terms
├── installer/memo.iss     # Inno Setup per-user Windows installer script
├── scripts/install.ps1    # Local PowerShell build & shortcut installer
├── build.rs               # Windows executable icon resource compiler
└── .github/workflows/     # Multi-OS CI, GitHub Releases (.exe/.dmg/.deb/.AppImage + npm) & Pages
```

---

## Code Signing

> Windows code signing policy is prepared for **[SignPath.io](https://signpath.io/)** (certificate by **[SignPath Foundation](https://signpath.org/)**). Until organization signing credentials are active on a release tag, Windows SmartScreen or macOS Gatekeeper may show a standard prompt for unsigned open-source binaries.

---

## License

Released under the [MIT License](LICENSE).
