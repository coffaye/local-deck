use crate::settings::user_profile;
use serde_json::Value;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct AntigravityWindow {
    pub remaining_percent: i32,
    pub window_minutes: i32,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct AntigravityGroup {
    pub id: String,
    pub short_name: String,
    pub five_hour: Option<AntigravityWindow>,
    pub weekly: Option<AntigravityWindow>,
}

#[derive(Debug, Clone)]
pub struct AntigravityQuotaResult {
    pub groups: Vec<AntigravityGroup>,
    pub plan_type: Option<String>,
    pub source: String,
}

pub fn find_agy_executable(configured_path: &str) -> Option<PathBuf> {
    let mut candidates = Vec::<PathBuf>::new();
    let trimmed = configured_path.trim().trim_matches('"');
    if !trimmed.is_empty() {
        candidates.push(PathBuf::from(trimmed));
    }

    let profile = user_profile();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let local = PathBuf::from(&local);
        candidates.push(local.join("agy").join("bin").join("agy.exe"));
        candidates.push(local.join("Programs").join("Antigravity").join("agy.exe"));
        candidates.push(local.join("Programs").join("Antigravity").join("bin").join("agy.exe"));
        candidates.push(local.join("Antigravity").join("agy.exe"));
        candidates.push(local.join("Google").join("Antigravity").join("agy.exe"));
    }

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(';').filter(|s| !s.trim().is_empty()) {
            let d = PathBuf::from(dir.trim());
            candidates.push(d.join("agy.exe"));
            candidates.push(d.join("agy.cmd"));
            candidates.push(d.join("agy.bat"));
        }
    }

    candidates.push(profile.join(".local").join("bin").join("agy.exe"));
    candidates.push(profile.join(".gemini").join("antigravity").join("bin").join("agy.exe"));
    if let Ok(roaming) = std::env::var("APPDATA") {
        candidates.push(PathBuf::from(roaming).join("npm").join("agy.cmd"));
    }

    candidates.into_iter().find(|p| p.is_file())
}

pub fn get_quota(configured_path: &str) -> Result<AntigravityQuotaResult, String> {
    let exe = find_agy_executable(configured_path)
        .ok_or_else(|| "未检测到 agy CLI，请在设置中指定路径".to_string())?;

    let is_script = exe
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        .unwrap_or(false);

    let mut cmd = if is_script {
        let mut c = Command::new("cmd.exe");
        c.raw_arg(format!(
            "/d /c \"\"{}\" -p /usage --output-format json --print-timeout 12s\"",
            exe.display()
        ));
        c
    } else {
        let mut c = Command::new(&exe);
        c.args(["-p", "/usage", "--output-format", "json", "--print-timeout", "12s"]);
        c
    };

    let mut child = cmd
        .current_dir(user_profile())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动 agy 失败（{e}）"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<(String, String)>();

    std::thread::spawn(move || {
        use std::io::Read;
        let mut out = String::new();
        let mut err = String::new();
        if let Some(mut s) = stdout {
            let _ = s.read_to_string(&mut out);
        }
        if let Some(mut s) = stderr {
            let _ = s.read_to_string(&mut err);
        }
        let _ = tx.send((out, err));
    });

    let (out, err) = match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(pair) => {
            let _ = child.wait();
            pair
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("agy 查询超时".into());
        }
    };

    if out.trim().is_empty() {
        let low = err.to_ascii_lowercase();
        if low.contains("login") || low.contains("auth") || low.contains("sign in") {
            return Err("agy 尚未登录，请先在终端运行 agy 登录".into());
        }
        return Err("agy 未输出额度数据".into());
    }

    parse_agy_output(&out).ok_or_else(|| "agy 未返回可识别的额度数据".to_string())
}

pub fn parse_agy_output(raw: &str) -> Option<AntigravityQuotaResult> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val = try_parse_json(trimmed)?;
    parse_json_root(&val)
}

fn try_parse_json(text: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        return Some(v);
    }
    for line in text.lines().rev() {
        let l = line.trim();
        if l.starts_with('{') && l.ends_with('}') {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                return Some(v);
            }
        }
    }
    None
}

pub fn parse_json_root(root: &Value) -> Option<AntigravityQuotaResult> {
    if !root.is_object() {
        return None;
    }
    if root
        .get("status")
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("ERROR"))
        .unwrap_or(false)
        && root.get("groups").is_none()
        && root.get("buckets").is_none()
    {
        return None;
    }

    let plan = extract_plan(root);

    if let Some(cmd_data) = root.get("command").and_then(|c| c.get("data")) {
        if let Some(res) = parse_quota_object(cmd_data, plan.clone()) {
            return Some(res);
        }
    }
    if let Some(so) = root.get("structured_output") {
        if let Some(res) = parse_quota_object(so, plan.clone()) {
            return Some(res);
        }
    }
    if let Some(resp) = root.get("response") {
        if resp.is_object() {
            if let Some(res) = parse_quota_object(resp, plan.clone()) {
                return Some(res);
            }
        } else if let Some(text) = resp.as_str() {
            if let Some(inner) = try_parse_json(text.trim()) {
                if let Some(res) = parse_json_root(&inner) {
                    return Some(res);
                }
            }
            if let Some(res) = parse_text_output(text, plan.clone()) {
                return Some(res);
            }
        }
    }
    for key in ["data", "result"] {
        if let Some(sub) = root.get(key) {
            if let Some(res) = parse_quota_object(sub, plan.clone()) {
                return Some(res);
            }
        }
    }
    parse_quota_object(root, plan)
}

