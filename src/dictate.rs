use crate::config::UiLanguage;
use crate::i18n::l10n;
use std::sync::{Mutex, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{CreateFontW, GetStockObject, COLOR_WINDOW, DEFAULT_GUI_FONT, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_LWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, GetWindowTextLengthW,
    GetWindowTextW, KillTimer, LoadIconW, PostMessageW, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetTimer, ShowWindow, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, ES_AUTOVSCROLL,
    ES_MULTILINE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETFONT,
    WM_TIMER, WNDCLASSEXW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

pub const WM_DICTATE_RESULT: u32 = 0x8000 + 6; // WM_APP + 6
pub const WM_DICTATE_OPEN: u32 = 0x8000 + 7; // WM_APP + 7

const ID_EDIT: isize = 3001;
const ID_SAVE: isize = 3002;
const ID_SEARCH: isize = 3003;
const ID_CANCEL: isize = 3004;

const TIMER_START_WIN_H: usize = 1;
const TIMER_AUTOSAVE: usize = 2;
const AUTOSAVE_IDLE_TICKS: u32 = 6; // 6 * 350ms = ~2.1s after user stops speaking

struct DictateState {
    parent_hwnd: isize,
    edit_hwnd: isize,
    win_hwnd: isize,
    last_text: String,
    idle_ticks: u32,
}

static STATE: OnceLock<Mutex<DictateState>> = OnceLock::new();
static RESULT_TEXT: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn state_lock() -> &'static Mutex<DictateState> {
    STATE.get_or_init(|| {
        Mutex::new(DictateState {
            parent_hwnd: 0,
            edit_hwnd: 0,
            win_hwnd: 0,
            last_text: String::new(),
            idle_ticks: 0,
        })
    })
}

pub fn take_dictated_text() -> Option<String> {
    RESULT_TEXT
        .get_or_init(|| Mutex::new(None))
        .lock()
        .ok()?
        .take()
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn trigger_win_h() {
    unsafe {
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(b'H' as u16),
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(b'H' as u16),
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_LWIN,
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn read_edit_text(edit: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(edit);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let read = GetWindowTextW(edit, &mut buf);
        String::from_utf16_lossy(&buf[..read.max(0) as usize])
            .trim()
            .to_string()
    }
}

unsafe fn commit_and_close(hwnd: HWND, open_web: bool) {
    let (parent_raw, edit_raw) = state_lock()
        .lock()
        .map(|g| (g.parent_hwnd, g.edit_hwnd))
        .unwrap_or((0, 0));
    let text = read_edit_text(HWND(edit_raw as *mut _));
    if !text.is_empty() {
        if let Ok(mut res) = RESULT_TEXT.get_or_init(|| Mutex::new(None)).lock() {
            *res = Some(text);
        }
        let search_flag = if open_web { 1usize } else { 0usize };
        let _ = PostMessageW(
            HWND(parent_raw as *mut _),
            WM_DICTATE_RESULT,
            WPARAM(search_flag),
            LPARAM(0),
        );
    }
    let _ = KillTimer(hwnd, TIMER_START_WIN_H);
    let _ = KillTimer(hwnd, TIMER_AUTOSAVE);
    let _ = DestroyWindow(hwnd);
}

unsafe extern "system" fn dictate_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == TIMER_START_WIN_H {
                let _ = KillTimer(hwnd, TIMER_START_WIN_H);
                let edit_raw = state_lock().lock().map(|g| g.edit_hwnd).unwrap_or(0);
                if edit_raw != 0 {
                    let _ = SetFocus(HWND(edit_raw as *mut _));
                    trigger_win_h();
                }
            } else if wparam.0 == TIMER_AUTOSAVE {
                let (edit_raw, should_commit) = {
                    let mut g = match state_lock().lock() {
                        Ok(g) => g,
                        Err(_) => return LRESULT(0),
                    };
                    let raw = g.edit_hwnd;
                    if raw == 0 {
                        (0, false)
                    } else {
                        let cur = read_edit_text(HWND(raw as *mut _));
                        if cur.is_empty() {
                            g.last_text.clear();
                            g.idle_ticks = 0;
                            (raw, false)
                        } else if cur != g.last_text {
                            g.last_text = cur;
                            g.idle_ticks = 0;
                            (raw, false)
                        } else {
                            g.idle_ticks += 1;
                            (raw, g.idle_ticks >= AUTOSAVE_IDLE_TICKS)
                        }
                    }
                };
                if edit_raw != 0 && should_commit {
                    commit_and_close(hwnd, false);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as isize;
            if id == ID_SAVE {
                commit_and_close(hwnd, false);
                return LRESULT(0);
            } else if id == ID_SEARCH {
                commit_and_close(hwnd, true);
                return LRESULT(0);
            } else if id == ID_CANCEL {
                let _ = KillTimer(hwnd, TIMER_START_WIN_H);
                let _ = KillTimer(hwnd, TIMER_AUTOSAVE);
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_START_WIN_H);
            let _ = KillTimer(hwnd, TIMER_AUTOSAVE);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Ok(mut g) = state_lock().lock() {
                g.win_hwnd = 0;
                g.edit_hwnd = 0;
                g.last_text.clear();
                g.idle_ticks = 0;
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn open_dictation_window(parent_hwnd: HWND, lang: UiLanguage) {
    unsafe {
        if let Ok(g) = state_lock().lock() {
            if g.win_hwnd != 0 {
                let existing = HWND(g.win_hwnd as *mut _);
                let edit = HWND(g.edit_hwnd as *mut _);
                drop(g);
                let _ = SetForegroundWindow(existing);
                let _ = SetFocus(edit);
                let _ = SetTimer(existing, TIMER_START_WIN_H, 200, None);
                return;
            }
        }

        let tr = l10n(lang);
        let hinst = GetModuleHandleW(None).unwrap();
        let hicon = LoadIconW(hinst, PCWSTR(1usize as *const u16)).unwrap_or_default();
        let cls = to_wide_null("MemoVoiceDictateClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(dictate_wnd_proc),
            hInstance: hinst.into(),
            hIcon: hicon,
            hIconSm: hicon,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as *mut _),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let w = 490;
        let h = 236;
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;

        let title = to_wide_null(tr.voice_dictate_title);
        let Ok(win) = CreateWindowExW(
            WS_EX_TOPMOST,
            PCWSTR(cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            x,
            y,
            w,
            h,
            None,
            None,
            hinst,
            None,
        ) else {
            return;
        };

        let dark_val: i32 = 1;
        let _ = DwmSetWindowAttribute(
            win,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let font = CreateFontW(
            -15,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            PCWSTR(to_wide_null("Segoe UI").as_ptr()),
        );
        let def_font = if !font.0.is_null() {
            font.0 as usize
        } else {
            GetStockObject(DEFAULT_GUI_FONT).0 as usize
        };

        let static_cls = to_wide_null("STATIC");
        let hint_txt = to_wide_null(tr.voice_dictate_hint);
        if let Ok(lbl) = CreateWindowExW(
            Default::default(),
            PCWSTR(static_cls.as_ptr()),
            PCWSTR(hint_txt.as_ptr()),
            WS_CHILD | WS_VISIBLE,
            14,
            10,
            w - 42,
            40,
            win,
            None,
            hinst,
            None,
        ) {
            let _ = SendMessageW(lbl, WM_SETFONT, WPARAM(def_font), LPARAM(1));
        }

        let edit_cls = to_wide_null("EDIT");
        let empty = to_wide_null("");
        let Ok(edit) = CreateWindowExW(
            Default::default(),
            PCWSTR(edit_cls.as_ptr()),
            PCWSTR(empty.as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_BORDER
                | WS_VSCROLL
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                    (ES_MULTILINE | ES_AUTOVSCROLL) as u32,
                ),
            14,
            54,
            w - 42,
            92,
            win,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_EDIT as *mut _),
            hinst,
            None,
        ) else {
            let _ = DestroyWindow(win);
            return;
        };
        let _ = SendMessageW(edit, WM_SETFONT, WPARAM(def_font), LPARAM(1));

        let btn_cls = to_wide_null("BUTTON");
        let b_save = CreateWindowExW(
            Default::default(),
            PCWSTR(btn_cls.as_ptr()),
            PCWSTR(to_wide_null(tr.save_enter).as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            14,
            156,
            116,
            32,
            win,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_SAVE as *mut _),
            hinst,
            None,
        );
        if let Ok(b) = b_save {
            let _ = SendMessageW(b, WM_SETFONT, WPARAM(def_font), LPARAM(1));
        }

        let search_btn_lbl = tr.voice_save_search.replace('&', "&&");
        let b_search = CreateWindowExW(
            Default::default(),
            PCWSTR(btn_cls.as_ptr()),
            PCWSTR(to_wide_null(&search_btn_lbl).as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            138,
            156,
            188,
            32,
            win,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_SEARCH as *mut _),
            hinst,
            None,
        );
        if let Ok(b) = b_search {
            let _ = SendMessageW(b, WM_SETFONT, WPARAM(def_font), LPARAM(1));
        }

        let b_cancel = CreateWindowExW(
            Default::default(),
            PCWSTR(btn_cls.as_ptr()),
            PCWSTR(to_wide_null(tr.cancel).as_ptr()),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
            334,
            156,
            122,
            32,
            win,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_CANCEL as *mut _),
            hinst,
            None,
        );
        if let Ok(b) = b_cancel {
            let _ = SendMessageW(b, WM_SETFONT, WPARAM(def_font), LPARAM(1));
        }

        if let Ok(mut g) = state_lock().lock() {
            g.parent_hwnd = parent_hwnd.0 as isize;
            g.edit_hwnd = edit.0 as isize;
            g.win_hwnd = win.0 as isize;
            g.last_text.clear();
            g.idle_ticks = 0;
        }

        let _ = ShowWindow(win, SW_SHOW);
        let _ = SetForegroundWindow(win);
        let _ = SetFocus(edit);
        // Trigger Win+H cleanly after 250ms so focus settles, and auto-save 2.1s after speech stops.
        let _ = SetTimer(win, TIMER_START_WIN_H, 250, None);
        let _ = SetTimer(win, TIMER_AUTOSAVE, 350, None);
    }
}
