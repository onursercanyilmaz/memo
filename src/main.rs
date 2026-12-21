#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod clipboard;
mod config;
mod db;
#[cfg(target_os = "windows")]
mod dictate;
mod i18n;
#[cfg(target_os = "windows")]
mod paste;
#[cfg(target_os = "windows")]
mod tray;
#[cfg(target_os = "windows")]
mod ui;
mod voice;
#[cfg(not(target_os = "windows"))]
mod unix_app;
#[cfg(not(target_os = "windows"))]
mod unix_clipboard;
#[cfg(not(target_os = "windows"))]
mod unix_platform;

#[cfg(target_os = "windows")]
mod win_app {
    use crate::clipboard::{process_raw_clipboard, read_raw_clipboard, start_ole_drag, RawClipboard};
    use crate::config::{db_path, images_dir, Settings};
    use crate::db::Database;
    use crate::paste::{
        capture_previous_foreground, register_global_hotkeys, unregister_global_hotkeys,
        HOTKEY_TOGGLE_PAUSE, HOTKEY_TOGGLE_WINDOW,
    };
    use crate::tray::{
        TrayIcon, IDM_CLEAR, IDM_EXIT, IDM_OPEN, IDM_PAUSE, IDM_SETTINGS, WM_TRAYICON,
    };
    use crate::dictate::{open_dictation_window, take_dictated_text, WM_DICTATE_OPEN, WM_DICTATE_RESULT};
    use crate::ui::{AppState, WIN_HEIGHT, WIN_WIDTH};
    use crate::voice::{
        has_voice_profile, start_voice_listener, stop_voice_listener, WM_VOICE_ENROLL_PROGRESS,
        WM_VOICE_WAKE,
    };
    use std::cell::RefCell;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::sync::mpsc;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
    use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use windows::Win32::System::Threading::{
        AttachThreadInput, CreateMutexW, GetCurrentThreadId,
    };
    use windows::Win32::UI::HiDpi::{
        GetDpiForWindow, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetForegroundWindow,
        GetMessageW, GetWindowRect, GetWindowThreadProcessId, LoadCursorW, LoadIconW,
        PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetForegroundWindow,
        SetWindowPos, ShowWindow, TranslateMessage, CS_DBLCLKS, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
        HTTOPLEFT, HTTOPRIGHT, HWND_TOPMOST, IDC_ARROW, MINMAXINFO, MSG, SWP_NOACTIVATE,
        SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR,
        WM_CLIPBOARDUPDATE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES,
        WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_NCLBUTTONDOWN,
        WM_PAINT, WM_RBUTTONUP, WM_SETICON, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    };

    const WM_HIDE_WINDOW: u32 = WM_APP + 2;
    const WM_CLIP_SAVED: u32 = WM_APP + 3;

    thread_local! {
        static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
        static TRAY: RefCell<Option<TrayIcon>> = const { RefCell::new(None) };
        static CLIP_TX: RefCell<Option<mpsc::Sender<(RawClipboard, usize, u32)>>> = const { RefCell::new(None) };
        static DRAG_CANDIDATE: RefCell<Option<(f32, f32, usize)>> = const { RefCell::new(None) };
    }

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn apply_show_window(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    let cur_tid = GetCurrentThreadId();
    let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
    let _ = SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        x,
        y,
        w,
        h,
        SWP_SHOWWINDOW,
    );
    let _ = SetForegroundWindow(hwnd);
    if attached {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
    let _ = InvalidateRect(hwnd, None, false);
}

fn toggle_window(hwnd: HWND) {
    enum Action {
        None,
        Hide,
        Show(i32, i32, i32, i32),
    }
    let act = APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut app) = *guard {
                if app.visible {
                    app.prepare_hide();
                    return Action::Hide;
                } else {
                    let prev = capture_previous_foreground(hwnd);
                    let (x, y, w, h) = app.prepare_show(prev);
                    return Action::Show(x, y, w, h);
                }
            }
        }
        Action::None
    });
    unsafe {
        match act {
            Action::Hide => {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            Action::Show(x, y, w, h) => apply_show_window(hwnd, x, y, w, h),
            Action::None => {}
        }
    }
}

