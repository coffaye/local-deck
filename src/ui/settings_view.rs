use crate::hardware::{get_network_adapters, NetworkAdapterInfo};
use crate::quota::{antigravity, claude, codex, minimax};
use crate::settings::{save_settings, AppSettings};
use crate::ui::state::Tone;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OPENFILENAMEW};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldId {
    CodexPath,
    DeepSeekKey,
    ClaudeUrl,
    ClaudeKey,
    AgyPath,
    MiniMaxUrl,
    MiniMaxKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonId {
    CodexAuto,
    CodexBrowse,
    DsTest,
    DsClear,
    ClaudeAuto,
    ClaudeTest,
    ClaudeClear,
    AgyAuto,
    AgyBrowse,
    AgyTest,
    MmTest,
    MmClear,
    Save,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboId {
    Network,
    QuotaRefresh,
    HardwareRefresh,
    Style,
    Palette,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleId {
    ShowCodex,
    ShowDeepSeek,
    ShowClaude,
    ShowAntigravity,
    ShowMiniMax,
    AlwaysOnTop,
    StartWithWindows,
    HideTitleBar,
    WindowSnap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsHit {
    None,
    Field(FieldId),
    Button(ButtonId),
    Combo(ComboId),
    PopupItem(ComboId, usize),
    Toggle(ToggleId),
    ScrollThumb,
    ScrollTrack,
}

#[derive(Debug, Clone)]
pub struct SettingsUiState {
    pub codex_path: String,
    pub ds_key_input: String,
    pub claude_url: String,
    pub claude_key_input: String,
    pub agy_path: String,
    pub mm_url: String,
    pub mm_key_input: String,

    pub clear_ds: bool,
    pub clear_claude: bool,
    pub clear_mm: bool,

    pub ds_status: (String, Tone),
    pub claude_status: (String, Tone),
    pub agy_status: (String, Tone),
    pub mm_status: (String, Tone),
    pub footer_status: (String, Tone),

    pub adapters: Vec<NetworkAdapterInfo>,
    pub net_index: usize,
    pub quota_index: usize,
    pub hw_index: usize,
    pub style_index: usize,
    pub palette_index: usize,

    pub always_on_top: bool,
    pub start_with_windows: bool,
    pub hide_title_bar: bool,
    pub window_snap: bool,

    pub show_codex: bool,
    pub show_antigravity: bool,
    pub show_claude: bool,
    pub show_deepseek: bool,
    pub show_minimax: bool,

    pub scroll_y: f32,
    pub focused_field: Option<FieldId>,
    pub open_combo: Option<ComboId>,
    pub hover: SettingsHit,
    pub dragging_scroll: bool,
    pub drag_scroll_offset: f32,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            codex_path: String::new(),
            ds_key_input: String::new(),
            claude_url: String::new(),
            claude_key_input: String::new(),
            agy_path: String::new(),
            mm_url: String::new(),
            mm_key_input: String::new(),
            clear_ds: false,
            clear_claude: false,
            clear_mm: false,
            ds_status: ("尚未配置".into(), Tone::Muted),
            claude_status: ("未配置".into(), Tone::Muted),
            agy_status: ("未检测到 agy CLI".into(), Tone::Muted),
            mm_status: ("尚未配置".into(), Tone::Muted),
            footer_status: (String::new(), Tone::Normal),
            adapters: Vec::new(),
            net_index: 0,
            quota_index: 1,
            hw_index: 1,
            style_index: 0,
            palette_index: 0,
            always_on_top: false,
            start_with_windows: false,
            hide_title_bar: false,
            window_snap: true,
            show_codex: true,
            show_antigravity: true,
            show_claude: true,
            show_deepseek: true,
            show_minimax: true,
            scroll_y: 0.0,
            focused_field: None,
            open_combo: None,
            hover: SettingsHit::None,
            dragging_scroll: false,
            drag_scroll_offset: 0.0,
        }
    }
}

pub struct SettingsLayout {
    pub viewport: D2D_RECT_F,
    pub footer: D2D_RECT_F,
    pub content_h: f32,
    pub cards: [D2D_RECT_F; 3],
    pub labels: Vec<(String, D2D_RECT_F, bool)>,
    pub statuses: Vec<(String, Tone, D2D_RECT_F)>,
    pub fields: Vec<(FieldId, D2D_RECT_F, bool, bool)>, // (id, rect, is_password, is_readonly)
    pub buttons: Vec<(ButtonId, &'static str, D2D_RECT_F, bool)>, // (id, text, rect, is_primary)
    pub combos: Vec<(ComboId, String, D2D_RECT_F)>,
    pub toggles: Vec<(ToggleId, &'static str, D2D_RECT_F, D2D_RECT_F, bool)>, // (id, label, label_rect, pill_rect, checked)
    pub scroll_track: D2D_RECT_F,
    pub scroll_thumb: Option<D2D_RECT_F>,
    pub popup_rect: Option<D2D_RECT_F>,
    pub popup_items: Vec<(ComboId, usize, String, D2D_RECT_F)>,
}

impl SettingsUiState {
    pub fn load_from(&mut self, settings: &AppSettings) {
        self.codex_path = if settings.codex_path.trim().is_empty() {
            codex::find_codex_executable("")
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            settings.codex_path.clone()
        };

        self.ds_key_input.clear();
        self.clear_ds = false;
        self.ds_status = if settings.deepseek_configured() {
            if settings.api_key_came_from_environment {
                ("环境变量密钥 · 仅本次运行".into(), Tone::Normal)
            } else {
                ("密钥已保存 · 留空不修改".into(), Tone::Normal)
            }
        } else {
            ("尚未配置".into(), Tone::Muted)
        };

        let cl_cfg = claude::resolve_config(settings, false);
        self.claude_url = if settings.claude_query_url.trim().is_empty() {
            cl_cfg.query_url.clone().unwrap_or_default()
        } else {
            settings.claude_query_url.clone()
        };
        self.claude_key_input.clear();
        self.clear_claude = false;
        self.claude_status = if cl_cfg.is_configured() {
            (format!("已就绪 · Key: {}", cl_cfg.token_source), Tone::Normal)
        } else {
            (format!("未配置 · {}", cl_cfg.token_source), Tone::Muted)
        };

        self.agy_path = if settings.agy_path.trim().is_empty() {
            antigravity::find_agy_executable("")
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            settings.agy_path.clone()
        };
        self.agy_status = if antigravity::find_agy_executable(&self.agy_path).is_some() {
            ("已就绪 · 只读 agy /usage".into(), Tone::Normal)
        } else {
            ("未检测到 agy CLI".into(), Tone::Muted)
        };

        self.mm_url = if settings.mini_max_query_url.trim().is_empty() {
            minimax::DEFAULT_QUERY_URL.into()
        } else {
            settings.mini_max_query_url.clone()
        };
        self.mm_key_input.clear();
        self.clear_mm = false;
        self.mm_status = if settings.minimax_configured() {
            ("密钥已保存 · 留空不修改".into(), Tone::Normal)
        } else {
            ("尚未配置 · 需 M Plan 订阅 Key".into(), Tone::Muted)
        };

        self.adapters = get_network_adapters();
        self.net_index = 0;
        if !settings.network_adapter_id.trim().is_empty() {
            if let Some(pos) = self
                .adapters
                .iter()
                .position(|a| a.id.eq_ignore_ascii_case(settings.network_adapter_id.trim()))
            {
                self.net_index = pos + 1;
            }
        }
        self.quota_index = match settings.quota_refresh_minutes {
            1 => 0,
            5 => 1,
            15 => 2,
            30 => 3,
            _ => 1,
        };
        self.hw_index = match settings.sample_seconds {
            1 => 0,
            2 => 1,
            5 => 2,
            10 => 3,
            _ => 1,
        };
        self.style_index = settings.ui_theme.clamp(0, 1) as usize;
        self.palette_index = settings.ui_palette.clamp(0, 2) as usize;
        self.always_on_top = settings.always_on_top;
        self.start_with_windows = settings.start_with_windows;
        self.hide_title_bar = settings.hide_title_bar_on_deactivation;
        self.window_snap = settings.window_snap_enabled;
        self.show_codex = settings.show_codex;
        self.show_antigravity = settings.show_antigravity;
        self.show_claude = settings.show_claude;
        self.show_deepseek = settings.show_deepseek;
        self.show_minimax = settings.show_minimax;
        if self.enabled_quota_count() == 0 {
            self.show_codex = true;
        }
        self.footer_status = (String::new(), Tone::Normal);
        self.focused_field = None;
        self.open_combo = None;
        self.scroll_y = 0.0;
    }

    pub fn load_demo(&mut self) {
        self.codex_path = r"C:\Users\demo\.codex\.sandbox-bin\codex.exe".into();
        self.ds_status = ("密钥已保存 · 留空不修改".into(), Tone::Normal);
        self.claude_url = "https://api.aijws.com/v1/usage".into();
        self.claude_status = ("已就绪 · Key: Claude CLI".into(), Tone::Normal);
        self.agy_path = r"C:\Users\demo\AppData\Local\agy\bin\agy.exe".into();
        self.agy_status = ("已就绪 · 只读 agy /usage".into(), Tone::Normal);
        self.mm_url = minimax::DEFAULT_QUERY_URL.into();
        self.mm_status = ("密钥已保存 · 留空不修改".into(), Tone::Normal);
        self.adapters = vec![];
        self.net_index = 0;
        self.quota_index = 1;
        self.hw_index = 1;
        self.style_index = 0;
        self.palette_index = 0;
        self.always_on_top = true;
        self.start_with_windows = false;
        self.hide_title_bar = false;
        self.window_snap = true;
        self.show_codex = true;
        self.show_antigravity = true;
        self.show_claude = true;
        self.show_deepseek = true;
        self.show_minimax = true;
        self.scroll_y = 0.0;
        self.focused_field = None;
        self.open_combo = None;
    }

    pub fn enabled_quota_count(&self) -> usize {
        usize::from(self.show_codex)
            + usize::from(self.show_antigravity)
            + usize::from(self.show_claude)
            + usize::from(self.show_deepseek)
            + usize::from(self.show_minimax)
    }

    pub fn toggle_quota(&mut self, tid: ToggleId) -> bool {
        let count = self.enabled_quota_count();
        let cur = match tid {
            ToggleId::ShowCodex => &mut self.show_codex,
            ToggleId::ShowDeepSeek => &mut self.show_deepseek,
            ToggleId::ShowClaude => &mut self.show_claude,
            ToggleId::ShowAntigravity => &mut self.show_antigravity,
            ToggleId::ShowMiniMax => &mut self.show_minimax,
            _ => return false,
        };
        if *cur && count <= 1 {
            self.footer_status = ("至少保留 1 项额度显示".into(), Tone::Warn);
            return false;
        }
        *cur = !*cur;
        let new_count = self.enabled_quota_count();
        self.footer_status = (
            format!("已选 {new_count}/5 项显示 · 保存生效"),
            Tone::Muted,
        );
        true
    }

    pub fn field_text(&self, id: FieldId) -> &str {
        match id {
            FieldId::CodexPath => &self.codex_path,
            FieldId::DeepSeekKey => &self.ds_key_input,
            FieldId::ClaudeUrl => &self.claude_url,
            FieldId::ClaudeKey => &self.claude_key_input,
            FieldId::AgyPath => &self.agy_path,
            FieldId::MiniMaxUrl => &self.mm_url,
            FieldId::MiniMaxKey => &self.mm_key_input,
        }
    }

    pub fn field_text_mut(&mut self, id: FieldId) -> &mut String {
        match id {
            FieldId::CodexPath => &mut self.codex_path,
            FieldId::DeepSeekKey => &mut self.ds_key_input,
            FieldId::ClaudeUrl => &mut self.claude_url,
            FieldId::ClaudeKey => &mut self.claude_key_input,
            FieldId::AgyPath => &mut self.agy_path,
            FieldId::MiniMaxUrl => &mut self.mm_url,
            FieldId::MiniMaxKey => &mut self.mm_key_input,
        }
    }

    pub fn combo_options(&self, id: ComboId) -> Vec<String> {
        match id {
            ComboId::Network => {
                let mut v = vec!["自动选择".to_string()];
                for a in &self.adapters {
                    let suf = if a.is_connected { "" } else { " · 未连接" };
                    v.push(format!("{} · {}{}", a.name, a.type_label, suf));
                }
                v
            }
            ComboId::QuotaRefresh => vec!["1 分钟".into(), "5 分钟".into(), "15 分钟".into(), "30 分钟".into()],
            ComboId::HardwareRefresh => vec!["1 秒".into(), "2 秒".into(), "5 秒".into(), "10 秒".into()],
            ComboId::Style => vec!["性能优先".into(), "额度优先".into()],
            ComboId::Palette => vec!["赛博朋克".into(), "极简浅色".into(), "琥珀终端".into()],
        }
    }

    pub fn combo_selected(&self, id: ComboId) -> usize {
        match id {
            ComboId::Network => self.net_index,
            ComboId::QuotaRefresh => self.quota_index,
            ComboId::HardwareRefresh => self.hw_index,
            ComboId::Style => self.style_index,
            ComboId::Palette => self.palette_index,
        }
    }

    pub fn set_combo_selected(&mut self, id: ComboId, idx: usize) {
        match id {
            ComboId::Network => self.net_index = idx,
            ComboId::QuotaRefresh => self.quota_index = idx,
            ComboId::HardwareRefresh => self.hw_index = idx,
            ComboId::Style => self.style_index = idx.min(1),
            ComboId::Palette => self.palette_index = idx.min(2),
        }
    }

    pub fn build_layout(&self, body_y: f32) -> SettingsLayout {
        // Matches 1.10.0 MainWindow.xaml SettingsPage geometry inside 360x360!
        let vp_left = 8.0;
        let vp_top = body_y + 4.0;
        let sb_x = 346.0;
        let vp_right = sb_x - 4.0; // 342
        let footer_h = 34.0;
        let vp_bottom = body_y + 324.0 - footer_h; // ~320 when body_y=30
        let vp_h = (vp_bottom - vp_top).max(120.0);

        let viewport = D2D_RECT_F {
            left: vp_left,
            top: vp_top,
            right: vp_right,
            bottom: vp_bottom,
        };
        let footer = D2D_RECT_F {
            left: vp_left,
            top: vp_bottom + 4.0,
            right: 352.0,
            bottom: body_y + 324.0,
        };

        let card_x = vp_left;
        let card_w = vp_right - vp_left; // 334 DIP
        let pad = 8.0;
        let ix = card_x + pad;
        let iw = card_w - pad * 2.0; // 318 DIP

        let mut labels = Vec::new();
        let mut statuses = Vec::new();
        let mut fields = Vec::new();
        let mut buttons = Vec::new();
        let mut combos = Vec::new();
        let mut toggles = Vec::new();

        // Content coordinates relative to (vp_top - scroll_y)
        let mut cy = 0.0f32;
        let s = self.scroll_y;
        let r = |x: f32, y: f32, w: f32, h: f32| D2D_RECT_F {
            left: x,
            top: vp_top + y - s,
            right: x + w,
            bottom: vp_top + y + h - s,
        };

        // ── CARD 1: 数据源 ──
        let c1_top = cy;
        cy += 6.0;
        labels.push(("数据源".into(), r(ix, cy, 48.0, 14.0), true));
        statuses.push((
            format!("检测台显示 {}/5 · 至少选 1 项", self.enabled_quota_count()),
            Tone::Muted,
            r(ix + 50.0, cy + 1.0, iw - 50.0, 13.0),
        ));
        cy += 19.0;

        // Helper for provider row header + right-aligned show/hide switch
        let sw_lbl_x = ix + iw - 52.0;
        let sw_pill_x = ix + iw - 26.0;

        // Codex 路径
        labels.push(("Codex 路径".into(), r(ix, cy, iw - 56.0, 14.0), false));
        toggles.push((
            ToggleId::ShowCodex,
            if self.show_codex { "显示" } else { "隐藏" },
            r(sw_lbl_x, cy, 24.0, 14.0),
            r(sw_pill_x, cy, 26.0, 14.0),
            self.show_codex,
        ));
        cy += 16.0;
        fields.push((FieldId::CodexPath, r(ix, cy, iw - 86.0, 25.0), false, false));
        buttons.push((ButtonId::CodexAuto, "自动", r(ix + iw - 82.0, cy, 40.0, 25.0), false));
        buttons.push((ButtonId::CodexBrowse, "浏览", r(ix + iw - 38.0, cy, 38.0, 25.0), false));
        cy += 31.0;

        // DeepSeek 密钥
        labels.push(("DeepSeek 密钥".into(), r(ix, cy, iw - 56.0, 14.0), false));
        toggles.push((
            ToggleId::ShowDeepSeek,
            if self.show_deepseek { "显示" } else { "隐藏" },
            r(sw_lbl_x, cy, 24.0, 14.0),
            r(sw_pill_x, cy, 26.0, 14.0),
            self.show_deepseek,
        ));
        cy += 16.0;
        fields.push((FieldId::DeepSeekKey, r(ix, cy, iw - 82.0, 25.0), true, false));
        buttons.push((ButtonId::DsTest, "测试", r(ix + iw - 78.0, cy, 37.0, 25.0), false));
        buttons.push((ButtonId::DsClear, "清除", r(ix + iw - 37.0, cy, 37.0, 25.0), false));
        cy += 27.0;
        statuses.push((self.ds_status.0.clone(), self.ds_status.1, r(ix, cy, iw, 11.0)));
        cy += 15.0;

        // Claude 查询地址
        labels.push(("Claude 查询地址".into(), r(ix, cy, iw - 56.0, 14.0), false));
        toggles.push((
            ToggleId::ShowClaude,
            if self.show_claude { "显示" } else { "隐藏" },
            r(sw_lbl_x, cy, 24.0, 14.0),
            r(sw_pill_x, cy, 26.0, 14.0),
            self.show_claude,
        ));
        cy += 16.0;
        fields.push((FieldId::ClaudeUrl, r(ix, cy, iw - 44.0, 25.0), false, false));
        buttons.push((ButtonId::ClaudeAuto, "自动", r(ix + iw - 40.0, cy, 40.0, 25.0), false));
        cy += 29.0;

        // Claude Key（可选）
        labels.push(("Claude Key（可选）".into(), r(ix, cy, iw, 12.0), false));
        cy += 14.0;
        fields.push((FieldId::ClaudeKey, r(ix, cy, iw - 82.0, 25.0), true, false));
        buttons.push((ButtonId::ClaudeTest, "测试", r(ix + iw - 78.0, cy, 37.0, 25.0), false));
        buttons.push((ButtonId::ClaudeClear, "清除", r(ix + iw - 37.0, cy, 37.0, 25.0), false));
        cy += 27.0;
        statuses.push((self.claude_status.0.clone(), self.claude_status.1, r(ix, cy, iw, 11.0)));
        cy += 15.0;

        // Antigravity (agy) 路径
        labels.push(("Antigravity (agy) 路径".into(), r(ix, cy, iw - 56.0, 14.0), false));
        toggles.push((
            ToggleId::ShowAntigravity,
            if self.show_antigravity { "显示" } else { "隐藏" },
            r(sw_lbl_x, cy, 24.0, 14.0),
            r(sw_pill_x, cy, 26.0, 14.0),
            self.show_antigravity,
        ));
        cy += 16.0;
        fields.push((FieldId::AgyPath, r(ix, cy, iw - 122.0, 25.0), false, false));
        buttons.push((ButtonId::AgyAuto, "自动", r(ix + iw - 118.0, cy, 37.0, 25.0), false));
        buttons.push((ButtonId::AgyBrowse, "浏览", r(ix + iw - 77.0, cy, 37.0, 25.0), false));
        buttons.push((ButtonId::AgyTest, "测试", r(ix + iw - 36.0, cy, 36.0, 25.0), false));
        cy += 27.0;
        statuses.push((self.agy_status.0.clone(), self.agy_status.1, r(ix, cy, iw, 11.0)));
        cy += 15.0;

        // MiniMax 查询地址
        labels.push(("MiniMax 查询地址".into(), r(ix, cy, iw - 56.0, 14.0), false));
        toggles.push((
            ToggleId::ShowMiniMax,
            if self.show_minimax { "显示" } else { "隐藏" },
            r(sw_lbl_x, cy, 24.0, 14.0),
            r(sw_pill_x, cy, 26.0, 14.0),
            self.show_minimax,
        ));
        cy += 16.0;
        fields.push((FieldId::MiniMaxUrl, r(ix, cy, iw, 25.0), false, false));
        cy += 29.0;

        // MiniMax Key（M Plan）
        labels.push(("MiniMax Key（M Plan）".into(), r(ix, cy, iw, 12.0), false));
        cy += 14.0;
        fields.push((FieldId::MiniMaxKey, r(ix, cy, iw - 82.0, 25.0), true, false));
        buttons.push((ButtonId::MmTest, "测试", r(ix + iw - 78.0, cy, 37.0, 25.0), false));
        buttons.push((ButtonId::MmClear, "清除", r(ix + iw - 37.0, cy, 37.0, 25.0), false));
        cy += 27.0;
        statuses.push((self.mm_status.0.clone(), self.mm_status.1, r(ix, cy, iw, 11.0)));
        cy += 16.0;
        let card1 = r(card_x, c1_top, card_w, cy - c1_top);

        // ── CARD 2: 刷新 ──
        cy += 6.0;
        let c2_top = cy;
        cy += 6.0;
        labels.push(("刷新".into(), r(ix, cy, iw, 14.0), true));
        cy += 18.0;
        let cw3 = (iw - 10.0) / 3.0;
        labels.push(("统计网卡".into(), r(ix, cy, cw3, 12.0), false));
        labels.push(("额度刷新".into(), r(ix + cw3 + 5.0, cy, cw3, 12.0), false));
        labels.push(("硬件刷新".into(), r(ix + (cw3 + 5.0) * 2.0, cy, cw3, 12.0), false));
        cy += 14.0;
        let net_opts = self.combo_options(ComboId::Network);
        let q_opts = self.combo_options(ComboId::QuotaRefresh);
        let h_opts = self.combo_options(ComboId::HardwareRefresh);
        combos.push((
            ComboId::Network,
            net_opts.get(self.net_index).cloned().unwrap_or_else(|| "自动选择".into()),
            r(ix, cy, cw3, 25.0),
        ));
        combos.push((
            ComboId::QuotaRefresh,
            q_opts.get(self.quota_index).cloned().unwrap_or_else(|| "5 分钟".into()),
            r(ix + cw3 + 5.0, cy, cw3, 25.0),
        ));
        combos.push((
            ComboId::HardwareRefresh,
            h_opts.get(self.hw_index).cloned().unwrap_or_else(|| "2 秒".into()),
            r(ix + (cw3 + 5.0) * 2.0, cy, cw3, 25.0),
        ));
        cy += 33.0;
        let card2 = r(card_x, c2_top, card_w, cy - c2_top);

        // ── CARD 3: 窗口 ──
        cy += 6.0;
        let c3_top = cy;
        cy += 6.0;
        labels.push(("窗口".into(), r(ix, cy, 48.0, 22.0), true));
        let style_opts = self.combo_options(ComboId::Style);
        let pal_opts = self.combo_options(ComboId::Palette);
        labels.push(("样式".into(), r(ix + 58.0, cy + 4.0, 26.0, 14.0), false));
        combos.push((
            ComboId::Style,
            style_opts.get(self.style_index).cloned().unwrap_or_else(|| "性能优先".into()),
            r(ix + 86.0, cy, 82.0, 22.0),
        ));
        labels.push(("主题".into(), r(ix + 174.0, cy + 4.0, 26.0, 14.0), false));
        combos.push((
            ComboId::Palette,
            pal_opts.get(self.palette_index).cloned().unwrap_or_else(|| "赛博朋克".into()),
            r(ix + 202.0, cy, 116.0, 22.0),
        ));
        cy += 28.0;

        let cw2 = iw / 2.0;
        toggles.push((
            ToggleId::AlwaysOnTop,
            "窗口置顶",
            r(ix, cy, 58.0, 18.0),
            r(ix + 62.0, cy + 2.0, 26.0, 14.0),
            self.always_on_top,
        ));
        toggles.push((
            ToggleId::StartWithWindows,
            "开机启动",
            r(ix + cw2, cy, 58.0, 18.0),
            r(ix + cw2 + 62.0, cy + 2.0, 26.0, 14.0),
            self.start_with_windows,
        ));
        cy += 24.0;
        toggles.push((
            ToggleId::HideTitleBar,
            "标题栏隐藏",
            r(ix, cy, 58.0, 18.0),
            r(ix + 62.0, cy + 2.0, 26.0, 14.0),
            self.hide_title_bar,
        ));
        toggles.push((
            ToggleId::WindowSnap,
            "窗口吸附",
            r(ix + cw2, cy, 58.0, 18.0),
            r(ix + cw2 + 62.0, cy + 2.0, 26.0, 14.0),
            self.window_snap,
        ));
        cy += 26.0;
        let card3 = r(card_x, c3_top, card_w, cy - c3_top);
        let content_h = cy + 4.0;

        // Fixed bottom "保存并应用" button (outside scroll viewport!)
        buttons.push((
            ButtonId::Save,
            "保存并应用",
            D2D_RECT_F {
                left: footer.left,
                top: footer.top + 2.0,
                right: footer.left + 78.0,
                bottom: footer.top + 28.0,
            },
            true,
        ));

        // Slim themed vertical scrollbar (6px wide on right)
        let scroll_track = D2D_RECT_F {
            left: sb_x,
            top: vp_top + 2.0,
            right: sb_x + 5.0,
            bottom: vp_bottom - 2.0,
        };
        let scroll_thumb = if content_h > vp_h + 1.0 {
            let track_h = scroll_track.bottom - scroll_track.top;
            let thumb_h = ((vp_h / content_h) * track_h).clamp(24.0, track_h);
            let max_scroll = (content_h - vp_h).max(1.0);
            let frac = (self.scroll_y / max_scroll).clamp(0.0, 1.0);
            let ty = scroll_track.top + frac * (track_h - thumb_h);
            Some(D2D_RECT_F {
                left: scroll_track.left,
                top: ty,
                right: scroll_track.right,
                bottom: ty + thumb_h,
            })
        } else {
            None
        };

        // Open ComboBox popup overlay (clamped inside window bounds!)
        let mut popup_rect = None;
        let mut popup_items = Vec::new();
        if let Some(cid) = self.open_combo {
            if let Some((_, _, crect)) = combos.iter().find(|(id, _, _)| *id == cid) {
                let opts = self.combo_options(cid);
                let item_h = 20.0f32;
                let pop_w = (crect.right - crect.left).max(96.0).min(200.0);
                let pop_h = (opts.len() as f32 * item_h + 6.0).min(150.0);
                let mut px = crect.left;
                if px + pop_w > 348.0 {
                    px = 348.0 - pop_w;
                }
                let py = if crect.bottom + 2.0 + pop_h <= body_y + 324.0 {
                    crect.bottom + 2.0
                } else {
                    (crect.top - 2.0 - pop_h).max(body_y + 2.0)
                };
                popup_rect = Some(D2D_RECT_F {
                    left: px,
                    top: py,
                    right: px + pop_w,
                    bottom: py + pop_h,
                });
                for (idx, text) in opts.into_iter().enumerate() {
                    let iy = py + 3.0 + idx as f32 * item_h;
                    if iy + item_h > py + pop_h {
                        break;
                    }
                    popup_items.push((
                        cid,
                        idx,
                        text,
                        D2D_RECT_F {
                            left: px + 3.0,
                            top: iy,
                            right: px + pop_w - 3.0,
                            bottom: iy + item_h,
                        },
                    ));
                }
            }
        }

        SettingsLayout {
            viewport,
            footer,
            content_h,
            cards: [card1, card2, card3],
            labels,
            statuses,
            fields,
            buttons,
            combos,
            toggles,
            scroll_track,
            scroll_thumb,
            popup_rect,
            popup_items,
        }
    }

    pub fn max_scroll(&self, body_y: f32) -> f32 {
        let lay = self.build_layout(body_y);
        let vp_h = lay.viewport.bottom - lay.viewport.top;
        (lay.content_h - vp_h).max(0.0)
    }

    pub fn scroll_by(&mut self, delta: f32, body_y: f32) {
        let max_s = self.max_scroll(body_y);
        self.scroll_y = (self.scroll_y + delta).clamp(0.0, max_s);
        self.open_combo = None;
    }

    pub fn hit_test(&self, x: f32, y: f32, body_y: f32) -> SettingsHit {
        let lay = self.build_layout(body_y);

        // Popup gets highest priority when open.
        if let Some(pr) = lay.popup_rect {
            if in_rect(pr, x, y) {
                for (cid, idx, _, ir) in &lay.popup_items {
                    if in_rect(*ir, x, y) {
                        return SettingsHit::PopupItem(*cid, *idx);
                    }
                }
                return SettingsHit::None;
            }
        }

        // Fixed footer Save button
        for (bid, _, br, is_primary) in &lay.buttons {
            if *is_primary && in_rect(*br, x, y) {
                return SettingsHit::Button(*bid);
            }
        }

        // Scrollbar
        if let Some(th) = lay.scroll_thumb {
            let expanded = D2D_RECT_F {
                left: th.left - 4.0,
                top: th.top,
                right: th.right + 4.0,
                bottom: th.bottom,
            };
            if in_rect(expanded, x, y) {
                return SettingsHit::ScrollThumb;
            }
        }
        let expanded_track = D2D_RECT_F {
            left: lay.scroll_track.left - 3.0,
            top: lay.scroll_track.top,
            right: lay.scroll_track.right + 3.0,
            bottom: lay.scroll_track.bottom,
        };
        if in_rect(expanded_track, x, y) {
            return SettingsHit::ScrollTrack;
        }

        if !in_rect(lay.viewport, x, y) {
            return SettingsHit::None;
        }

        for (bid, _, br, is_primary) in &lay.buttons {
            if !*is_primary && in_rect(*br, x, y) {
                return SettingsHit::Button(*bid);
            }
        }
        for (cid, _, cr) in &lay.combos {
            if in_rect(*cr, x, y) {
                return SettingsHit::Combo(*cid);
            }
        }
        for (tid, _, lr, pr, _) in &lay.toggles {
            let union = D2D_RECT_F {
                left: lr.left,
                top: lr.top.min(pr.top),
                right: pr.right,
                bottom: lr.bottom.max(pr.bottom),
            };
            if in_rect(union, x, y) {
                return SettingsHit::Toggle(*tid);
            }
        }
        for (fid, fr, _, _) in &lay.fields {
            if in_rect(*fr, x, y) {
                return SettingsHit::Field(*fid);
            }
        }
        SettingsHit::None
    }

    pub fn handle_char(&mut self, ch: char) -> bool {
        let Some(fid) = self.focused_field else {
            return false;
        };
        match ch {
            '\u{0008}' => {
                self.field_text_mut(fid).pop();
                true
            }
            '\u{0016}' => {
                // Ctrl+V paste from Win32 clipboard
                if let Some(clip) = read_clipboard_text() {
                    let clean: String = clip.chars().filter(|c| *c != '\r' && *c != '\n').collect();
                    self.field_text_mut(fid).push_str(&clean);
                    return true;
                }
                false
            }
            '\u{0001}' | '\u{0017}' => {
                // Ctrl+A / Ctrl+W quick clear
                self.field_text_mut(fid).clear();
                true
            }
            '\u{001B}' => {
                self.focused_field = None;
                self.open_combo = None;
                true
            }
            c if !c.is_control() => {
                self.field_text_mut(fid).push(c);
                true
            }
            _ => false,
        }
    }

    pub fn save_into(&mut self, settings: &mut AppSettings) -> Result<(), String> {
        let rep_ds = if !self.ds_key_input.trim().is_empty() {
            Some(self.ds_key_input.trim().to_string())
        } else if self.clear_ds {
            Some(String::new())
        } else {
            None
        };
        let rep_cl = if !self.claude_key_input.trim().is_empty() {
            Some(self.claude_key_input.trim().to_string())
        } else if self.clear_claude {
            Some(String::new())
        } else {
            None
        };
        let rep_mm = if !self.mm_key_input.trim().is_empty() {
            Some(self.mm_key_input.trim().to_string())
        } else if self.clear_mm {
            Some(String::new())
        } else {
            None
        };

        settings.codex_path = self.codex_path.trim().to_string();
        settings.claude_query_url = self.claude_url.trim().to_string();
        settings.agy_path = self.agy_path.trim().to_string();
        let mm_u = self.mm_url.trim();
        settings.mini_max_query_url = if mm_u == minimax::DEFAULT_QUERY_URL {
            String::new()
        } else {
            mm_u.to_string()
        };

        settings.network_adapter_id = if self.net_index > 0 && self.net_index <= self.adapters.len() {
            self.adapters[self.net_index - 1].id.clone()
        } else {
            String::new()
        };
        settings.quota_refresh_minutes = [1, 5, 15, 30].get(self.quota_index).copied().unwrap_or(5);
        settings.sample_seconds = [1, 2, 5, 10].get(self.hw_index).copied().unwrap_or(2);
        settings.ui_theme = (self.style_index as i32).clamp(0, 1);
        settings.ui_palette = (self.palette_index as i32).clamp(0, 2);
        settings.always_on_top = self.always_on_top;
        settings.start_with_windows = self.start_with_windows;
        settings.hide_title_bar_on_deactivation = self.hide_title_bar;
        settings.window_snap_enabled = self.window_snap;
        settings.show_codex = self.show_codex;
        settings.show_antigravity = self.show_antigravity;
        settings.show_claude = self.show_claude;
        settings.show_deepseek = self.show_deepseek;
        settings.show_minimax = self.show_minimax;
        settings.ensure_at_least_one_quota();

        save_settings(
            settings,
            rep_ds.as_deref(),
            rep_cl.as_deref(),
            rep_mm.as_deref(),
        )?;

        self.ds_key_input.clear();
        self.clear_ds = false;
        self.claude_key_input.clear();
        self.clear_claude = false;
        self.mm_key_input.clear();
        self.clear_mm = false;

        self.ds_status = if settings.deepseek_configured() {
            ("密钥已保存 · 留空不修改".into(), Tone::Normal)
        } else {
            ("尚未配置".into(), Tone::Muted)
        };
        let cl_cfg = claude::resolve_config(settings, false);
        self.claude_status = if cl_cfg.is_configured() {
            (format!("已就绪 · Key: {}", cl_cfg.token_source), Tone::Normal)
        } else {
            (format!("未配置 · {}", cl_cfg.token_source), Tone::Muted)
        };
        self.agy_status = if antigravity::find_agy_executable(&settings.agy_path).is_some() {
            ("已就绪 · 只读 agy /usage".into(), Tone::Normal)
        } else {
            ("未检测到 agy CLI".into(), Tone::Muted)
        };
        self.mm_status = if settings.minimax_configured() {
            ("密钥已保存 · 留空不修改".into(), Tone::Normal)
        } else {
            ("尚未配置 · 需 M Plan 订阅 Key".into(), Tone::Muted)
        };
        self.footer_status = (format!("已保存 · {}", crate::quota::now_hhmm()), Tone::Normal);
        Ok(())
    }
}

pub fn in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub fn browse_exe(owner: HWND, title: &str) -> Option<String> {
    let mut buf = vec![0u16; 520];
    let filter: Vec<u16> = "Executable (*.exe;*.cmd)\0*.exe;*.cmd;*.bat\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        Flags: OFN_FILEMUSTEXIST,
        ..Default::default()
    };
    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..end]))
        } else {
            None
        }
    }
}

fn read_clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
            let hglobal = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 4096 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                out = Some(String::from_utf16_lossy(slice));
                let _ = GlobalUnlock(hglobal);
            }
        }
        let _ = CloseClipboard();
        out
    }
}
