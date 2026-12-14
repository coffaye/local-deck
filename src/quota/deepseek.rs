use crate::http;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct DeepSeekBalanceResult {
    pub is_available: bool,
    pub currency: String,
    pub total_balance: f64,
    pub granted_balance: f64,
    pub topped_up_balance: f64,
}

pub fn get_balance(api_key: &str) -> Result<DeepSeekBalanceResult, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("未配置 DeepSeek 密钥".into());
    }
    let auth = format!("Bearer {key}");
    let resp = http::get_json(
        "https://api.deepseek.com/user/balance",
        &[
            ("Authorization", auth.as_str()),
            ("Accept", "application/json"),
            ("User-Agent", "LocalDeck/2.0"),
        ],
        12_000,
    )
    .map_err(|e| match e {
        http::HttpError::Timeout => "连接 DeepSeek 超时".to_string(),
        _ => "无法连接 DeepSeek".to_string(),
    })?;

    match resp.status {
        401 | 403 => return Err("密钥无效或无权限".into()),
        429 => return Err("请求过于频繁，请稍后再试".into()),
        s if !(200..300).contains(&s) => return Err(format!("DeepSeek 返回 {s}")),
        _ => {}
    }

    let doc: Value = serde_json::from_str(&resp.body)
        .map_err(|_| "DeepSeek 返回了未知格式".to_string())?;
    parse_balance(&doc)
}

pub fn parse_balance(root: &Value) -> Result<DeepSeekBalanceResult, String> {
    let infos = root
        .get("balance_infos")
        .and_then(|v| v.as_array())
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "DeepSeek 未返回余额".to_string())?;

    let selected = infos
        .iter()
        .find(|i| {
            i.get("currency")
                .and_then(|v| v.as_str())
                .map(|c| c.eq_ignore_ascii_case("CNY"))
                .unwrap_or(false)
        })
        .unwrap_or(&infos[0]);

    let currency = selected
        .get("currency")
        .and_then(|v| v.as_str())
        .unwrap_or("CNY")
        .to_ascii_uppercase();
    let total = parse_num(selected, "total_balance");
    let granted = parse_num(selected, "granted_balance");
    let topped = parse_num(selected, "topped_up_balance");
    let is_available = root
        .get("is_available")
        .and_then(|v| v.as_bool())
        .unwrap_or(total > 0.0);

    Ok(DeepSeekBalanceResult {
        is_available,
        currency,
        total_balance: total,
        granted_balance: granted,
        topped_up_balance: topped,
    })
}

fn parse_num(obj: &Value, key: &str) -> f64 {
    let Some(v) = obj.get(key) else { return 0.0 };
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .unwrap_or(0.0)
}

pub fn format_amount(v: f64) -> String {
    format!("{:.2}", v)
}
