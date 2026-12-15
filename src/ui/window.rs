use crate::hardware::SystemSampler;
use crate::quota::{antigravity, claude, codex, deepseek, minimax};
use crate::settings::{apply_startup_registration, load_settings, save_settings, AppSettings};
use crate::ui::renderer::{DashboardRenderer, RenderOptions, TopHover, TOPBAR_H, WINDOW_H, WINDOW_W};
use crate::ui::settings_view::{
    browse_exe, ButtonId, ComboId, SettingsHit, SettingsUiState, ToggleId,
};
use crate::ui::snap::WindowSnapper;
use crate::ui::state::{DashboardState, Tone};
use crate::ui::tray::{load_embedded_icon, TrayIcon, CMD_EXIT, CMD_OPEN, WM_TRAY_CALLBACK};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
const WM_MOUSELEAVE: u32 = 0x02A3;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HTCAPTION,
    HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_IBEAM, MSG, SC_MINIMIZE, SM_CXSCREEN,
    SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_RESTORE,
    SW_SHOW, ULW_ALPHA, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING,
    WM_NCLBUTTONDOWN, WM_SETCURSOR, WM_SYSCOMMAND, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOPMOST,
    WS_MINIMIZEBOX, WS_POPUP,
};

const WM_STATE_UPDATED: u32 = WM_APP + 10;
const WM_TEST_DONE: u32 = WM_APP + 22;

#[derive(Clone, Copy)]
enum TestTarget {
    DeepSeek,
    Claude,
    Agy,
    MiniMax,
}

struct AppWindow {
    hwnd: HWND,
    renderer: DashboardRenderer,
    state: Arc<Mutex<DashboardState>>,
    settings: AppSettings,
    tray: Option<TrayIcon>,
    snapper: WindowSnapper,
    active_tab_settings: bool,
    settings_ui: SettingsUiState,
    test_results: Arc<Mutex<Vec<(TestTarget, String, Tone)>>>,
    hover: TopHover,
    dragging_slider: bool,
    title_collapsed: bool,
    exit_requested: bool,
    demo_mode: bool,
    stop_flag: Arc<AtomicBool>,
    quota_generation: Arc<std::sync::atomic::AtomicU64>,
    hw_generation: Arc<std::sync::atomic::AtomicU64>,
}

