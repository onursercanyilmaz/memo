use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    LoadImageW, SetForegroundWindow, TrackPopupMenu, HICON, ICONINFO, IMAGE_ICON, LR_DEFAULTSIZE,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RIGHTBUTTON, WM_APP,
};

pub const WM_TRAYICON: u32 = WM_APP + 1;
pub const IDM_OPEN: usize = 1001;
pub const IDM_PAUSE: usize = 1002;
pub const IDM_SETTINGS: usize = 1003;
pub const IDM_CLEAR: usize = 1004;
pub const IDM_EXIT: usize = 1005;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn create_memo_icon(paused: bool) -> HICON {
    unsafe {
        if !paused {
            if let Ok(hmod) = GetModuleHandleW(None) {
                if let Ok(h) = LoadImageW(
                    hmod,
                    PCWSTR(1usize as *const u16),
                    IMAGE_ICON,
                    16,
                    16,
                    LR_DEFAULTSIZE,
                ) {
                    if !h.0.is_null() {
                        return HICON(h.0);
                    }
                }
            }
        }
        let size = 16i32;
        let mut pixels = vec![0u32; (size * size) as usize];
        let bg: u32 = if paused { 0xFF6B7280 } else { 0xFF4F8CFF };
        let fg: u32 = 0xFFFFFFFF;

        for y in 0..size {
            for x in 0..size {
                // Rounded 16x16 badge
                let corner = (x < 2 || x >= size - 2) && (y < 2 || y >= size - 2);
                if !corner {
                    pixels[(y * size + x) as usize] = bg;
                }
            }
        }

        // Draw crisp 'M' letter in the center (x: 3..12, y: 4..12)
        let m_coords = [
            (3, 4), (3, 5), (3, 6), (3, 7), (3, 8), (3, 9), (3, 10), (3, 11),
            (4, 5), (5, 6), (6, 7), (7, 8), (8, 8), (9, 7), (10, 6), (11, 5),
            (12, 4), (12, 5), (12, 6), (12, 7), (12, 8), (12, 9), (12, 10), (12, 11),
        ];
        for (x, y) in m_coords {
            pixels[(y * size + x) as usize] = fg;
        }

        let hdc = CreateCompatibleDC(None);
        let color_bmp = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr() as *const _));
        let mask_bits = vec![0u8; ((size * size) / 8) as usize];
        let mask_bmp = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const _));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();

        let _ = SelectObject(hdc, color_bmp);
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        let _ = DeleteDC(hdc);
        icon
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, paused: bool) -> Self {
        let hicon = create_memo_icon(paused);
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = hicon;

        let tip = if paused {
            "Memo Pano Yöneticisi (Duraklatıldı)"
        } else {
            "Memo Pano Yöneticisi"
        };
        for (i, c) in tip.encode_utf16().take(127).enumerate() {
            nid.szTip[i] = c;
        }

        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
        Self { hwnd, hicon }
    }

    pub fn update_state(&mut self, paused: bool) {
        unsafe {
            if !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
            }
        }
        self.hicon = create_memo_icon(paused);
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_TIP;
        nid.hIcon = self.hicon;

        let tip = if paused {
            "Memo Pano Yöneticisi (Duraklatıldı)"
        } else {
            "Memo Pano Yöneticisi"
        };
        for (i, c) in tip.encode_utf16().take(127).enumerate() {
            nid.szTip[i] = c;
        }
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn show_context_menu(&self, paused: bool) {
        unsafe {
            let Ok(menu) = CreatePopupMenu() else {
                return;
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_OPEN,
                PCWSTR(to_wide_null("Memo'yu Aç").as_ptr()),
            );
            let pause_flags = if paused {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            let _ = AppendMenuW(
                menu,
                pause_flags,
                IDM_PAUSE,
                PCWSTR(to_wide_null("Pano Dinlemeyi Duraklat").as_ptr()),
            );
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_SETTINGS,
                PCWSTR(to_wide_null("Ayarlar ve Kısayollar").as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_CLEAR,
                PCWSTR(to_wide_null("Sabitlenmemiş Geçmişi Temizle").as_ptr()),
            );
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                IDM_EXIT,
                PCWSTR(to_wide_null("Çıkış").as_ptr()),
            );

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if !self.hicon.0.is_null() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}