fn parse_quota_object(obj: &Value, inherited_plan: Option<String>) -> Option<AntigravityQuotaResult> {
    if !obj.is_object() {
        return None;
    }
    let plan = extract_plan(obj).or(inherited_plan);

    if let Some(groups) = obj.get("groups").and_then(|v| v.as_array()) {
        let mut parsed_groups = Vec::new();
        for g in groups {
            let Some(buckets) = g.get("buckets").and_then(|v| v.as_array()) else {
                continue;
            };
            let wins: Vec<AntigravityWindow> = buckets.iter().filter_map(parse_bucket).collect();
            if wins.is_empty() {
                continue;
            }
            let display = g
                .get("displayName")
                .or_else(|| g.get("name"))
                .or_else(|| g.get("groupId"))
                .and_then(|v| v.as_str())
                .unwrap_or("Gemini Models");
            let (id, short_name) = classify_group(display, buckets);
            let (five_h, weekly) = split_windows(wins);
            parsed_groups.push(AntigravityGroup {
                id,
                short_name,
                five_hour: five_h,
                weekly,
            });
        }
        if !parsed_groups.is_empty() {
            // Ensure GEMINI comes first, CLAUDE second.
            parsed_groups.sort_by_key(|g| if g.id == "gemini" { 0 } else if g.id == "claude" { 1 } else { 2 });
            return Some(AntigravityQuotaResult {
                groups: parsed_groups,
                plan_type: plan,
                source: "AGY-CLI".into(),
            });
        }
    }

    for key in ["buckets", "quotas", "quotaBuckets", "windows"] {
        if let Some(arr) = obj.get(key).and_then(|v| v.as_array()) {
            let wins: Vec<AntigravityWindow> = arr.iter().filter_map(parse_bucket).collect();
            if !wins.is_empty() {
                let (five_h, weekly) = split_windows(wins);
                return Some(AntigravityQuotaResult {
                    groups: vec![AntigravityGroup {
                        id: "gemini".into(),
                        short_name: "GEMINI".into(),
                        five_hour: five_h,
                        weekly,
                    }],
                    plan_type: plan,
                    source: "AGY-CLI".into(),
                });
            }
        }
    }
    None
}

