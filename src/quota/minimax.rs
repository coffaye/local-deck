use crate::http;
use serde_json::Value;

pub const DEFAULT_QUERY_URL: &str = "https://www.minimax.cn/v1/token_plan/remains";

#[derive(Debug, Clone)]
pub struct MiniMaxQuotaWindow {
    pub remaining_percent: i32,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct MiniMaxQuotaResult {
    pub five_hour: Option<MiniMaxQuotaWindow>,
    pub weekly: Option<MiniMaxQuotaWindow>,
    pub plan_name: Option<String>,
}

pub fn get_quota(api_key: &str, query_url: &str) -> Result<MiniMaxQuotaResult, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("未配置 MiniMax M Plan 订阅 Key".into());
    }
    let url = if query_url.trim().is_empty() {
        DEFAULT_QUERY_URL
    } else {
        query_url.trim()
    };
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("MiniMax 查询地址无效".into());
    }

    let auth = format!("Bearer {key}");
    let resp = http::get_json(
        url,
        &[
            ("Authorization", auth.as_str()),
            ("Accept", "application/json"),
            ("User-Agent", "LocalDeck/2.0"),
        ],
        15_000,
    )
    .map_err(|e| match e {
        http::HttpError::Timeout => "MiniMax 查询超时".to_string(),
        _ => format!("MiniMax 查询失败：{e}"),
    })?;

    match resp.status {
        401 | 403 => return Err("MiniMax Key 无效或没有 M Plan 权限".into()),
        s if !(200..300).contains(&s) => return Err(format!("MiniMax 查询失败（{s}）")),
        _ => {}
    }

    let doc: Value = serde_json::from_str(&resp.body)
        .map_err(|_| "MiniMax 返回了无法识别的数据".to_string())?;
    parse_quota(&doc)
}

pub fn parse_quota(root: &Value) -> Result<MiniMaxQuotaResult, String> {
    if !root.is_object() {
        return Err("MiniMax 返回格式不正确".into());
    }
    if let Some(base_resp) = root.get("base_resp").and_then(|v| v.as_object()) {
        if let Some(code) = base_resp.get("status_code").and_then(|v| v.as_i64()) {
            if code != 0 {
                let msg = base_resp
                    .get("status_msg")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                return Err(if msg.trim().is_empty() {
                    "MiniMax 返回错误，请检查 M Plan 订阅 Key".into()
                } else {
                    format!("MiniMax：{msg}")
                });
            }
        }
    }

    let container = if root.get("model_remains").is_some() {
        root
    } else {
        root.get("data").filter(|d| d.is_object()).unwrap_or(root)
    };

    let models = container
        .get("model_remains")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "MiniMax 返回中没有 M Plan 额度".to_string())?;

    let model = models
        .iter()
        .find(|m| {
            m.get("model_name")
                .and_then(|v| v.as_str())
                .map(|s| s.eq_ignore_ascii_case("general"))
                .unwrap_or(false)
        })
        .unwrap_or(&models[0]);

    let five_h = parse_window(model, "current_interval_", "end_time");
    let weekly = parse_window(model, "current_weekly_", "weekly_end_time");
    if five_h.is_none() && weekly.is_none() {
        return Err("MiniMax 返回中没有可用的额度窗口".into());
    }

    let plan_name = container
        .get("current_subscribe_title")
        .or_else(|| container.get("plan_name"))
        .or_else(|| model.get("current_subscribe_title"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    Ok(MiniMaxQuotaResult {
        five_hour: five_h,
        weekly,
        plan_name,
    })
}

fn parse_window(model: &Value, prefix: &str, reset_key: &str) -> Option<MiniMaxQuotaWindow> {
    let total = get_i64(model, &format!("{prefix}total_count"));
    let remaining = get_i64(model, &format!("{prefix}usage_count"))
        .or_else(|| get_i64(model, &format!("{prefix}remaining_count")))
        .or_else(|| get_i64(model, &format!("{prefix}remains_count")));

    let pct = get_i64(model, &format!("{prefix}remaining_percent")).or_else(|| {
        match (total, remaining) {
            (Some(t), Some(r)) if t > 0 => Some(((r as f64) * 100.0 / (t as f64)).round() as i64),
            _ => None,
        }
    })?;

    let reset = get_i64(model, reset_key).and_then(|v| {
        if v <= 0 {
            None
        } else if v > 1_000_000_000_000 {
            Some(v / 1000)
        } else {
            Some(v)
        }
    });

    Some(MiniMaxQuotaWindow {
        remaining_percent: (pct as i32).clamp(0, 100),
        resets_at: reset,
    })
}

fn get_i64(obj: &Value, key: &str) -> Option<i64> {
    let v = obj.get(key)?;
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}
