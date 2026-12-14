pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod deepseek;
pub mod minimax;

use chrono::{DateTime, Local};

pub fn format_reset(unix_seconds: Option<i64>, now_unix: i64) -> String {
    let Some(reset) = unix_seconds else {
        return "重置时间未知".into();
    };
    if reset <= 0 {
        return "—".into();
    }
    let diff = reset - now_unix;
    if diff <= 0 {
        return "待重置".into();
    }
    let total_minutes = diff / 60;
    if diff < 3600 {
        return format!("{}分后", total_minutes.max(1));
    }
    if diff < 86_400 {
        let hours = diff / 3600;
        let mins = (diff % 3600) / 60;
        return format!("{}时{}分后", hours, mins);
    }
    let days = (diff as f64 / 86_400.0).round() as i64;
    format!("{}天后", days.max(1))
}

pub fn format_reset_compact(unix_seconds: Option<i64>, now_unix: i64, remaining_pct: i32) -> String {
    if unix_seconds.is_none() || unix_seconds == Some(0) {
        return if remaining_pct >= 100 {
            "—".into()
        } else {
            "未知".into()
        };
    }
    format_reset(unix_seconds, now_unix)
}

pub fn now_unix() -> i64 {
    Local::now().timestamp()
}

pub fn now_hhmm() -> String {
    let now: DateTime<Local> = Local::now();
    now.format("%H:%M").to_string()
}

pub fn currency_symbol(code: &str) -> &'static str {
    match code.trim().to_ascii_uppercase().as_str() {
        "USD" => "$",
        "CNY" | "RMB" | "JPY" => "¥",
        "EUR" => "€",
        "GBP" => "£",
        _ => "$",
    }
}
