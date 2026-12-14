use crate::settings::AppPaths;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    LookupIconIdFromDirectoryEx, SetForegroundWindow, TrackPopupMenuEx, HICON, LR_DEFAULTCOLOR,
    MF_STRING, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, WM_APP,
    WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
};

const ICON_BYTES: &[u8] = include_bytes!("../../assets/LocalDeck.ico");

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 77;
pub const CMD_OPEN: u32 = 1;
pub const CMD_EXIT: u32 = 2;

pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    uid: u32,
    added: bool,
    balloon_shown: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND) -> Self {
        let icon = load_embedded_icon(16, 16).unwrap_or_default();
        let uid = std::process::id() & 0x7FFF_FFFF;
        let mut tray = Self {
            hwnd,
            icon,
            uid,
            added: false,
            balloon_shown: false,
        };
        if tray.try_add() {
            std::thread::spawn(promote_tray_icon_async);
        }
        tray
    }

    pub fn is_added(&self) -> bool {
        self.added
    }

    pub fn try_add(&mut self) -> bool {
        if self.added {
            return true;
        }
        let data = self.make_data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        unsafe {
            self.added = Shell_NotifyIconW(NIM_ADD, &data).as_bool();
        }
        self.added
    }

    pub fn show_balloon_once(&mut self) {
        if !self.added || self.balloon_shown {
            return;
        }
        self.balloon_shown = true;
        let mut data = self.make_data(NIF_INFO);
        write_wide(&mut data.szInfoTitle, "桌仪");
        write_wide(
            &mut data.szInfo,
            "已隐藏到右下角托盘。若没看到 77 图标，点任务栏的 ^ 展开隐藏图标。",
        );
        data.dwInfoFlags = NIIF_INFO;
        data.Anonymous.uTimeout = 3000;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn handle_callback(&self, lparam: isize) -> Option<u32> {
        let msg = (lparam as u32) & 0xFFFF;
        match msg {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => Some(CMD_OPEN),
            WM_RBUTTONUP | WM_CONTEXTMENU => self.show_context_menu(),
            _ => None,
        }
    }

    fn show_context_menu(&self) -> Option<u32> {
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let open_w: Vec<u16> = "打开\0".encode_utf16().collect();
            let exit_w: Vec<u16> = "退出\0".encode_utf16().collect();
            let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, PCWSTR(open_w.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, PCWSTR(exit_w.as_ptr()));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenuEx(
                menu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            if cmd.0 > 0 {
                Some(cmd.0 as u32)
            } else {
                None
            }
        }
    }

    fn make_data(&self, flags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.uid,
            uFlags: flags,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: self.icon,
            ..Default::default()
        };
        write_wide(&mut data.szTip, "桌仪");
        data
    }

    pub fn remove(&mut self) {
        if self.added {
            let data = self.make_data(NIF_MESSAGE);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            self.added = false;
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
        if !self.icon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

pub fn load_embedded_icon(w: i32, h: i32) -> Option<HICON> {
    if ICON_BYTES.len() < 22 {
        return None;
    }
    unsafe {
        let offset = LookupIconIdFromDirectoryEx(ICON_BYTES.as_ptr(), true, w, h, LR_DEFAULTCOLOR);
        if offset <= 0 || (offset as usize) >= ICON_BYTES.len() {
            // Manual fallback: parse ICO header (6 bytes) + entries (16 bytes each)
            let count = u16::from_le_bytes([ICON_BYTES[4], ICON_BYTES[5]]) as usize;
            let mut best: Option<(usize, usize)> = None;
            let mut best_diff = i32::MAX;
            for i in 0..count {
                let base = 6 + i * 16;
                if base + 16 > ICON_BYTES.len() {
                    break;
                }
                let iw = if ICON_BYTES[base] == 0 { 256 } else { ICON_BYTES[base] as i32 };
                let size = u32::from_le_bytes([
                    ICON_BYTES[base + 8],
                    ICON_BYTES[base + 9],
                    ICON_BYTES[base + 10],
                    ICON_BYTES[base + 11],
                ]) as usize;
                let off = u32::from_le_bytes([
                    ICON_BYTES[base + 12],
                    ICON_BYTES[base + 13],
                    ICON_BYTES[base + 14],
                    ICON_BYTES[base + 15],
                ]) as usize;
                let diff = (iw - w).abs();
                if off + size <= ICON_BYTES.len() && diff < best_diff {
                    best_diff = diff;
                    best = Some((off, size));
                }
            }
            let (off, size) = best?;
            return CreateIconFromResourceEx(
                &ICON_BYTES[off..off + size],
                true,
                0x0003_0000,
                w,
                h,
                LR_DEFAULTCOLOR,
            )
            .ok();
        }
        CreateIconFromResourceEx(
            &ICON_BYTES[offset as usize..],
            true,
            0x0003_0000,
            w,
            h,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}

fn write_wide(dst: &mut [u16], text: &str) {
    let mut i = 0;
    for ch in text.encode_utf16() {
        if i + 1 >= dst.len() {
            break;
        }
        dst[i] = ch;
        i += 1;
    }
    if !dst.is_empty() {
        dst[i.min(dst.len() - 1)] = 0;
    }
}

fn promote_tray_icon_async() {
    std::thread::sleep(std::time::Duration::from_secs(2));
    let exe = AppPaths::executable_path()
        .to_string_lossy()
        .to_ascii_lowercase();
    let root_path: Vec<u16> = "Control Panel\\NotifyIconSettings\0".encode_utf16().collect();
    let exe_val: Vec<u16> = "ExecutablePath\0".encode_utf16().collect();
    let promo_val: Vec<u16> = "IsPromoted\0".encode_utf16().collect();

    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(root_path.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut root,
        )
        .is_err()
        {
            return;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 128];
            let mut name_len = name_buf.len() as u32;
            if RegEnumKeyExW(
                root,
                idx,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            idx += 1;
            let mut sub = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(name_buf.as_ptr()), 0, KEY_READ | KEY_WRITE, &mut sub).is_ok() {
                let mut path_buf = [0u16; 512];
                let mut bytes = (path_buf.len() * 2) as u32;
                if RegQueryValueExW(
                    sub,
                    PCWSTR(exe_val.as_ptr()),
                    None,
                    None,
                    Some(path_buf.as_mut_ptr() as *mut u8),
                    Some(&mut bytes),
                )
                .is_ok()
                {
                    let chars = (bytes as usize) / 2;
                    let candidate = String::from_utf16_lossy(&path_buf[..chars.min(path_buf.len())])
                        .trim_end_matches('\0')
                        .trim()
                        .trim_matches('"')
                        .to_ascii_lowercase();
                    if candidate == exe {
                        let mut existing = 0u32;
                        let mut elen = 4u32;
                        if RegQueryValueExW(
                            sub,
                            PCWSTR(promo_val.as_ptr()),
                            None,
                            None,
                            Some(&mut existing as *mut u32 as *mut u8),
                            Some(&mut elen),
                        )
                        .is_err()
                        {
                            let one = 1u32.to_le_bytes();
                            let _ = RegSetValueExW(
                                sub,
                                PCWSTR(promo_val.as_ptr()),
                                0,
                                REG_DWORD,
                                Some(&one),
                            );
                        }
                    }
                }
                let _ = RegCloseKey(sub);
            }
        }
        let _ = RegCloseKey(root);
    }
}