pub fn run_gui(demo_mode: bool) -> Result<(), String> {
    let settings = load_settings();
    let renderer = DashboardRenderer::new()?;

    let class_w: Vec<u16> = "LocalDeckMainWindow\0".encode_utf16().collect();
    let title_w: Vec<u16> = "桌仪\0".encode_utf16().collect();

    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let icon = load_embedded_icon(32, 32).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst.into(),
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let ex_style = if settings.always_on_top {
            WS_EX_LAYERED | WS_EX_TOPMOST
        } else {
            WS_EX_LAYERED
        };

        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let init_w = WINDOW_W as i32;
        let init_h = WINDOW_H as i32;
        let init_x = (screen_w - init_w) / 2;
        let init_y = (screen_h - init_h) / 2;

        let hwnd = CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_MINIMIZEBOX,
            init_x,
            init_y,
            init_w,
            init_h,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let px_w = (WINDOW_W * scale).round() as i32;
        let px_h = (WINDOW_H * scale).round() as i32;
        let cx = (screen_w - px_w) / 2;
        let cy = (screen_h - px_h) / 2;
        let _ = SetWindowPos(hwnd, None, cx, cy, px_w, px_h, SWP_NOZORDER | SWP_NOACTIVATE);

        let mut init_state = DashboardState::default();
        if demo_mode {
            init_state.apply_demo();
        }
        let state = Arc::new(Mutex::new(init_state));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let quota_gen = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let hw_gen = Arc::new(std::sync::atomic::AtomicU64::new(1));

        apply_startup_registration(settings.start_with_windows);
        let tray = Some(TrayIcon::new(hwnd));

        let app = Box::new(AppWindow {
            hwnd,
            renderer,
            state: Arc::clone(&state),
            settings,
            tray,
            snapper: WindowSnapper::new(),
            active_tab_settings: false,
            settings_ui: SettingsUiState::default(),
            test_results: Arc::new(Mutex::new(Vec::new())),
            hover: TopHover::None,
            dragging_slider: false,
            title_collapsed: false,
            exit_requested: false,
            demo_mode,
            stop_flag: Arc::clone(&stop_flag),
            quota_generation: Arc::clone(&quota_gen),
            hw_generation: Arc::clone(&hw_gen),
        });

        app.repaint();
        let app_ptr = Box::into_raw(app);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize);

        let _ = ShowWindow(hwnd, SW_SHOW);

        if !demo_mode {
            let app_ref = &*app_ptr;
            spawn_hardware_loop(
                hwnd.0 as isize,
                Arc::clone(&app_ref.state),
                Arc::clone(&app_ref.stop_flag),
                Arc::clone(&app_ref.hw_generation),
                1,
                app_ref.settings.sample_seconds,
                app_ref.settings.network_adapter_id.clone(),
            );
            spawn_quota_loop(
                hwnd.0 as isize,
                Arc::clone(&app_ref.state),
                Arc::clone(&app_ref.stop_flag),
                Arc::clone(&app_ref.quota_generation),
                1,
                app_ref.settings.clone(),
            );
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn spawn_hardware_loop(
    hwnd_raw: isize,
    state: Arc<Mutex<DashboardState>>,
    stop: Arc<AtomicBool>,
    gen_arc: Arc<std::sync::atomic::AtomicU64>,
    my_gen: u64,
    interval_secs: i32,
    adapter_id: String,
) {
    let sleep_secs = interval_secs.clamp(1, 60) as u64;
    std::thread::spawn(move || {
        let mut sampler = SystemSampler::new(true);
        while !stop.load(Ordering::Relaxed) && gen_arc.load(Ordering::Relaxed) == my_gen {
            let snap = sampler.sample(&adapter_id);
            if let Ok(mut st) = state.lock() {
                st.apply_hardware(&snap);
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_STATE_UPDATED, WPARAM(0), LPARAM(0));
            }
            for _ in 0..(sleep_secs * 5) {
                if stop.load(Ordering::Relaxed) || gen_arc.load(Ordering::Relaxed) != my_gen {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

fn spawn_quota_loop(
    hwnd_raw: isize,
    state: Arc<Mutex<DashboardState>>,
    stop: Arc<AtomicBool>,
    gen_arc: Arc<std::sync::atomic::AtomicU64>,
    my_gen: u64,
    settings: AppSettings,
) {
    let sleep_mins = settings.quota_refresh_minutes.clamp(1, 60) as u64;
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) && gen_arc.load(Ordering::Relaxed) == my_gen {
            refresh_all_quotas(hwnd_raw, &state, &settings);
            let total_slices = sleep_mins * 60 * 2; // 500ms slices
            for _ in 0..total_slices {
                if stop.load(Ordering::Relaxed) || gen_arc.load(Ordering::Relaxed) != my_gen {
                    return;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    });
}

fn refresh_all_quotas(hwnd_raw: isize, state: &Arc<Mutex<DashboardState>>, settings: &AppSettings) {
    let notify = |h: isize| unsafe {
        let _ = PostMessageW(HWND(h as _), WM_STATE_UPDATED, WPARAM(0), LPARAM(0));
    };

    // Run only enabled read-only providers concurrently in short-lived scoped threads.
    // Disabled providers skip subprocess/network work completely (lower CPU & RAM).
    let mask = settings.quota_mask();
    std::thread::scope(|s| {
        if (mask & crate::settings::QUOTA_BIT_CODEX) != 0 {
            let st1 = Arc::clone(state);
            let codex_path = settings.codex_path.clone();
            s.spawn(move || {
                match codex::get_quota(&codex_path) {
                    Ok(r) => {
                        if let Ok(mut g) = st1.lock() {
                            g.apply_codex(&r);
                        }
                    }
                    Err(_) => {
                        if let Ok(mut g) = st1.lock() {
                            g.fail_codex();
                        }
                    }
                }
                notify(hwnd_raw);
            });
        }

        if (mask & crate::settings::QUOTA_BIT_ANTIGRAVITY) != 0 {
            let st2 = Arc::clone(state);
            let agy_path = settings.agy_path.clone();
            s.spawn(move || {
                let found = antigravity::find_agy_executable(&agy_path).is_some();
                if !found {
                    if let Ok(mut g) = st2.lock() {
                        g.fail_antigravity(false);
                    }
                } else {
                    match antigravity::get_quota(&agy_path) {
                        Ok(r) => {
                            if let Ok(mut g) = st2.lock() {
                                g.apply_antigravity(&r);
                            }
                        }
                        Err(_) => {
                            if let Ok(mut g) = st2.lock() {
                                g.fail_antigravity(true);
                            }
                        }
                    }
                }
                notify(hwnd_raw);
            });
        }

        if (mask & crate::settings::QUOTA_BIT_CLAUDE) != 0 {
            let st3 = Arc::clone(state);
            let cl_cfg = claude::resolve_config(settings, false);
            s.spawn(move || {
                if !cl_cfg.is_configured() {
                    if let Ok(mut g) = st3.lock() {
                        g.fail_claude(false);
                    }
                } else {
                    match claude::get_usage(&cl_cfg) {
                        Ok(r) => {
                            if let Ok(mut g) = st3.lock() {
                                g.apply_claude(&r);
                            }
                        }
                        Err(_) => {
                            if let Ok(mut g) = st3.lock() {
                                g.fail_claude(true);
                            }
                        }
                    }
                }
                notify(hwnd_raw);
            });
        }

        if (mask & crate::settings::QUOTA_BIT_DEEPSEEK) != 0 {
            let st4 = Arc::clone(state);
            let ds_key = settings.deep_seek_api_key.clone();
            s.spawn(move || {
                if ds_key.trim().is_empty() {
                    if let Ok(mut g) = st4.lock() {
                        g.fail_deepseek(false);
                    }
                } else {
                    match deepseek::get_balance(&ds_key) {
                        Ok(r) => {
                            if let Ok(mut g) = st4.lock() {
                                g.apply_deepseek(&r);
                            }
                        }
                        Err(_) => {
                            if let Ok(mut g) = st4.lock() {
                                g.fail_deepseek(true);
                            }
                        }
                    }
                }
                notify(hwnd_raw);
            });
        }

        if (mask & crate::settings::QUOTA_BIT_MINIMAX) != 0 {
            let st5 = Arc::clone(state);
            let mm_key = settings.mini_max_api_key.clone();
            let mm_url = settings.mini_max_query_url.clone();
            s.spawn(move || {
                if mm_key.trim().is_empty() {
                    if let Ok(mut g) = st5.lock() {
                        g.fail_minimax(false);
                    }
                } else {
                    match minimax::get_quota(&mm_key, &mm_url) {
                        Ok(r) => {
                            if let Ok(mut g) = st5.lock() {
                                g.apply_minimax(&r);
                            }
                        }
                        Err(_) => {
                            if let Ok(mut g) = st5.lock() {
                                g.fail_minimax(true);
                            }
                        }
                    }
                }
                notify(hwnd_raw);
            });
        }
    });
}

impl AppWindow {
    fn scale(&self) -> f32 {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as f32;
        dpi / 96.0
    }

    fn body_y(&self) -> f32 {
        if self.title_collapsed { 0.0 } else { TOPBAR_H }
    }

    fn repaint(&self) {
        let scale = self.scale();
        let opts = RenderOptions {
            style: self.settings.ui_theme,
            palette: self.settings.ui_palette,
            window_opacity: self.settings.window_opacity as f32,
            title_bar_collapsed: self.title_collapsed,
            always_on_top: self.settings.always_on_top,
            active_tab_settings: self.active_tab_settings,
            hover: self.hover,
            quota_mask: self.settings.quota_mask(),
        };
        let state_snapshot = match self.state.lock() {
            Ok(g) => g.clone(),
            Err(_) => return,
        };
        let sui = if self.active_tab_settings {
            Some(&self.settings_ui)
        } else {
            None
        };
        let Ok((w, h, pixels)) = self.renderer.render_to_bgra(&state_snapshot, sui, opts, scale) else {
            return;
        };
        unsafe {
            present_layered(self.hwnd, w as i32, h as i32, &pixels);
        }
    }

    fn spawn_provider_test(&self, target: TestTarget, work: impl FnOnce() -> (String, Tone) + Send + 'static) {
        let queue = Arc::clone(&self.test_results);
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let (msg, tone) = work();
            if let Ok(mut q) = queue.lock() {
                q.push((target, msg, tone));
            }
            unsafe {
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_TEST_DONE, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn handle_settings_button(&mut self, bid: ButtonId) {
        match bid {
            ButtonId::CodexAuto => {
                if let Some(p) = codex::find_codex_executable("") {
                    self.settings_ui.codex_path = p.to_string_lossy().into_owned();
                    self.settings_ui.footer_status = ("已自动定位 Codex".into(), Tone::Normal);
                } else {
                    self.settings_ui.footer_status = ("未自动检测到 Codex".into(), Tone::Warn);
                }
            }
            ButtonId::CodexBrowse => {
                if let Some(p) = browse_exe(self.hwnd, "选择 Codex 可执行文件") {
                    self.settings_ui.codex_path = p;
                }
            }
            ButtonId::DsClear => {
                self.settings_ui.ds_key_input.clear();
                self.settings_ui.clear_ds = true;
                self.settings_ui.ds_status = ("点击「保存并应用」后清除密钥".into(), Tone::Warn);
            }
            ButtonId::DsTest => {
                let key = if !self.settings_ui.ds_key_input.trim().is_empty() {
                    self.settings_ui.ds_key_input.trim().to_string()
                } else if self.settings_ui.clear_ds {
                    String::new()
                } else {
                    self.settings.deep_seek_api_key.clone()
                };
                if key.trim().is_empty() {
                    self.settings_ui.ds_status = ("请先粘贴 DeepSeek API Key".into(), Tone::Warn);
                    return;
                }
                self.settings_ui.ds_status = ("正在测试 DeepSeek 连接...".into(), Tone::Muted);
                self.spawn_provider_test(TestTarget::DeepSeek, move || match deepseek::get_balance(&key) {
                    Ok(r) => {
                        let sym = if r.currency.eq_ignore_ascii_case("USD") { "$" } else { "¥" };
                        (format!("连接正常 · 余额 {sym}{:.2}", r.total_balance), Tone::Normal)
                    }
                    Err(e) => (format!("测试失败 · {e}"), Tone::Alert),
                });
            }
            ButtonId::ClaudeAuto => {
                let cfg = claude::resolve_config(&AppSettings::default(), false);
                if let Some(ref u) = cfg.query_url {
                    self.settings_ui.claude_url = u.clone();
                }
                self.settings_ui.claude_key_input.clear();
                self.settings_ui.clear_claude = false;
                self.settings_ui.claude_status = if cfg.is_configured() {
                    (format!("已读取 · Key: {}", cfg.token_source), Tone::Normal)
                } else {
                    ("未检测到 Claude CLI 配置".into(), Tone::Warn)
                };
            }
            ButtonId::ClaudeClear => {
                self.settings_ui.claude_key_input.clear();
                self.settings_ui.clear_claude = true;
                self.settings_ui.claude_status = ("保存后恢复 Claude CLI 默认 Key".into(), Tone::Warn);
            }
            ButtonId::ClaudeTest => {
                let mut tmp = self.settings.clone();
                tmp.claude_query_url = self.settings_ui.claude_url.trim().to_string();
                if !self.settings_ui.claude_key_input.trim().is_empty() {
                    tmp.claude_api_key = self.settings_ui.claude_key_input.trim().to_string();
                } else if self.settings_ui.clear_claude {
                    tmp.claude_api_key.clear();
                }
                let cfg = claude::resolve_config(&tmp, false);
                if !cfg.is_configured() {
                    self.settings_ui.claude_status = ("未配置查询地址或 Key".into(), Tone::Warn);
                    return;
                }
                self.settings_ui.claude_status = ("正在测试 Claude 供应商...".into(), Tone::Muted);
                self.spawn_provider_test(TestTarget::Claude, move || match claude::get_usage(&cfg) {
                    Ok(r) => {
                        let sym = if r.currency.eq_ignore_ascii_case("CNY") { "¥" } else { "$" };
                        (format!("连接正常 · 余额 {sym}{:.2}", r.balance), Tone::Normal)
                    }
                    Err(e) => (format!("测试失败 · {e}"), Tone::Alert),
                });
            }
            ButtonId::AgyAuto => {
                if let Some(p) = antigravity::find_agy_executable("") {
                    self.settings_ui.agy_path = p.to_string_lossy().into_owned();
                    self.settings_ui.agy_status = ("已自动定位 agy CLI".into(), Tone::Normal);
                } else {
                    self.settings_ui.agy_status = ("未检测到 agy CLI".into(), Tone::Warn);
                }
            }
            ButtonId::AgyBrowse => {
                if let Some(p) = browse_exe(self.hwnd, "选择 agy 可执行文件") {
                    self.settings_ui.agy_path = p;
                }
            }
            ButtonId::AgyTest => {
                let path = self.settings_ui.agy_path.trim().to_string();
                self.settings_ui.agy_status = ("正在调用 agy /usage...".into(), Tone::Muted);
                self.spawn_provider_test(TestTarget::Agy, move || match antigravity::get_quota(&path) {
                    Ok(r) => {
                        let summary: Vec<String> = r
                            .groups
                            .iter()
                            .take(2)
                            .map(|g| {
                                let p = g
                                    .five_hour
                                    .as_ref()
                                    .map(|w| format!("{}%", w.remaining_percent))
                                    .unwrap_or_else(|| "—".into());
                                format!("{} {p}", g.short_name)
                            })
                            .collect();
                        let text = if summary.is_empty() {
                            "连接正常".into()
                        } else {
                            format!("正常 · {}", summary.join(" / "))
                        };
                        (text, Tone::Normal)
                    }
                    Err(e) => (format!("测试失败 · {e}"), Tone::Alert),
                });
            }
            ButtonId::MmClear => {
                self.settings_ui.mm_key_input.clear();
                self.settings_ui.clear_mm = true;
                self.settings_ui.mm_status = ("点击「保存并应用」后清除密钥".into(), Tone::Warn);
            }
            ButtonId::MmTest => {
                let key = if !self.settings_ui.mm_key_input.trim().is_empty() {
                    self.settings_ui.mm_key_input.trim().to_string()
                } else if self.settings_ui.clear_mm {
                    String::new()
                } else {
                    self.settings.mini_max_api_key.clone()
                };
                if key.trim().is_empty() {
                    self.settings_ui.mm_status = ("请先粘贴 MiniMax M Plan Key".into(), Tone::Warn);
                    return;
                }
                let url = self.settings_ui.mm_url.trim().to_string();
                self.settings_ui.mm_status = ("正在测试 MiniMax 接口...".into(), Tone::Muted);
                self.spawn_provider_test(TestTarget::MiniMax, move || match minimax::get_quota(&key, &url) {
                    Ok(r) => {
                        let p5 = r
                            .five_hour
                            .as_ref()
                            .map(|w| format!("5h {}%", w.remaining_percent))
                            .unwrap_or_else(|| "5h —".into());
                        let p7 = r
                            .weekly
                            .as_ref()
                            .map(|w| format!("周 {}%", w.remaining_percent))
                            .unwrap_or_else(|| "周 —".into());
                        (format!("连接正常 · {p5} / {p7}"), Tone::Normal)
                    }
                    Err(e) => (format!("测试失败 · {e}"), Tone::Alert),
                });
            }
            ButtonId::Save => {
                if self.demo_mode {
                    self.settings.ui_theme = self.settings_ui.style_index as i32;
                    self.settings.ui_palette = self.settings_ui.palette_index as i32;
                    self.settings.always_on_top = self.settings_ui.always_on_top;
                    self.settings.hide_title_bar_on_deactivation = self.settings_ui.hide_title_bar;
                    self.settings.window_snap_enabled = self.settings_ui.window_snap;
                    self.settings.show_codex = self.settings_ui.show_codex;
                    self.settings.show_antigravity = self.settings_ui.show_antigravity;
                    self.settings.show_claude = self.settings_ui.show_claude;
                    self.settings.show_deepseek = self.settings_ui.show_deepseek;
                    self.settings.show_minimax = self.settings_ui.show_minimax;
                    self.settings.ensure_at_least_one_quota();
                    self.settings_ui.footer_status = ("演示模式已应用（未写盘）".into(), Tone::Normal);
                    return;
                }
                match self.settings_ui.save_into(&mut self.settings) {
                    Ok(()) => self.reload_after_settings_saved(),
                    Err(e) => {
                        self.settings_ui.footer_status = (format!("保存失败 · {e}"), Tone::Alert);
                    }
                }
            }
        }
    }

    fn hit_test_dip(&self, dip_x: f32, dip_y: f32) -> HitRegion {
        if self.title_collapsed || dip_y >= TOPBAR_H {
            return HitRegion::Body;
        }
        if (60.0..=98.0).contains(&dip_x) {
            return HitRegion::TabMonitor;
        }
        if (100.0..=134.0).contains(&dip_x) {
            return HitRegion::TabSettings;
        }
        if (238.0..=294.0).contains(&dip_x) && (6.0..=24.0).contains(&dip_y) {
            return HitRegion::Slider;
        }
        if (299.0..=317.0).contains(&dip_x) && (6.0..=24.0).contains(&dip_y) {
            return HitRegion::Pin;
        }
        if (318.0..=336.0).contains(&dip_x) && (6.0..=24.0).contains(&dip_y) {
            return HitRegion::Minimize;
        }
        if (337.0..=355.0).contains(&dip_x) && (6.0..=24.0).contains(&dip_y) {
            return HitRegion::Close;
        }
        HitRegion::DragCaption
    }

    fn update_slider_from_dip(&mut self, dip_x: f32) {
        let frac = ((dip_x - 240.0) / 52.0).clamp(0.0, 1.0);
        let opacity = (0.35 + frac * 0.65).clamp(0.35, 1.0);
        self.settings.window_opacity = opacity as f64;
        self.repaint();
    }

    fn collapse_title_bar(&mut self, collapse: bool) {
        if self.title_collapsed == collapse {
            return;
        }
        if collapse && !self.settings.hide_title_bar_on_deactivation {
            return;
        }
        let scale = self.scale();
        let bar_px = (TOPBAR_H * scale).round() as i32;
        let mut r = RECT::default();
        unsafe {
            if GetWindowRect(self.hwnd, &mut r).is_err() {
                return;
            }
            self.title_collapsed = collapse;
            let (new_y, new_h) = if collapse {
                (r.top + bar_px, (WINDOW_H * scale).round() as i32 - bar_px)
            } else {
                (r.top - bar_px, (WINDOW_H * scale).round() as i32)
            };
            let _ = SetWindowPos(
                self.hwnd,
                None,
                r.left,
                new_y,
                r.right - r.left,
                new_h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.repaint();
    }

    fn hide_to_tray(&mut self) {
        if !self.settings.load_failed {
            let _ = save_settings(&mut self.settings, None, None, None);
        }
        let added = self.tray.as_mut().map(|t| t.try_add()).unwrap_or(false);
        unsafe {
            if !added {
                SendMessageW(self.hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
                return;
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        if let Some(t) = self.tray.as_mut() {
            t.show_balloon_once();
        }
    }

    fn restore_from_tray(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
            let z = if self.settings.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(self.hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
        self.repaint();
    }

    fn reload_after_settings_saved(&mut self) {
        let mut fresh = load_settings();
        fresh.window_opacity = self.settings.window_opacity;
        self.settings = fresh;
        apply_startup_registration(self.settings.start_with_windows);
        unsafe {
            let z = if self.settings.always_on_top {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(self.hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.repaint();
        if !self.demo_mode {
            let hgen = self.hw_generation.fetch_add(1, Ordering::Relaxed) + 1;
            spawn_hardware_loop(
                self.hwnd.0 as isize,
                Arc::clone(&self.state),
                Arc::clone(&self.stop_flag),
                Arc::clone(&self.hw_generation),
                hgen,
                self.settings.sample_seconds,
                self.settings.network_adapter_id.clone(),
            );
            let qgen = self.quota_generation.fetch_add(1, Ordering::Relaxed) + 1;
            spawn_quota_loop(
                self.hwnd.0 as isize,
                Arc::clone(&self.state),
                Arc::clone(&self.stop_flag),
                Arc::clone(&self.quota_generation),
                qgen,
                self.settings.clone(),
            );
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitRegion {
    Body,
    DragCaption,
    TabMonitor,
    TabSettings,
    Slider,
    Pin,
    Minimize,
    Close,
}

unsafe fn present_layered(hwnd: HWND, w: i32, h: i32, bgra: &[u8]) {
    let mem_dc = CreateCompatibleDC(None);
    if mem_dc.is_invalid() {
        return;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr = std::ptr::null_mut();
    let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) else {
        let _ = DeleteDC(mem_dc);
        return;
    };
    if !bits_ptr.is_null() {
        let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (w * h * 4) as usize);
        let n = dst.len().min(bgra.len());
        dst[..n].copy_from_slice(&bgra[..n]);
    }
    let old = SelectObject(mem_dc, hbmp);
    let src_pt = POINT { x: 0, y: 0 };
    let size = SIZE { cx: w, cy: h };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        None,
        None,
        Some(&size),
        mem_dc,
        Some(&src_pt),
        windows::Win32::Foundation::COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
    SelectObject(mem_dc, old);
    let _ = DeleteObject(hbmp);
    let _ = DeleteDC(mem_dc);
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppWindow;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &mut *ptr;

    match msg {
        WM_STATE_UPDATED => {
            app.repaint();
            return LRESULT(0);
        }
        WM_TEST_DONE => {
            let items: Vec<_> = if let Ok(mut q) = app.test_results.lock() {
                q.drain(..).collect()
            } else {
                Vec::new()
            };
            for (target, msg, tone) in items {
                match target {
                    TestTarget::DeepSeek => app.settings_ui.ds_status = (msg, tone),
                    TestTarget::Claude => app.settings_ui.claude_status = (msg, tone),
                    TestTarget::Agy => app.settings_ui.agy_status = (msg, tone),
                    TestTarget::MiniMax => app.settings_ui.mm_status = (msg, tone),
                }
            }
            if app.active_tab_settings {
                app.repaint();
            }
            return LRESULT(0);
        }
        WM_TRAY_CALLBACK => {
            if let Some(cmd) = app.tray.as_ref().and_then(|t| t.handle_callback(lparam.0)) {
                if cmd == CMD_OPEN {
                    app.restore_from_tray();
                } else if cmd == CMD_EXIT {
                    app.exit_requested = true;
                    if let Some(t) = app.tray.as_mut() {
                        t.remove();
                    }
                    let _ = DestroyWindow(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_MOVING => {
            if app.settings.window_snap_enabled && lparam.0 != 0 {
                let rect = &mut *(lparam.0 as *mut RECT);
                app.snapper.apply_snap(hwnd, rect);
                return LRESULT(1);
            }
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            if state == WA_INACTIVE {
                if !app.active_tab_settings {
                    app.collapse_title_bar(true);
                }
            } else {
                app.collapse_title_bar(false);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            if app.active_tab_settings {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
                let by = app.body_y();
                app.settings_ui.scroll_by(-(delta / 120.0) * 34.0, by);
                app.repaint();
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            if app.active_tab_settings {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if app.settings_ui.handle_char(ch) {
                        app.repaint();
                        return LRESULT(0);
                    }
                }
            }
        }
        WM_DPICHANGED => {
            if lparam.0 != 0 {
                let suggested = *(lparam.0 as *const RECT);
                let scale = app.scale();
                let w = (WINDOW_W * scale).round() as i32;
                let h = ((if app.title_collapsed { WINDOW_H - TOPBAR_H } else { WINDOW_H }) * scale).round() as i32;
                let _ = SetWindowPos(hwnd, None, suggested.left, suggested.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                app.repaint();
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let sx = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
            let scale = app.scale();
            let dx = sx / scale;
            let dy = sy / scale;

            if app.dragging_slider {
                app.update_slider_from_dip(dx);
                return LRESULT(0);
            }
            if app.active_tab_settings && app.settings_ui.dragging_scroll {
                let by = app.body_y();
                let lay = app.settings_ui.build_layout(by);
                if let Some(th) = lay.scroll_thumb {
                    let th_h = th.bottom - th.top;
                    let tr_h = (lay.scroll_track.bottom - lay.scroll_track.top - th_h).max(1.0);
                    let top_target = dy - app.settings_ui.drag_scroll_offset;
                    let frac = ((top_target - lay.scroll_track.top) / tr_h).clamp(0.0, 1.0);
                    let max_s = app.settings_ui.max_scroll(by);
                    app.settings_ui.scroll_y = frac * max_s;
                    app.repaint();
                }
                return LRESULT(0);
            }

            let new_hover = match app.hit_test_dip(dx, dy) {
                HitRegion::TabMonitor => TopHover::TabMonitor,
                HitRegion::TabSettings => TopHover::TabSettings,
                HitRegion::Pin => TopHover::Pin,
                HitRegion::Minimize => TopHover::Minimize,
                HitRegion::Close => TopHover::Close,
                _ => TopHover::None,
            };
            let mut dirty = false;
            if new_hover != app.hover {
                app.hover = new_hover;
                dirty = true;
            }
            if app.active_tab_settings {
                let by = app.body_y();
                let sh = if dy >= by {
                    app.settings_ui.hit_test(dx, dy, by)
                } else {
                    SettingsHit::None
                };
                if sh != app.settings_ui.hover {
                    app.settings_ui.hover = sh;
                    dirty = true;
                }
            }
            if dirty {
                app.repaint();
            }
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            let mut dirty = false;
            if app.hover != TopHover::None {
                app.hover = TopHover::None;
                dirty = true;
            }
            if app.settings_ui.hover != SettingsHit::None {
                app.settings_ui.hover = SettingsHit::None;
                dirty = true;
            }
            if dirty {
                app.repaint();
            }
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let cursor_id = if app.hover != TopHover::None || app.dragging_slider || app.settings_ui.dragging_scroll {
                IDC_HAND
            } else if app.active_tab_settings {
                match app.settings_ui.hover {
                    SettingsHit::Field(_) => IDC_IBEAM,
                    SettingsHit::None => IDC_ARROW,
                    _ => IDC_HAND,
                }
            } else {
                IDC_ARROW
            };
            if let Ok(cur) = LoadCursorW(None, cursor_id) {
                windows::Win32::UI::WindowsAndMessaging::SetCursor(cur);
            }
            return LRESULT(1);
        }
        WM_LBUTTONDOWN => {
            let sx = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
            let scale = app.scale();
            let dx = sx / scale;
            let dy = sy / scale;

            match app.hit_test_dip(dx, dy) {
                HitRegion::DragCaption => {
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
                }
                HitRegion::Slider => {
                    app.dragging_slider = true;
                    SetCapture(hwnd);
                    app.update_slider_from_dip(dx);
                }
                HitRegion::TabMonitor => {
                    if app.active_tab_settings {
                        app.active_tab_settings = false;
                        app.settings_ui.focused_field = None;
                        app.settings_ui.open_combo = None;
                        app.settings_ui.hover = SettingsHit::None;
                        app.repaint();
                    }
                }
                HitRegion::TabSettings => {
                    if !app.active_tab_settings {
                        app.active_tab_settings = true;
                        if app.demo_mode {
                            app.settings_ui.load_demo();
                            app.settings_ui.style_index = app.settings.ui_theme.clamp(0, 1) as usize;
                            app.settings_ui.palette_index = app.settings.ui_palette.clamp(0, 2) as usize;
                        } else {
                            app.settings_ui.load_from(&app.settings);
                        }
                        app.repaint();
                    }
                }
                HitRegion::Pin => {
                    app.settings.always_on_top = !app.settings.always_on_top;
                    app.settings_ui.always_on_top = app.settings.always_on_top;
                    let z = if app.settings.always_on_top {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    };
                    let _ = SetWindowPos(hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                    if !app.settings.load_failed && !app.demo_mode {
                        let _ = save_settings(&mut app.settings, None, None, None);
                    }
                    app.repaint();
                }
                HitRegion::Minimize => {
                    SendMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
                }
                HitRegion::Close => {
                    app.hide_to_tray();
                }
                HitRegion::Body => {
                    if app.active_tab_settings {
                        let by = app.body_y();
                        let hit = app.settings_ui.hit_test(dx, dy, by);
                        match hit {
                            SettingsHit::PopupItem(cid, idx) => {
                                app.settings_ui.set_combo_selected(cid, idx);
                                app.settings_ui.open_combo = None;
                                if cid == ComboId::Palette {
                                    app.settings.ui_palette = idx as i32;
                                } else if cid == ComboId::Style {
                                    app.settings.ui_theme = idx as i32;
                                }
                            }
                            SettingsHit::Combo(cid) => {
                                app.settings_ui.focused_field = None;
                                app.settings_ui.open_combo = if app.settings_ui.open_combo == Some(cid) {
                                    None
                                } else {
                                    Some(cid)
                                };
                            }
                            SettingsHit::Toggle(tid) => {
                                app.settings_ui.focused_field = None;
                                app.settings_ui.open_combo = None;
                                match tid {
                                    ToggleId::ShowCodex
                                    | ToggleId::ShowDeepSeek
                                    | ToggleId::ShowClaude
                                    | ToggleId::ShowAntigravity
                                    | ToggleId::ShowMiniMax => {
                                        app.settings_ui.toggle_quota(tid);
                                    }
                                    ToggleId::AlwaysOnTop => {
                                        app.settings_ui.always_on_top = !app.settings_ui.always_on_top;
                                    }
                                    ToggleId::StartWithWindows => {
                                        app.settings_ui.start_with_windows = !app.settings_ui.start_with_windows;
                                    }
                                    ToggleId::HideTitleBar => {
                                        app.settings_ui.hide_title_bar = !app.settings_ui.hide_title_bar;
                                    }
                                    ToggleId::WindowSnap => {
                                        app.settings_ui.window_snap = !app.settings_ui.window_snap;
                                    }
                                }
                            }
                            SettingsHit::Field(fid) => {
                                app.settings_ui.open_combo = None;
                                app.settings_ui.focused_field = Some(fid);
                            }
                            SettingsHit::Button(bid) => {
                                app.settings_ui.open_combo = None;
                                app.handle_settings_button(bid);
                            }
                            SettingsHit::ScrollThumb => {
                                app.settings_ui.open_combo = None;
                                let lay = app.settings_ui.build_layout(by);
                                if let Some(th) = lay.scroll_thumb {
                                    app.settings_ui.dragging_scroll = true;
                                    app.settings_ui.drag_scroll_offset = dy - th.top;
                                    SetCapture(hwnd);
                                }
                            }
                            SettingsHit::ScrollTrack => {
                                app.settings_ui.open_combo = None;
                                let lay = app.settings_ui.build_layout(by);
                                let tr_h = (lay.scroll_track.bottom - lay.scroll_track.top).max(1.0);
                                let frac = ((dy - lay.scroll_track.top) / tr_h).clamp(0.0, 1.0);
                                let max_s = app.settings_ui.max_scroll(by);
                                app.settings_ui.scroll_y = frac * max_s;
                            }
                            SettingsHit::None => {
                                app.settings_ui.focused_field = None;
                                app.settings_ui.open_combo = None;
                            }
                        }
                        app.repaint();
                    }
                }
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if app.dragging_slider {
                app.dragging_slider = false;
                let _ = ReleaseCapture();
                if !app.settings.load_failed && !app.demo_mode {
                    let _ = save_settings(&mut app.settings, None, None, None);
                }
            }
            if app.settings_ui.dragging_scroll {
                app.settings_ui.dragging_scroll = false;
                let _ = ReleaseCapture();
                app.repaint();
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            let tray_ok = app.tray.as_ref().map(|t| t.is_added()).unwrap_or(false);
            if !app.exit_requested && tray_ok {
                app.hide_to_tray();
                return LRESULT(0);
            }
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            app.stop_flag.store(true, Ordering::Release);
            if !app.settings.load_failed {
                let _ = save_settings(&mut app.settings, None, None, None);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(ptr);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
