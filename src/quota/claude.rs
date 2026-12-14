use crate::http;
use crate::settings::{user_profile, AppSettings};
use serde_json::Value;
use std::fs;

#[derive(Debug, Clone)]
pub struct ClaudeUsageResult {
    pub is_valid: bool,
    pub balance: f64,
    pub today_cost: f64,
    pub currency: String,
    pub query_url: String,
}

#[derive(Debug, Clone)]
pub struct ClaudeResolvedConfig {
    pub token: Option<String>,
    pub query_url: Option<String>,
    pub token_source: String,
}

impl ClaudeResolvedConfig {
    pub fn is_configured(&self) -> bool {
        self.token.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
            && self.query_url.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
    }
}

pub fn resolve_config(settings: &AppSettings, ignore_settings: bool) -> ClaudeResolvedConfig {
    let (raw_token, raw_base, raw_query) = read_cli_settings();
    let env_token = first_non_empty(&[
        std::env::var("ANTHROPIC_AUTH_TOKEN").ok(),
        std::env::var("ANTHROPIC_API_KEY").ok(),
    ]);
    let env_base = non_empty(std::env::var("ANTHROPIC_BASE_URL").ok());
    let env_query = first_non_empty(&[
        std::env::var("CLAUDE_USAGE_URL").ok(),
        std::env::var("ANTHROPIC_USAGE_URL").ok(),
        std::env::var("ANTHROPIC_QUOTA_URL").ok(),
    ]);

    let (token, token_source) = if !ignore_settings && !settings.claude_api_key.trim().is_empty() {
        (Some(settings.claude_api_key.trim().to_string()), "自定义 Key".into())
    } else if let Some(t) = env_token {
        (Some(t), "环境变量".into())
    } else if let Some(t) = raw_token {
        (Some(t), "Claude CLI".into())
    } else {
        (None, "未找到 Key".into())
    };

    let base = env_base.or(raw_base);
    let raw_q = if !ignore_settings && !settings.claude_query_url.trim().is_empty() {
        Some(settings.claude_query_url.trim().to_string())
    } else {
        env_query
            .or(raw_query)
            .or_else(|| base.as_deref().and_then(normalize_query_url))
    };

    ClaudeResolvedConfig {
        token,
        query_url: raw_q.as_deref().and_then(normalize_query_url),
        token_source,
    }
}

fn read_cli_settings() -> (Option<String>, Option<String>, Option<String>) {
    let path = user_profile().join(".claude").join("settings.json");
    let Ok(txt) = fs::read_to_string(path) else {
        return (None, None, None);
    };
    let Ok(doc) = serde_json::from_str::<Value>(&txt) else {
        return (None, None, None);
    };
    let Some(env) = doc.get("env").and_then(|v| v.as_object()) else {
        return (None, None, None);
    };
    let get_s = |k: &str| {
        env.get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let token = get_s("ANTHROPIC_AUTH_TOKEN").or_else(|| get_s("ANTHROPIC_API_KEY"));
    let base = get_s("ANTHROPIC_BASE_URL");
    let query = get_s("CLAUDE_USAGE_URL").or_else(|| get_s("ANTHROPIC_USAGE_URL"));
    (token, base, query)
}

pub fn normalize_query_url(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let after_scheme = trimmed.split_once("://")?.1;
    if !after_scheme.contains('/') {
        return Some(format!("{trimmed}/v1/usage"));
    }
    if trimmed.to_ascii_lowercase().ends_with("/v1") {
        return Some(format!("{trimmed}/usage"));
    }
    Some(trimmed.to_string())
}

pub fn get_usage(config: &ClaudeResolvedConfig) -> Result<ClaudeUsageResult, String> {
    let token = config
        .token
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "未找到 Claude CLI 的 Key".to_string())?;
    let url = config
        .query_url
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Claude 查询地址无效".to_string())?;

    let auth = format!("Bearer {token}");
    let resp = http::get_json(
        url,
        &[
            ("Authorization", auth.as_str()),
            ("Accept", "application/json"),
            ("User-Agent", "LocalDeck/2.0"),
        ],
        15_000,
    )
    .map_err(|e| format!("Claude 查询失败：{e}"))?;

    if !(200..300).contains(&resp.status) {
        let hint = match resp.status {
            401 => "Key 无效或已过期",
            403 => "Key 无权访问",
            _ => "查询地址或网络异常",
        };
        return Err(format!("Claude 查询失败（{}，{}）", resp.status, hint));
    }

    let doc: Value = serde_json::from_str(&resp.body)
        .map_err(|_| "Claude 查询返回了无法识别的数据".to_string())?;
    parse_usage(&doc, url)
}

pub fn parse_usage(root: &Value, query_url: &str) -> Result<ClaudeUsageResult, String> {
    if !root.is_object() {
        return Err("Claude 查询返回格式不正确".into());
    }
    let obj = if root.get("balance").is_none() && root.get("remaining").is_none() {
        root.get("data").filter(|d| d.is_object()).unwrap_or(root)
    } else {
        root
    };
    let balance = get_f64(obj, "balance")
        .or_else(|| get_f64(obj, "remaining"))
        .ok_or_else(|| "Claude 查询没有返回余额".to_string())?;
    let currency = obj
        .get("unit")
        .and_then(|v| v.as_str())
        .unwrap_or("USD")
        .trim()
        .to_ascii_uppercase();
    let is_valid = obj
        .get("isValid")
        .or_else(|| obj.get("valid"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mut today_cost = get_f64(obj, "actual_cost")
        .or_else(|| get_f64(obj, "today_cost"))
        .unwrap_or(0.0);
    if let Some(today) = obj.get("usage").and_then(|u| u.get("today")) {
        if let Some(c) = get_f64(today, "actual_cost").or_else(|| get_f64(today, "cost")) {
            today_cost = c;
        }
    }
    Ok(ClaudeUsageResult {
        is_valid,
        balance,
        today_cost,
        currency,
        query_url: query_url.to_string(),
    })
}

pub fn format_balance(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub fn format_cost(v: f64) -> String {
    format!("{:.2}", v)
}

fn get_f64(obj: &Value, key: &str) -> Option<f64> {
    let v = obj.get(key)?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn first_non_empty(list: &[Option<String>]) -> Option<String> {
    list.iter().filter_map(|x| non_empty(x.clone())).next()
}
