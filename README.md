<div align="center">
  <img src="assets/memo.png" alt="Memo Logo" width="128" height="128" />
  <h1>Memo</h1>
  <p><strong>Ultra-lightweight, blazing-fast open-source clipboard manager for Windows, macOS &amp; Linux — built with pure Rust.</strong></p>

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
    <a href="#installation">Installation</a> •
    <a href="#features">Features</a> •
    <a href="#memo-vs-ditto">Memo vs Ditto</a> •
    <a href="#keyboard-shortcuts">Shortcuts</a> •
    <a href="#privacy--security">Security</a> •
    <a href="#code-signing">Code Signing</a>
  </p>
</div>

---

**Memo** is a modern, open-source alternative to **Ditto** for **Windows, macOS, and Linux**, written in **pure Rust**. On Windows it uses native **Win32 API + Direct2D/DirectWrite** (~1.5 MB single `.exe`, ~2.4 MB idle RAM, 0% idle CPU); on macOS and Linux it runs natively via **egui (`eframe`) + `arboard`**, sharing the same fast **SQLite + FTS5** core.

```text
+-----------------------------------------------------------------------+
|  Search... (Ctrl+V paste, Ctrl+A select, Up/Down)        [*] [Gear]   |
|  [All] [Pinned] [Text] [Image] [Link] [Files] [Work] [+ Folder]       |
+------------------------------------+----------------------------------+
|  [KOD] fn main() { println!... [1] |  Preview                         |
|        * Code.exe - 2m             |  ------------------------------- |
|  --------------------------------- |  fn main() {                     |
|  [CLR] #4F8CFF                 [2] |      println!("Hello Memo!");    |
|        Figma.exe - 5m              |  }                               |
|  --------------------------------- |                                  |
|  [IMG] Image (1920x1080)       [3] |  ------------------------------- |
|        SnippingTool - 12m          |  Type: KOD | 38 chars | Code.exe |
|                                    |  [Paste] [Plain] [Edit] [Pin]    |
+------------------------------------+----------------------------------+
```

---

## Features

- **Zero-Polling Native Listener:** Uses Win32 `AddClipboardFormatListener` (`WM_CLIPBOARDUPDATE`) — **0% CPU** when idle.
- **Multi-Format Capture:** Plain text, code snippets, URLs, rich text (`HTML` / `RTF`), images (`PNG` stored on disk outside the DB), and file lists (`CF_HDROP`).
- **Instant Auto-Paste:** Remembers your previous active window (`HWND`), hides on selection, restores focus, and simulates `Ctrl + V` via `SendInput`.
- **Customizable Keybindings:** Built-in **Shortcut Recorder** in Settings (`⚙`) lets you assign any global hotkey (`Ctrl/Shift/Alt/Win + Key` or `F1–F12`) and customize every in-window shortcut.
- **Folders & Pinning Protection:** Organize clips into custom folders or pin (`📌`) important snippets — pinned and folder-assigned items are **never deleted** by automatic retention cleanup.
- **Multi-Select Merge Paste:** Hold `Ctrl + Click` or `Shift + Click` to select multiple items and paste them merged together in one shot.
- **Inline Editing & Context Menu:** Press `Ctrl + E` (or right-click any card) to edit text clips in place (`Ctrl + S` to save), move to folders, pin, or paste as plain text.
- **Smart Previews:**
  - **Hex Colors (`#4F8CFF` / `#f0a`):** Live color swatches in both the list and preview pane.
  - **JSON:** Automatic pretty-printed preview.
  - **Links:** One-click `🌐 Open` button to launch URLs in your default browser.
- **Dark & Light Themes:** Instant toggle, frameless rounded window (`DwmSetWindowAttribute`), draggable top bar, and system tray integration.

---

## Memo vs Ditto

| Capability | Memo (v0.2.0) | Ditto |
| :--- | :---: | :---: |
| **Executable Size** | `~1.5 MB` (single `.exe`) | `~14 MB` installed |
| **Idle Private RAM** | `~2.4 MB` | `~5–8 MB` |
| **UI Engine** | Modern Two-Pane Direct2D + DirectWrite | Classic Win32 MFC List |
| **Custom Global & In-App Key Recorder** | ✅ Built-in | ✅ |
| **Folders & Never-Delete Protection** | ✅ | ✅ |
| **Multi-Select Merge Paste** | ✅ | ✅ |
| **Inline Clip Editing (`Ctrl+E`)** | ✅ | ✅ |
| **Smart Hex Color & JSON Previews** | ✅ | ❌ |
| **Password Manager Blacklist & Privacy Flags** | ✅ | Partial |
| **Memory-Safe Core** | ✅ Pure Rust | C++ |

---

## Installation