fn open_window(hwnd: HWND, open_settings: bool) {
    let pos = APP.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(ref mut app) = *guard {
                let prev = if app.visible {
                    app.prev_foreground
                } else {
                    capture_previous_foreground(hwnd)
                };
                let (x, y, w, h) = app.prepare_show(prev);
                if open_settings {
                    app.show_settings = true;
                }
                return Some((x, y, w, h));
            }
        }
        None
    });
    if let Some((x, y, w, h)) = pos {
        unsafe { apply_show_window(hwnd, x, y, w, h) };
    }
}

fn toggle_pause() {
    let paused = APP.with(|cell| {
        if let Some(ref mut app) = *cell.borrow_mut() {
            app.settings.paused = !app.settings.paused;
            let _ = app.settings.save();
            app.invalidate();
            app.settings.paused
        } else {
            false
        }
    });
    TRAY.with(|t| {
        if let Some(ref mut tray) = *t.borrow_mut() {
            tray.update_state(paused);
        }
    });
}

fn get_xy(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let px = (lparam.0 & 0xFFFF) as i16 as f32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
    let scale = dpi / 96.0;
    (px / scale, py / scale)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let _ = AddClipboardFormatListener(hwnd);
            let settings = Settings::load();
            let db = Database::open(&db_path()).expect("SQLite veritabanı açılamadı");
            let _ = db.enforce_retention(
                settings.max_items,
                settings.retention_days,
                Some(&images_dir()),
            );
            let _ = register_global_hotkeys(hwnd, &settings.keybindings);
            let paused = settings.paused;
            let voice_on = settings.voice_wake_enabled;
            let voice_sens = settings.voice_sensitivity;
            APP.with(|cell| {
                *cell.borrow_mut() = Some(AppState::new(hwnd, db, settings));
            });
            TRAY.with(|t| {
                *t.borrow_mut() = Some(TrayIcon::new(hwnd, paused));
            });
            DragAcceptFiles(hwnd, true);
            if voice_on && has_voice_profile() {
                start_voice_listener(hwnd, voice_sens);
            }

            let (tx, rx) = mpsc::channel::<(RawClipboard, usize, u32)>();
            let hwnd_val = hwnd.0 as isize;
            std::thread::spawn(move || {
                let Ok(bg_db) = Database::open(&db_path()) else {
                    return;
                };
                while let Ok((raw, max_items, retention_days)) = rx.recv() {
                    if let Some(new_clip) = process_raw_clipboard(raw) {
                        if bg_db.upsert_clip(new_clip).is_ok() {
                            let _ = bg_db.enforce_retention(
                                max_items,
                                retention_days,
                                Some(&images_dir()),
                            );
                            let target_hwnd = HWND(hwnd_val as *mut _);
                            let _ = PostMessageW(target_hwnd, WM_CLIP_SAVED, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            });
            CLIP_TX.with(|c| {
                *c.borrow_mut() = Some(tx);
            });
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            let job = APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(ref app) = *guard {
                        return read_raw_clipboard(hwnd, &app.settings).map(|raw| {
                            (raw, app.settings.max_items, app.settings.retention_days)
                        });
                    }
                }
                None
            });
            if let Some(payload) = job {
                CLIP_TX.with(|c| {
                    if let Some(ref tx) = *c.borrow() {
                        let _ = tx.send(payload);
                    }
                });
            }
            LRESULT(0)
        }
        0x0133 /* WM_CTLCOLOREDIT */ => {
            use windows::Win32::Graphics::Gdi::{CreateSolidBrush, SetBkColor, SetTextColor, HDC};
            use windows::Win32::Foundation::COLORREF;
            let hdc = HDC(wparam.0 as *mut _);
            let is_dark = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|a| a.settings.theme.is_dark()))
                    .unwrap_or(true)
            });
            let (bg, fg) = if is_dark {
                (0x0029201du32, 0x00f9f3f0u32) // BGR for #1d2029 / #f0f3f9
            } else {
                (0x00ffffffu32, 0x00241a16u32)
            };
            SetTextColor(hdc, COLORREF(fg));
            SetBkColor(hdc, COLORREF(bg));
            let brush = CreateSolidBrush(COLORREF(bg));
            LRESULT(brush.0 as isize)
        }
        WM_TIMER => {
            if wparam.0 == 42 {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            app.check_dictation_autosave();
                        }
                    }
                });
            } else if wparam.0 == 43 {
                let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, 43);
                use windows::Win32::UI::Input::KeyboardAndMouse::{
                    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
                    VIRTUAL_KEY, VK_LWIN,
                };
                let inputs = [
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LWIN, ..Default::default() } },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(b'H' as u16), ..Default::default() } },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(b'H' as u16), dwFlags: KEYEVENTF_KEYUP, ..Default::default() } },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_LWIN, dwFlags: KEYEVENTF_KEYUP, ..Default::default() } },
                    },
                ];
                let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
            LRESULT(0)
        }
        WM_DICTATE_OPEN => {
            let lang = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|a| a.settings.language))
                    .unwrap_or_default()
            });
            open_dictation_window(hwnd, lang);
            LRESULT(0)
        }
        WM_DICTATE_RESULT => {
            if let Some(text) = take_dictated_text() {
                let open_web = wparam.0 == 1;
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            app.save_voice_clip(text, open_web);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_VOICE_WAKE => {
            let already_vis = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|a| a.visible))
                    .unwrap_or(false)
            });
            if !already_vis {
                open_window(hwnd, false);
            }
            LRESULT(0)
        }
        WM_VOICE_ENROLL_PROGRESS => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.on_voice_enroll_progress(wparam.0);
                    }
                }
            });
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut _);
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; (len + 1) as usize];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                let s = OsString::from_wide(&buf[..len as usize])
                    .to_string_lossy()
                    .to_string();
                if !s.is_empty() {
                    paths.push(s);
                }
            }
            DragFinish(hdrop);
            if !paths.is_empty() {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            app.add_dropped_files(paths);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLIP_SAVED => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        if app.visible {
                            app.reload_data();
                            app.invalidate();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_HOTKEY => {
            match wparam.0 as i32 {
                HOTKEY_TOGGLE_WINDOW => toggle_window(hwnd),
                HOTKEY_TOGGLE_PAUSE => toggle_pause(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TRAYICON => {
            let ev = lparam.0 as u32;
            if ev == WM_LBUTTONDBLCLK || ev == WM_LBUTTONDOWN {
                toggle_window(hwnd);
            } else if ev == WM_RBUTTONUP {
                let paused = APP.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|a| a.settings.paused)
                        .unwrap_or(false)
                });
                TRAY.with(|t| {
                    if let Some(ref tray) = *t.borrow() {
                        tray.show_context_menu(paused);
                    }
                });
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            match cmd {
                IDM_OPEN => open_window(hwnd, false),
                IDM_PAUSE => toggle_pause(),
                IDM_SETTINGS => open_window(hwnd, true),
                IDM_CLEAR => {
                    APP.with(|cell| {
                        if let Some(ref mut app) = *cell.borrow_mut() {
                            let _ = app.db.clear_unpinned();
                            app.reload_data();
                            app.invalidate();
                        }
                    });
                }
                IDM_EXIT => {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                }
                c if c >= 2001 && c <= 2200 => {
                    APP.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(ref mut app) = *guard {
                                app.handle_context_command(c);
                            }
                        }
                    });
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_HIDE_WINDOW => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active = (wparam.0 & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                let should_hide = APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            let grace_over = app
                                .last_shown
                                .map(|t| t.elapsed() > std::time::Duration::from_millis(200))
                                .unwrap_or(true);
                            if app.visible
                                && !app.settings.pin_window
                                && app.recording_key.is_none()
                                && !app.context_menu_open
                                && grace_over
                            {
                                app.prepare_hide();
                                return true;
                            }
                        }
                    }
                    false
                });
                if should_hide {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            } else if lparam.0 != 0 {
                let other = HWND(lparam.0 as *mut _);
                if other != hwnd {
                    APP.with(|cell| {
                        if let Ok(mut guard) = cell.try_borrow_mut() {
                            if let Some(ref mut app) = *guard {
                                app.prev_foreground = Some(other);
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96) as f32;
            let suggested = unsafe { &*(lparam.0 as *const windows::Win32::Foundation::RECT) };
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.on_dpi_changed(new_dpi);
                    }
                }
            });
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
            let scale = dpi / 96.0;
            mmi.ptMinTrackSize.x = (280.0 * scale).round() as i32;
            mmi.ptMinTrackSize.y = (220.0 * scale).round() as i32;
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut rc = windows::Win32::Foundation::RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                let px = (lparam.0 & 0xFFFF) as i16 as i32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
                let border = (6.0 * (dpi / 96.0)).round() as i32;
                let left = px < rc.left + border;
                let right = px >= rc.right - border;
                let top = py < rc.top + border;
                let bottom = py >= rc.bottom - border;
                let hit = match (left, right, top, bottom) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTCLIENT,
                };
                if hit != HTCLIENT {
                    return LRESULT(hit as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_EXITSIZEMOVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.save_window_bounds();
                    }
                }
            });
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.resize(w, h);
                    }
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut ps);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.render();
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let handled = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        return app.on_key_down(wparam.0 as u32);
                    }
                }
                false
            });
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            app.on_char(ch);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = get_xy(hwnd, lparam);
            if (wparam.0 & 1) != 0 {
                let start_item = DRAG_CANDIDATE.with(|dc| {
                    if let Some((sx, sy, idx)) = *dc.borrow() {
                        if (x - sx).abs() > 8.0 || (y - sy).abs() > 8.0 {
                            *dc.borrow_mut() = None;
                            return Some(idx);
                        }
                    }
                    None
                });
                if let Some(idx) = start_item {
                    let item_opt = APP.with(|cell| {
                        cell.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().and_then(|a| a.items.get(idx).cloned()))
                    });
                    if let Some(item) = item_opt {
                        start_ole_drag(&item);
                        return LRESULT(0);
                    }
                }
            } else {
                DRAG_CANDIDATE.with(|dc| *dc.borrow_mut() = None);
            }
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.on_mouse_move(x, y);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            DRAG_CANDIDATE.with(|dc| *dc.borrow_mut() = None);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = get_xy(hwnd, lparam);
            let (start_drag, drag_idx) = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        let d = app.on_click(x, y, false);
                        let item_idx = if !d && !app.is_compact() && !app.show_settings {
                            app.hit_item_at(x, y)
                        } else {
                            None
                        };
                        return (d, item_idx);
                    }
                }
                (false, None)
            });
            DRAG_CANDIDATE.with(|dc| {
                *dc.borrow_mut() = drag_idx.map(|idx| (x, y, idx));
            });
            if start_drag {
                let _ = ReleaseCapture();
                let _ = SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = get_xy(hwnd, lparam);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        let _ = app.on_click(x, y, true);
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = get_xy(hwnd, lparam);
            let show_menu = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        return app.prepare_right_click(x, y);
                    }
                }
                false
            });
            if show_menu {
                APP.with(|cell| {
                    if let Ok(guard) = cell.try_borrow() {
                        if let Some(ref app) = *guard {
                            app.show_item_context_menu();
                        }
                    }
                });
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(ref mut app) = *guard {
                            app.context_menu_open = false;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(ref mut app) = *guard {
                        app.on_mouse_wheel(delta);
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            stop_voice_listener();
            unregister_global_hotkeys(hwnd);
            let _ = RemoveClipboardFormatListener(hwnd);
            CLIP_TX.with(|c| {
                *c.borrow_mut() = None;
            });
            TRAY.with(|t| {
                *t.borrow_mut() = None;
            });
            APP.with(|cell| {
                *cell.borrow_mut() = None;
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);

        // Single-instance guard: if already running, bring existing window to front
        let mutex_name = to_wide_null("Local\\MemoClipboardManagerMutex");
        let _mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = to_wide_null("MemoClipboardWindowClass");
            if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, WM_COMMAND, WPARAM(IDM_OPEN), LPARAM(0));
                }
            }
            OleUninitialize();
            return;
        }

        let hinstance = GetModuleHandleW(None).unwrap();
        let hicon = LoadIconW(hinstance, PCWSTR(1usize as *const u16)).unwrap_or_default();
        let hcursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let class_name = to_wide_null("MemoClipboardWindowClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hIcon: hicon,
            hIconSm: hicon,
            hCursor: hcursor,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let title = to_wide_null("Memo");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_APPWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            0,
            0,
            WIN_WIDTH,
            WIN_HEIGHT,
            None,
            None,
            hinstance,
            None,
        )
        .expect("Pencere oluşturulamadı");
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(1), LPARAM(hicon.0 as isize));
        let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(0), LPARAM(hicon.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        OleUninitialize();
    }
}
}

fn main() {
    #[cfg(target_os = "windows")]
    win_app::run();
    #[cfg(not(target_os = "windows"))]
    unix_app::run();
}
