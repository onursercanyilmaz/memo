use crate::config::{HotkeyBinding, KeyBindings};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_MENU, VK_SHIFT,
    VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsWindow, SetForegroundWindow, ShowWindow, SW_HIDE,
};

pub const HOTKEY_TOGGLE_WINDOW: i32 = 1;
pub const HOTKEY_TOGGLE_PAUSE: i32 = 2;

pub fn register_global_hotkeys(hwnd: HWND, kb: &KeyBindings) -> Result<(), String> {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_WINDOW);
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_PAUSE);

        RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_WINDOW,
            HOT_KEY_MODIFIERS(kb.toggle_window.win32_modifiers()),
            kb.toggle_window.vk,
        )
        .map_err(|_| {
            format!(
                "Kısayol kaydedilemedi ({}). Başka bir uygulama kullanıyor olabilir.",
                kb.toggle_window.format_display()
            )
        })?;

        if let Some(ref pause_kb) = kb.toggle_pause {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_TOGGLE_PAUSE,
                HOT_KEY_MODIFIERS(pause_kb.win32_modifiers()),
                pause_kb.vk,
            );
        }
    }
    Ok(())
}

pub fn unregister_global_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_WINDOW);
        let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_PAUSE);
    }
}

pub fn test_register_hotkey(hwnd: HWND, binding: &HotkeyBinding) -> bool {
    const TEST_ID: i32 = 99;
    unsafe {
        let ok = RegisterHotKey(
            hwnd,
            TEST_ID,
            HOT_KEY_MODIFIERS(binding.win32_modifiers()),
            binding.vk,
        )
        .is_ok();
        if ok {
            let _ = UnregisterHotKey(hwnd, TEST_ID);
        }
        ok
    }
}

pub fn capture_previous_foreground(memo_hwnd: HWND) -> Option<HWND> {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && fg != memo_hwnd {
            Some(fg)
        } else {
            None
        }
    }
}

fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn hide_and_paste(memo_hwnd: HWND, target_hwnd: Option<HWND>, keep_open: bool) {
    unsafe {
        if !keep_open {
            let _ = ShowWindow(memo_hwnd, SW_HIDE);
        }

        if let Some(target) = target_hwnd {
            if IsWindow(target).as_bool() {
                let _ = SetForegroundWindow(target);
            }
        }
    }

    // Spawn a tiny thread so the Win32 message loop isn't blocked during the 30ms focus handoff
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(35));
        unsafe {
            // Ensure Shift/Alt aren't stuck from Shift+Enter or Alt+1..9
            let inputs = [
                key_input(VK_SHIFT, true),
                key_input(VK_MENU, true),
                key_input(VK_CONTROL, false),
                key_input(VK_V, false),
                key_input(VK_V, true),
                key_input(VK_CONTROL, true),
            ];
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    });
}
