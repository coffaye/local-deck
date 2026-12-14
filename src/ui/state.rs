use crate::hardware::{format_rate, SystemSnapshot};
use crate::quota::{
    antigravity::AntigravityQuotaResult,
    claude::{self, ClaudeUsageResult},
    codex::CodexQuotaResult,
    currency_symbol,
    deepseek::{self, DeepSeekBalanceResult},
    format_reset, format_reset_compact,
    minimax::MiniMaxQuotaResult,
    now_unix,
};

pub const HISTORY_SIZE: usize = 42;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Normal,
    Warn,
    Alert,
}

#[derive(Debug, Clone)]
pub struct CodexCardState {
    pub status_text: String,
    pub status_tone: Tone,
    pub p5_text: String,
    pub p5_val: f32,
    pub p5_tone: Tone,
    pub p5_reset: String,
    pub p7_text: String,
    pub p7_val: f32,
    pub p7_tone: Tone,
    pub p7_reset: String,
    pub has_data: bool,
}

impl Default for CodexCardState {
    fn default() -> Self {
        Self {
            status_text: "读取中".into(),
            status_tone: Tone::Muted,
            p5_text: "—".into(),
            p5_val: 0.0,
            p5_tone: Tone::Muted,
            p5_reset: "等待同步".into(),
            p7_text: "—".into(),
            p7_val: 0.0,
            p7_tone: Tone::Muted,
            p7_reset: "—".into(),
            has_data: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AntigravityGroupState {
    pub name: String,
    pub p5_text: String,
    pub p5_tone: Tone,
    pub p5_reset: String,
    pub p7_text: String,
    pub p7_tone: Tone,
    pub p7_reset: String,
}

#[derive(Debug, Clone)]
pub struct AntigravityCardState {
    pub plan_text: String,
    pub status_text: String,
    pub status_tone: Tone,
    pub groups: Vec<AntigravityGroupState>,
    pub has_data: bool,
}

impl Default for AntigravityCardState {
    fn default() -> Self {
        Self {
            plan_text: String::new(),
            status_text: "未配置".into(),
            status_tone: Tone::Muted,
            groups: vec![
                AntigravityGroupState {
                    name: "GEMINI".into(),
                    p5_text: "—".into(),
                    p5_tone: Tone::Muted,
                    p5_reset: "—".into(),
                    p7_text: "—".into(),
                    p7_tone: Tone::Muted,
                    p7_reset: "—".into(),
                },
                AntigravityGroupState {
                    name: "CLAUDE".into(),
                    p5_text: "—".into(),
                    p5_tone: Tone::Muted,
                    p5_reset: "—".into(),
                    p7_text: "—".into(),
                    p7_tone: Tone::Muted,
                    p7_reset: "—".into(),
                },
            ],
            has_data: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClaudeCardState {
    pub status_text: String,
    pub status_tone: Tone,
    pub symbol: String,
    pub balance_text: String,
    pub today_text: String,
    pub has_data: bool,
}

impl Default for ClaudeCardState {
    fn default() -> Self {
        Self {
            status_text: "未配置".into(),
            status_tone: Tone::Muted,
            symbol: String::new(),
            balance_text: "—".into(),
            today_text: "今日 —".into(),
            has_data: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DeepSeekCardState {
    pub status_text: String,
    pub status_tone: Tone,
    pub symbol: String,
    pub balance_text: String,
    pub has_data: bool,
}

impl Default for DeepSeekCardState {
    fn default() -> Self {
        Self {
            status_text: "未配置".into(),
            status_tone: Tone::Muted,
            symbol: "¥".into(),
            balance_text: "—".into(),
            has_data: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MiniMaxCardState {
    pub status_text: String,
    pub status_tone: Tone,
    pub p5_text: String,
    pub p5_tone: Tone,
    pub p5_reset: String,
    pub p7_text: String,
    pub p7_tone: Tone,
    pub p7_reset: String,
    pub has_data: bool,
}

impl Default for MiniMaxCardState {
    fn default() -> Self {
        Self {
            status_text: "未配置".into(),
            status_tone: Tone::Muted,
            p5_text: "—".into(),
            p5_tone: Tone::Muted,
            p5_reset: "—".into(),
            p7_text: "—".into(),
            p7_tone: Tone::Muted,
            p7_reset: "—".into(),
            has_data: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DashboardState {
    pub cpu_value: String,
    pub mem_value: String,
    pub cpu_percent: f32,
    pub mem_percent: f32,
    pub mem_detail: String,
    pub cpu_temp: String,
    pub temp_tone: Tone,
    pub igpu_usage: String,
    pub dgpu_usage: String,
    pub dgpu_temp: String,
    pub net_up: String,
    pub net_down: String,
    pub cpu_history: Vec<f32>,
    pub mem_history: Vec<f32>,

    pub codex: CodexCardState,
    pub antigravity: AntigravityCardState,
    pub claude: ClaudeCardState,
    pub deepseek: DeepSeekCardState,
    pub minimax: MiniMaxCardState,
}

impl Default for DashboardState {
    fn default() -> Self {
        Self {
            cpu_value: "0.0".into(),
            mem_value: "0.0".into(),
            cpu_percent: 0.0,
            mem_percent: 0.0,
            mem_detail: "— / —".into(),
            cpu_temp: "—".into(),
            temp_tone: Tone::Normal,
            igpu_usage: "—".into(),
            dgpu_usage: "—".into(),
            dgpu_temp: "—".into(),
            net_up: "0 B/s".into(),
            net_down: "0 B/s".into(),
            cpu_history: vec![0.0; HISTORY_SIZE],
            mem_history: vec![0.0; HISTORY_SIZE],
            codex: CodexCardState::default(),
            antigravity: AntigravityCardState::default(),
            claude: ClaudeCardState::default(),
            deepseek: DeepSeekCardState::default(),
            minimax: MiniMaxCardState::default(),
        }
    }
}

fn tone_for_remaining(rem: i32) -> Tone {
    let used = 100 - rem.clamp(0, 100);
    if used >= 90 {
        Tone::Alert
    } else if used >= 70 {
        Tone::Warn
    } else {
        Tone::Normal
    }
}

fn format_pct(v: f64) -> String {
    let clamped = v.clamp(0.0, 100.0);
    if clamped > 0.0 && clamped < 10.0 {
        format!("{:04.1}", clamped)
    } else {
        format!("{:.1}", clamped)
    }
}

fn format_metric(v: Option<f64>) -> String {
    match v {
        Some(n) => format!("{:.1}", n),
        None => "—".into(),
    }
}

impl DashboardState {
    pub fn apply_hardware(&mut self, snap: &SystemSnapshot) {
        self.cpu_value = format_pct(snap.cpu_percent);
        self.mem_value = format_pct(snap.memory_percent);
        self.cpu_percent = snap.cpu_percent.clamp(0.0, 100.0) as f32;
        self.mem_percent = snap.memory_percent.clamp(0.0, 100.0) as f32;
        self.mem_detail = format!("{:.1} GB / {:.1} GB", snap.used_memory_gb, snap.total_memory_gb);
        self.cpu_temp = format_metric(snap.cpu_temperature_c);
        self.temp_tone = if snap.cpu_temperature_c.unwrap_or(0.0) > 90.0 {
            Tone::Alert
        } else {
            Tone::Normal
        };
        self.igpu_usage = format_metric(snap.integrated_gpu.usage_percent);
        self.dgpu_usage = format_metric(snap.discrete_gpu.usage_percent);
        self.dgpu_temp = format_metric(snap.discrete_gpu.temperature_c);
        self.net_up = format_rate(snap.upload_bps);
        self.net_down = format_rate(snap.download_bps);

        self.cpu_history.push(self.cpu_percent);
        while self.cpu_history.len() > HISTORY_SIZE {
            self.cpu_history.remove(0);
        }
        self.mem_history.push(self.mem_percent);
        while self.mem_history.len() > HISTORY_SIZE {
            self.mem_history.remove(0);
        }
    }

    pub fn apply_codex(&mut self, res: &CodexQuotaResult) {
        let now = now_unix();
        self.codex.has_data = true;
        let mut lowest = 100;
        if let Some(p) = &res.primary {
            let left = (100 - p.used_percent).clamp(0, 100);
            lowest = lowest.min(left);
            self.codex.p5_text = format!("{left}%");
            self.codex.p5_val = left as f32;
            self.codex.p5_tone = tone_for_remaining(left);
            self.codex.p5_reset = format_reset(p.resets_at, now);
        }
        if let Some(s) = &res.secondary {
            let left = (100 - s.used_percent).clamp(0, 100);
            lowest = lowest.min(left);
            self.codex.p7_text = format!("{left}%");
            self.codex.p7_val = left as f32;
            self.codex.p7_tone = tone_for_remaining(left);
            self.codex.p7_reset = format_reset(s.resets_at, now);
        }
        if lowest <= 0 {
            self.codex.status_text = "已用尽".into();
            self.codex.status_tone = Tone::Alert;
        } else if res.is_stale {
            self.codex.status_text = "缓存".into();
            self.codex.status_tone = Tone::Warn;
        } else if lowest <= 25 {
            self.codex.status_text = "注意".into();
            self.codex.status_tone = Tone::Warn;
        } else {
            self.codex.status_text = "正常".into();
            self.codex.status_tone = Tone::Normal;
        }
    }

    pub fn fail_codex(&mut self) {
        if !self.codex.has_data {
            self.codex.p5_text = "—".into();
            self.codex.p7_text = "—".into();
            self.codex.p5_val = 0.0;
            self.codex.p7_val = 0.0;
            self.codex.p5_reset = "未登录".into();
            self.codex.p7_reset = "—".into();
        }
        self.codex.status_text = "不可用".into();
        self.codex.status_tone = Tone::Muted;
    }

    pub fn apply_antigravity(&mut self, res: &AntigravityQuotaResult) {
        let now = now_unix();
        self.antigravity.has_data = true;
        self.antigravity.plan_text = res.plan_type.clone().unwrap_or_default();
        let mut lowest = 100;
        let mut groups = Vec::new();
        for g in res.groups.iter().take(2) {
            let (p5_t, p5_tone, p5_r) = match &g.five_hour {
                Some(w) => {
                    lowest = lowest.min(w.remaining_percent);
                    (
                        format!("{}%", w.remaining_percent),
                        tone_for_remaining(w.remaining_percent),
                        format_reset_compact(w.resets_at, now, w.remaining_percent),
                    )
                }
                None => ("—".into(), Tone::Muted, "—".into()),
            };
            let (p7_t, p7_tone, p7_r) = match &g.weekly {
                Some(w) => {
                    lowest = lowest.min(w.remaining_percent);
                    (
                        format!("{}%", w.remaining_percent),
                        tone_for_remaining(w.remaining_percent),
                        format_reset_compact(w.resets_at, now, w.remaining_percent),
                    )
                }
                None => ("—".into(), Tone::Muted, "—".into()),
            };
            groups.push(AntigravityGroupState {
                name: g.short_name.clone(),
                p5_text: p5_t,
                p5_tone,
                p5_reset: p5_r,
                p7_text: p7_t,
                p7_tone,
                p7_reset: p7_r,
            });
        }
        while groups.len() < 2 {
            groups.push(AntigravityGroupState {
                name: if groups.is_empty() { "GEMINI" } else { "CLAUDE" }.into(),
                p5_text: "—".into(),
                p5_tone: Tone::Muted,
                p5_reset: "—".into(),
                p7_text: "—".into(),
                p7_tone: Tone::Muted,
                p7_reset: "—".into(),
            });
        }
        self.antigravity.groups = groups;
        if lowest <= 0 {
            self.antigravity.status_text = "已用尽".into();
            self.antigravity.status_tone = Tone::Alert;
        } else if lowest <= 25 {
            self.antigravity.status_text = "注意".into();
            self.antigravity.status_tone = Tone::Warn;
        } else {
            self.antigravity.status_text = "正常".into();
            self.antigravity.status_tone = Tone::Normal;
        }
    }

    pub fn fail_antigravity(&mut self, configured: bool) {
        self.antigravity.status_text = if configured { "不可用" } else { "未配置" }.into();
        self.antigravity.status_tone = if configured { Tone::Alert } else { Tone::Muted };
    }

    pub fn apply_claude(&mut self, res: &ClaudeUsageResult) {
        let sym = currency_symbol(&res.currency);
        self.claude.has_data = true;
        self.claude.symbol = sym.into();
        self.claude.balance_text = claude::format_balance(res.balance);
        self.claude.today_text = format!("今日 {}{}", sym, claude::format_cost(res.today_cost));
        if !res.is_valid {
            self.claude.status_text = "已失效".into();
            self.claude.status_tone = Tone::Alert;
        } else if res.balance <= 0.0 {
            self.claude.status_text = "余额不足".into();
            self.claude.status_tone = Tone::Alert;
        } else {
            self.claude.status_text = "可用".into();
            self.claude.status_tone = Tone::Normal;
        }
    }

    pub fn fail_claude(&mut self, configured: bool) {
        self.claude.status_text = if configured { "连接失败" } else { "未配置" }.into();
        self.claude.status_tone = if configured { Tone::Alert } else { Tone::Muted };
    }

    pub fn apply_deepseek(&mut self, res: &DeepSeekBalanceResult) {
        self.deepseek.has_data = true;
        self.deepseek.symbol = currency_symbol(&res.currency).into();
        self.deepseek.balance_text = deepseek::format_amount(res.total_balance);
        if res.is_available {
            self.deepseek.status_text = "可用".into();
            self.deepseek.status_tone = Tone::Normal;
        } else {
            self.deepseek.status_text = "余额不足".into();
            self.deepseek.status_tone = Tone::Alert;
        }
    }

    pub fn fail_deepseek(&mut self, configured: bool) {
        self.deepseek.status_text = if configured { "连接失败" } else { "未配置" }.into();
        self.deepseek.status_tone = if configured { Tone::Alert } else { Tone::Muted };
    }

    pub fn apply_minimax(&mut self, res: &MiniMaxQuotaResult) {
        let now = now_unix();
        self.minimax.has_data = true;
        let mut lowest = 100;
        if let Some(w) = &res.five_hour {
            lowest = lowest.min(w.remaining_percent);
            self.minimax.p5_text = format!("{}%", w.remaining_percent);
            self.minimax.p5_tone = tone_for_remaining(w.remaining_percent);
            self.minimax.p5_reset = format_reset_compact(w.resets_at, now, w.remaining_percent);
        }
        if let Some(w) = &res.weekly {
            lowest = lowest.min(w.remaining_percent);
            self.minimax.p7_text = format!("{}%", w.remaining_percent);
            self.minimax.p7_tone = tone_for_remaining(w.remaining_percent);
            self.minimax.p7_reset = format_reset_compact(w.resets_at, now, w.remaining_percent);
        }
        if lowest <= 0 {
            self.minimax.status_text = "已用尽".into();
            self.minimax.status_tone = Tone::Alert;
        } else if lowest <= 25 {
            self.minimax.status_text = "注意".into();
            self.minimax.status_tone = Tone::Warn;
        } else {
            self.minimax.status_text = "正常".into();
            self.minimax.status_tone = Tone::Normal;
        }
    }

    pub fn fail_minimax(&mut self, configured: bool) {
        self.minimax.status_text = if configured { "连接失败" } else { "未配置" }.into();
        self.minimax.status_tone = if configured { Tone::Alert } else { Tone::Muted };
    }

    pub fn apply_demo(&mut self) {
        self.cpu_history.clear();
        self.mem_history.clear();
        for i in 0..HISTORY_SIZE {
            let cpu = (30.0 + 11.0 * (i as f32 * 0.34).sin() + 4.0 * (i as f32 * 0.82).sin())
                .clamp(4.0, 72.0);
            let mem = 61.0 + 3.0 * (i as f32 * 0.18).sin();
            self.cpu_history.push(cpu);
            self.mem_history.push(mem);
        }
        self.cpu_value = "38.2".into();
        self.mem_value = "62.4".into();
        self.cpu_percent = 38.2;
        self.mem_percent = 62.4;
        self.mem_detail = "19.5 GB / 31.2 GB".into();
        self.cpu_temp = "74.8".into();
        self.temp_tone = Tone::Normal;
        self.igpu_usage = "31.0".into();
        self.dgpu_usage = "18.0".into();
        self.dgpu_temp = "65.7".into();
        self.net_up = "1.2 MB/s".into();
        self.net_down = "340.0 KB/s".into();

        self.codex = CodexCardState {
            status_text: "已用尽".into(),
            status_tone: Tone::Alert,
            p5_text: "0%".into(),
            p5_val: 0.0,
            p5_tone: Tone::Alert,
            p5_reset: "38分后".into(),
            p7_text: "100%".into(),
            p7_val: 100.0,
            p7_tone: Tone::Normal,
            p7_reset: "6天后".into(),
            has_data: true,
        };
        self.antigravity = AntigravityCardState {
            plan_text: "PRO".into(),
            status_text: "正常".into(),
            status_tone: Tone::Normal,
            groups: vec![
                AntigravityGroupState {
                    name: "GEMINI".into(),
                    p5_text: "86%".into(),
                    p5_tone: Tone::Normal,
                    p5_reset: "2时13分后".into(),
                    p7_text: "92%".into(),
                    p7_tone: Tone::Normal,
                    p7_reset: "5天后".into(),
                },
                AntigravityGroupState {
                    name: "CLAUDE".into(),
                    p5_text: "100%".into(),
                    p5_tone: Tone::Normal,
                    p5_reset: "—".into(),
                    p7_text: "100%".into(),
                    p7_tone: Tone::Normal,
                    p7_reset: "—".into(),
                },
            ],
            has_data: true,
        };
        self.claude = ClaudeCardState {
            status_text: "可用".into(),
            status_tone: Tone::Normal,
            symbol: "$".into(),
            balance_text: "76.18".into(),
            today_text: "今日 $0.89".into(),
            has_data: true,
        };
        self.deepseek = DeepSeekCardState {
            status_text: "可用".into(),
            status_tone: Tone::Normal,
            symbol: "¥".into(),
            balance_text: "12.48".into(),
            has_data: true,
        };
        self.minimax = MiniMaxCardState {
            status_text: "正常".into(),
            status_tone: Tone::Normal,
            p5_text: "86%".into(),
            p5_tone: Tone::Normal,
            p5_reset: "2时59分后".into(),
            p7_text: "92%".into(),
            p7_tone: Tone::Normal,
            p7_reset: "4天后".into(),
            has_data: true,
        };
    }
}
