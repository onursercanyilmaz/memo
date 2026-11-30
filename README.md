<div align="center">
  <img src="assets/memo.png" alt="Memo Logo" width="128" height="128" />
  <h1>Memo</h1>
  <p><strong>Ultra-lightweight, blazing-fast Windows clipboard manager built with pure Rust &amp; Direct2D.</strong></p>

  <p>
    <a href="https://onursercanyilmaz.github.io/memo/"><img src="https://img.shields.io/badge/website-GitHub%20Pages-4F8CFF?style=flat-square" alt="Website" /></a>
    <a href="https://github.com/onursercanyilmaz/memo/releases"><img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4?style=flat-square&logo=windows" alt="Windows" /></a>
    <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-1.80%2B-orange?style=flat-square&logo=rust" alt="Rust" /></a>
    <a href="https://www.npmjs.com/package/memo-clipboard"><img src="https://img.shields.io/badge/npm-memo--clipboard-CB3837?style=flat-square&logo=npm" alt="npm" /></a>
    <img src="https://img.shields.io/badge/binary-~1.5%20MB-brightgreen?style=flat-square" alt="Binary Size" />
    <img src="https://img.shields.io/badge/idle%20RAM-~2.4%20MB-blue?style=flat-square" alt="Idle RAM" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-lightgrey?style=flat-square" alt="License" /></a>
  </p>
</div>

---

**Memo** is a modern, open-source alternative to Ditto. It captures your clipboard history with **0% idle CPU**, stores it in an **FTS5-indexed SQLite** database, and renders a sleek two-pane **Direct2D / DirectWrite** interface with **customizable global & in-app keybindings** — all in a single **~1.5 MB** native executable with **~2.4 MB** idle private memory.

## Features

- **Zero-Polling Clipboard Listener:** Uses Win32 `AddClipboardFormatListener` (`WM_CLIPBOARDUPDATE`) for 0% idle CPU usage.
- **Multi-Format Capture:** Plain text, code snippets, URLs, rich text (`HTML` / `RTF`), images (`PNG` stored on disk outside the DB), and file lists (`CF_HDROP`).
- **Instant Auto-Paste:** Remembers your previous active window (`HWND`), hides on selection, restores focus, and simulates `Ctrl + V` via `SendInput`.
- **Customizable Keybindings:** Built-in **Shortcut Recorder** in Settings (`⚙`) lets you assign any global hotkey (`Ctrl/Shift/Alt/Win + Key` or `F1..F12`) and customize in-window actions.
- **Folders & Pinning Protection:** Organize clips into custom folders or pin (`📌`) important snippets — pinned and folder-assigned items are **never deleted** by retention cleanup.
- **Multi-Select Merge Paste:** Use `Ctrl + Click` or `Shift + Click` to select multiple items and paste them merged in one shot.
- **Inline Editing & Context Menu:** Press `Ctrl + E` (or right-click any card) to edit text clips in place, move to folders, pin, or paste as plain text.
- **Smart Previews:**
  - **Hex Colors (`#4F8CFF` / `#f0a`):** Live color swatches in both the list and preview pane.
  - **JSON:** Automatic pretty-printed preview.
  - **Links:** One-click `🌐 Open` button to launch URLs in your default browser.
- **Privacy & Blacklist:** Respects `ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInClipboardHistory` and skips password managers (`keepass.exe`, `1password.exe`, `bitwarden.exe`) by default.
- **Dark & Light Themes:** Instant toggle, frameless rounded window (`DwmSetWindowAttribute`), draggable top bar, and system tray integration.

---

## Performance & Footprint

| Metric | Memo (v0.2.0) |
| :--- | :--- |
| **Executable Size** | `~1.5 MB` (single `.exe`, zero external DLLs) |
| **Idle RAM (Private)** | `~2.4 MB` |
| **Open UI RAM (Private, Software D2D)** | `~12.3 MB` |
| **Open Latency** | `< 5 ms` |

---

## Installation

### Option 1: Windows Installer (Recommended)
Download **`Memo-Setup-vX.Y.Z.exe`** from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases):
- Installs to `%LOCALAPPDATA%\Memo` (no admin rights required)
- Creates a **Desktop shortcut** and Start Menu entry
- Optional **Start with Windows** integration

### Option 2: Portable Executable
Download **`memo-windows-x64.exe`** from [GitHub Releases](https://github.com/onursercanyilmaz/memo/releases) and run it directly — no installation needed.

### Option 3: Install via npm (Node.js)
```bash
npm install -g memo-clipboard
memo
```
Or run directly without global install:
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
This builds (if needed), installs to `%LOCALAPPDATA%\Memo\memo.exe`, and creates a **Memo** shortcut on your Desktop and Start Menu.

### Option 5: Build with Cargo (Pure Rust)
```powershell
cargo test
cargo build --release
# Output: target/release/memo.exe
```

---

## Default Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + Shift + V` | Toggle Memo window *(customizable in `⚙ Settings`)* |
| `Enter` | Paste selected item (or merge-paste multiple selected items) |
| `Shift + Enter` | Paste as **plain text** (strips HTML/RTF formatting) |
| `Ctrl + C` | Copy to clipboard without pasting |
| `Ctrl + E` | Edit selected text/code clip inline (`Ctrl + S` to save) |
| `Ctrl + P` | Pin / Unpin item |
| `Alt + 1..9` | Quick-paste top 9 items |
| `Ctrl + A` / `Ctrl + V` | Select all / Paste inside search box |
| `Delete` | Delete selected item |
| `Esc` | Clear search or hide window |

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
├── bin/memo.js        # Node.js CLI wrapper
├── installer/memo.iss # Inno Setup Windows installer script (Desktop shortcut + uninstaller)
├── scripts/install.ps1# Local PowerShell installer (Desktop + Start Menu shortcuts)
└── .github/workflows/ # CI & automated GitHub Release builds
```

---

## License

[MIT](LICENSE)
