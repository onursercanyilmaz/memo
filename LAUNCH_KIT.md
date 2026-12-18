# Memo v1.0.0 — Growth & Launch Kit

Ready-to-use copy, links, and package manager submissions for launching and growing **Memo** (`https://onursercanyilmaz.github.io/memo/`).

---

## 1. GitHub Repository About & Topics (Do First)
Open `https://github.com/onursercanyilmaz/memo` → click the gear icon (⚙) next to **About** (top right):
- **Description:** `Ultra-lightweight, blazing-fast clipboard manager for Windows, macOS & Linux — built with pure Rust (~1.7 MB, 0% idle CPU).`
- **Website:** `https://onursercanyilmaz.github.io/memo/`
- **Topics:** `clipboard-manager` `rust` `ditto` `windows` `macos` `linux` `direct2d` `sqlite` `productivity` `open-source`

---

## 2. Product Hunt (`https://www.producthunt.com/posts/new`)
- **Name:** `Memo`
- **Tagline (max 60 chars):** `Blazing-fast 1.7 MB Rust clipboard manager for Win/Mac/Linux`
- **Link:** `https://onursercanyilmaz.github.io/memo/`
- **Topics:** `Productivity`, `Developer Tools`, `Open Source`, `Mac`, `Windows`
- **Description:**
  > Memo is a modern, open-source alternative to Ditto written in pure Rust — zero Electron, zero WebView, ~1.7 MB single executable, ~2.4 MB idle RAM, and 0% idle CPU.
  >
  > **Key Features:**
  > - Instant SQLite + FTS5 full-text search
  > - Resizable responsive UI + 1-click single-line compact mode (`⊟`)
  > - Drag & drop files into Memo, or drag text/images/files straight into any app
  > - Custom global hotkey recorder, folders, pinning, inline editing & dynamic snippet variables (`{{date}}`, `{{uuid}}`)
  > - Optional 100% local speaker-verified voice wake-word (`"Memo"`) on Windows, macOS & Linux
- **Maker's First Comment:**
  > Hey Product Hunt! 👋 I built Memo because I loved Ditto's speed on Windows, but wanted a modern UI, cross-platform support (Windows + macOS + Linux), and zero Electron bloat. On Windows it uses raw Win32 + Direct2D (~1.7 MB `.exe`); on macOS & Linux it runs natively via `egui` + `arboard`. Everything stays 100% local with SQLite FTS5. Feedback & PRs are welcome!

---

## 3. Hacker News — Show HN (`https://news.ycombinator.com/submit`)
- **Title:** `Show HN: Memo – 1.7 MB cross-platform clipboard manager in pure Rust (Win32/D2D + egui)`
- **URL:** `https://github.com/onursercanyilmaz/memo`
- **Comment:**
  > Built Memo as a modern open-source alternative to Ditto. Instead of bundling Electron (~150 MB), the Windows build talks directly to Win32 + Direct2D/DirectWrite (`~1.7 MB` single binary, `~2.4 MB` idle private RAM, `0%` idle CPU via `WM_CLIPBOARDUPDATE`). macOS and Linux share the same SQLite WAL + FTS5 core with an `eframe`/`egui` frontend.
  >
  > It also supports drag-and-drop (in and out via OLE `IDataObject` on Windows), a resizable single-line compact mode, custom global hotkeys, folders, and an opt-in 100% local DTW spectral speaker-verified wake-word (`"Memo"`). Happy to answer any questions on the Win32/Rust architecture!

---

## 4. Reddit Posts
- **Subreddits:** `r/rust`, `r/windows`, `r/macapps`, `r/opensource`, `r/software`
- **Title:** `Memo v1.0.0 — An ultra-lightweight (~1.7 MB) open-source Ditto alternative written in pure Rust (Windows, macOS & Linux)`
- **Body:**
  > I built **Memo**, a fast, privacy-first clipboard manager in pure Rust.
  > - **Website & Live Demo:** https://onursercanyilmaz.github.io/memo/
  > - **GitHub:** https://github.com/onursercanyilmaz/memo
  > - **Install:** `scoop bucket add memo https://github.com/onursercanyilmaz/memo && scoop install memo` (Windows), `brew tap onursercanyilmaz/memo https://github.com/onursercanyilmaz/memo && brew install --cask memo` (macOS), or `npx memo-clipboard`
  > - **Highlights:** Zero-polling clipboard capture, SQLite + FTS5 search, resizable single-line mini mode, drag-and-drop, folders, dynamic snippets, per-monitor DPI support, and optional local speaker-verified voice wake-word.

---

## 5. AlternativeTo (`https://alternativeto.net`)
- Submit **Memo** and add it as an alternative to **Ditto**, **CopyQ**, **Maccy**, and **Raycast Clipboard History**.

---

## 6. Submit to `microsoft/winget-pkgs`
The ready-to-submit manifests for `v1.0.0` are in [`packaging/winget/`](packaging/winget/):
- `OnurSercanYilmaz.Memo.yaml`
- `OnurSercanYilmaz.Memo.installer.yaml`
- `OnurSercanYilmaz.Memo.locale.en-US.yaml`

Copy them to `manifests/o/OnurSercanYilmaz/Memo/1.0.0/` in a fork of `microsoft/winget-pkgs` and open a PR (or use `wingetcreate submit`).