### Option 1: Windows Installer (Recommended)
Download **`Memo-Setup-vX.Y.Z.exe`** from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases):
- Installs to `%LOCALAPPDATA%\Memo` (no admin rights required)
- Creates a **Desktop shortcut** and Start Menu entry
- Optional **Start with Windows** integration and clean uninstaller

### Option 2: Portable Executable
Download **`memo-windows-x64.exe`** from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases) and run it directly — zero installation required.

### Option 3: Install via npm (Node.js)
```bash
npm install -g memo-clipboard
memo
```
Or run directly with `npx`:
```bash
npx memo-clipboard
```
*(Automatically downloads the latest Windows release binary on first run if not already installed.)*

### Option 4: One-Click Local Install (from source)
```powershell
npm run install:windows
# or directly:
powershell -ExecutionPolicy Bypass -File scripts/install.ps1
```

### Option 5: Build from Source (Pure Rust)
```powershell
cargo test
cargo build --release
# Output: target/release/memo.exe
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + Shift + V` | Toggle Memo window *(customizable in `⚙ Settings`)* |
| `Enter` | Paste selected item (or merge multiple selected items) |
| `Shift + Enter` | Paste as **plain text** (strips HTML/RTF formatting) |
| `Ctrl + C` | Copy to clipboard without pasting |
| `Ctrl + E` | Edit selected text/code clip inline (`Ctrl + S` to save) |
| `Ctrl + P` | Pin / Unpin item |
| `Alt + 1..9` | Quick-paste top 9 items |
| `Ctrl + A` / `Ctrl + V` | Select all / Paste inside search box |
| `Delete` | Delete selected item |
| `Esc` | Clear search, cancel edit, or hide window |

---

## Privacy & Security

- **100% Local & Offline:** All clipboard history is stored locally in `%APPDATA%\memo\memo.db` and `%APPDATA%\memo\images\`. Zero telemetry, zero network calls.
- **OS Privacy Compliance:** Automatically ignores clipboard entries marked with `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, or `CanIncludeInClipboardHistory = 0`.
- **App Blacklist:** Skips password managers (`keepass.exe`, `keepassxc.exe`, `1password.exe`, `bitwarden.exe`) by default (configurable in `%APPDATA%\memo\settings.json`).
- **Legal & Policies:** [Privacy Policy](https://onursercanyilmaz.github.io/memo/privacy.html) · [Terms of Use & Disclaimer](https://onursercanyilmaz.github.io/memo/terms.html)

---

## Code Signing

> Free code signing provided by **[SignPath.io](https://signpath.io/)**, certificate by **[SignPath Foundation](https://signpath.org/)**.

Our release pipeline (`.github/workflows/release.yml`) is integrated with SignPath.io so signed release binaries eliminate the Windows SmartScreen *"Unknown Publisher"* warning.

<details>
<summary>Maintainer setup to activate SignPath.io signing on GitHub Actions</summary>

1. Register the open-source project `onursercanyilmaz/memo` at [SignPath.io](https://about.signpath.io/product/open-source).
2. Add the following in **GitHub Repository Settings → Secrets and variables → Actions**:
   - **Secret:** `SIGNPATH_API_TOKEN`
   - **Variables:** `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` (default: `memo`), `SIGNPATH_SIGNING_POLICY_SLUG` (default: `release-signing`).
3. Push a new tag (`git tag v0.2.1 && git push --tags`) — signed `Memo-Setup-*.exe` and `memo-windows-x64.exe` will be published automatically.

</details>

---

## Project Structure

```text
memo/
├── src/
│   ├── main.rs        # Win32 message loop, single-instance guard, tray & hotkey routing
│   ├── ui.rs          # Software Direct2D / DirectWrite UI, settings, key recorder, context menu
│   ├── db.rs          # Bundled SQLite + FTS5 schema, folders, retention cleanup
│   ├── clipboard.rs   # Win32 clipboard listener, multi-format read/write, PNG image & privacy filters
│   ├── paste.rs       # Global RegisterHotKey, focus capture/restore, SendInput Ctrl+V
│   ├── tray.rs        # System tray icon & context menu
│   └── config.rs      # JSON settings, keybindings, Windows Registry autostart
├── assets/            # App icon (memo.ico & memo.png)
├── docs/              # GitHub Pages landing site
├── bin/memo.js        # Node.js CLI wrapper
├── installer/memo.iss # Inno Setup Windows installer script (Desktop shortcut + uninstaller)
├── scripts/install.ps1# Local PowerShell installer (Desktop + Start Menu shortcuts)
└── .github/workflows/ # CI, GitHub Pages, SignPath.io code signing & Release automation
```

---

## License

[MIT](LICENSE)