fn classify_group(display: &str, buckets: &[Value]) -> (String, String) {
    let lower = display.to_ascii_lowercase();
    if lower.contains("gemini") {
        return ("gemini".into(), "GEMINI".into());
    }
    if lower.contains("claude") || lower.contains("gpt") || lower.contains("3p") {
        return ("claude".into(), "CLAUDE".into());
    }
    for b in buckets {
        let id = b
            .get("id")
            .or_else(|| b.get("bucketId"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if id.contains("gemini") {
            return ("gemini".into(), "GEMINI".into());
        }
        if id.contains("3p") || id.contains("claude") || id.contains("gpt") {
            return ("claude".into(), "CLAUDE".into());
        }
    }
    (lower, display.chars().take(8).collect::<String>().to_ascii_uppercase())
}

fn split_windows(mut wins: Vec<AntigravityWindow>) -> (Option<AntigravityWindow>, Option<AntigravityWindow>) {
    let mut five_h = None;
    let mut weekly = None;
    wins.sort_by_key(|w| if w.window_minutes > 0 { w.window_minutes } else { i32::MAX });
    for w in wins {
        if w.window_minutes > 0 && w.window_minutes <= 600 && five_h.is_none() {
            five_h = Some(w);
        } else if w.window_minutes >= 1440 && weekly.is_none() {
            weekly = Some(w);
        } else if five_h.is_none() {
            five_h = Some(w);
        } else if weekly.is_none() {
            weekly = Some(w);
        }
    }
    (five_h, weekly)
}

fn parse_bucket(item: &Value) -> Option<AntigravityWindow> {
    if !item.is_object() {
        return None;
    }
    let remaining_pct = if let Some(frac) = item
        .get("remainingFraction")
        .or_else(|| item.get("remaining_fraction"))
        .and_then(|v| v.as_f64())
    {
        (frac.clamp(0.0, 1.0) * 100.0).round() as i32
    } else if let Some(pct) = item
        .get("remainingPercent")
        .or_else(|| item.get("remaining_percent"))
        .and_then(|v| v.as_f64())
    {
        pct.clamp(0.0, 100.0).round() as i32
    } else if let Some(used) = item
        .get("usedPercent")
        .or_else(|| item.get("used_percent"))
        .and_then(|v| v.as_f64())
    {
        100 - used.clamp(0.0, 100.0).round() as i32
    } else {
        return None;
    };

    let mins = parse_window_minutes(item);
    let resets_at = parse_reset_unix(item);
    Some(AntigravityWindow {
        remaining_percent: remaining_pct.clamp(0, 100),
        window_minutes: mins,
        resets_at,
    })
}

fn parse_window_minutes(item: &Value) -> i32 {
    for k in ["windowMinutes", "windowDurationMins", "window_minutes"] {
        if let Some(m) = item.get(k).and_then(|v| v.as_i64()) {
            if m > 0 {
                return m as i32;
            }
        }
    }
    let hint = [
        item.get("window").and_then(|v| v.as_str()).unwrap_or(""),
        item.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        item.get("bucketId").and_then(|v| v.as_str()).unwrap_or(""),
        item.get("displayName").and_then(|v| v.as_str()).unwrap_or(""),
        item.get("name").and_then(|v| v.as_str()).unwrap_or(""),
    ]
    .join(" ")
    .to_ascii_lowercase();

    if hint.contains("5h") || hint.contains("five hour") || hint.contains("5 hour") || hint.contains("5-hour") {
        return 300;
    }
    if hint.contains("7d") || hint.contains("week") || hint.contains("7 day") {
        return 10080;
    }
    if hint.contains("24h") || hint.contains("daily") || hint.contains("1d") {
        return 1440;
    }
    0
}

fn parse_reset_unix(item: &Value) -> Option<i64> {
    for k in ["resetTime", "reset_time", "resetsAt", "resets_at", "reset_at"] {
        let Some(v) = item.get(k) else { continue };
        if let Some(n) = v.as_i64() {
            let norm = if n > 1_000_000_000_000 { n / 1000 } else { n };
            return if norm > 0 { Some(norm) } else { None };
        }
        if let Some(s) = v.as_str() {
            if let Ok(n) = s.trim().parse::<i64>() {
                let norm = if n > 1_000_000_000_000 { n / 1000 } else { n };
                return if norm > 0 { Some(norm) } else { None };
            }
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s.trim()) {
                let ts = dt.timestamp();
                return if ts > 0 { Some(ts) } else { None };
            }
        }
    }
    None
}

fn parse_text_output(text: &str, plan: Option<String>) -> Option<AntigravityQuotaResult> {
    let mut gem_5h = None;
    let mut gem_7d = None;
    let mut claude_5h = None;
    let mut claude_7d = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        let Some(pct) = extract_percent(line) else { continue };
        let lower = line.to_ascii_lowercase();
        let reset = extract_iso_unix(line);
        let is_claude = lower.contains("claude") || lower.contains("gpt");
        let is_weekly = lower.contains("week") || lower.contains("7d") || lower.contains("7 day");
        let win = AntigravityWindow {
            remaining_percent: pct,
            window_minutes: if is_weekly { 10080 } else { 300 },
            resets_at: reset,
        };
        if is_claude {
            if is_weekly {
                claude_7d.get_or_insert(win);
            } else {
                claude_5h.get_or_insert(win);
            }
        } else if is_weekly {
            gem_7d.get_or_insert(win);
        } else {
            gem_5h.get_or_insert(win);
        }
    }

    let mut groups = Vec::new();
    if gem_5h.is_some() || gem_7d.is_some() {
        groups.push(AntigravityGroup {
            id: "gemini".into(),
            short_name: "GEMINI".into(),
            five_hour: gem_5h,
            weekly: gem_7d,
        });
    }
    if claude_5h.is_some() || claude_7d.is_some() {
        groups.push(AntigravityGroup {
            id: "claude".into(),
            short_name: "CLAUDE".into(),
            five_hour: claude_5h,
            weekly: claude_7d,
        });
    }
    if groups.is_empty() {
        return None;
    }
    Some(AntigravityQuotaResult {
        groups,
        plan_type: plan,
        source: "AGY-CLI".into(),
    })
}

fn extract_percent(line: &str) -> Option<i32> {
    let idx = line.find('%')?;
    let prefix = &line[..idx];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse::<i32>().ok().map(|n| n.clamp(0, 100))
}

fn extract_iso_unix(line: &str) -> Option<i64> {
    for tok in line.split(|c: char| c.is_whitespace() || c == '\t' || c == '(' || c == ')') {
        if tok.len() >= 19 && tok.contains('T') {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(tok) {
                let ts = dt.timestamp();
                return if ts > 0 { Some(ts) } else { None };
            }
        }
    }
    None
}

fn extract_plan(obj: &Value) -> Option<String> {
    for k in ["planType", "plan_type", "plan", "tier"] {
        if let Some(s) = obj.get(k).and_then(|v| v.as_str()) {
            let low = s.to_ascii_lowercase();
            if low.contains("ultra") {
                return Some("ULTRA".into());
            }
            if low.contains("pro") {
                return Some("PRO".into());
            }
            if low.contains("plus") {
                return Some("PLUS".into());
            }
            if low.contains("enterprise") {
                return Some("ENT".into());
            }
            if low.contains("free") {
                return Some("FREE".into());
            }
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.chars().take(8).collect::<String>().to_ascii_uppercase());
            }
        }
    }
    None
}
