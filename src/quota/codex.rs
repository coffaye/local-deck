use crate::http;
use crate::settings::{user_profile, AppPaths};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct CodexQuotaWindow {
    pub used_percent: i32,
    pub window_minutes: i32,
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct CodexQuotaResult {
    pub primary: Option<CodexQuotaWindow>,
    pub secondary: Option<CodexQuotaWindow>,
    pub plan_type: Option<String>,
    pub reset_credits: Option<i32>,
    pub source: String,
    pub is_stale: bool,
    pub note: Option<String>,
}

pub fn find_codex_executable(configured_path: &str) -> Option<PathBuf> {
    let mut candidates = Vec::<PathBuf>::new();
    let trimmed = configured_path.trim().trim_matches('"');
    if !trimmed.is_empty() {
        candidates.push(PathBuf::from(trimmed));
    }

    let profile = user_profile();
    let codex_home = AppPaths::codex_home();
    candidates.push(codex_home.join(".sandbox-bin").join("codex.exe"));

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        candidates.push(local.join("OpenAI").join("Codex").join("bin").join("codex.exe"));
        candidates.push(local.join("Programs").join("OpenAI").join("Codex").join("codex.exe"));
        candidates.push(local.join("Programs").join("Codex").join("codex.exe"));
    }

    if let Ok(pf) = std::env::var("ProgramFiles") {
        let wa = PathBuf::from(pf).join("WindowsApps");
        if let Ok(rd) = fs::read_dir(&wa) {
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.starts_with("OpenAI.Codex_"))
                        .unwrap_or(false)
                })
                .collect();
            dirs.sort();
            dirs.reverse();
            for d in dirs {
                candidates.push(d.join("app").join("resources").join("codex.exe"));
            }
        }
    }

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(';').filter(|s| !s.trim().is_empty()) {
            candidates.push(PathBuf::from(dir.trim()).join("codex.exe"));
        }
    }
    candidates.push(profile.join(".local").join("bin").join("codex.exe"));

    candidates.into_iter().find(|p| p.is_file())
}

pub fn get_quota(configured_path: &str) -> Result<CodexQuotaResult, String> {
    let mut errors = Vec::<String>::new();

    if let Some(exe) = find_codex_executable(configured_path) {
        match read_with_app_server(&exe) {
            Ok(Some(res)) => return Ok(res),
            Ok(None) => errors.push("app-server 未返回数据".into()),
            Err(e) => errors.push(e),
        }
    } else {
        errors.push("未找到 Codex CLI".into());
    }

    match read_with_http() {
        Ok(Some(res)) => return Ok(res),
        Ok(None) => errors.push("额度接口不可用".into()),
        Err(e) => errors.push(e),
    }

    if let Some(res) = read_from_rollout_logs() {
        return Ok(res);
    }
    errors.push("没有本地额度记录".into());

    let summary: Vec<String> = errors.into_iter().take(2).collect();
    Err(format!("未能读取 Codex 额度：{}", summary.join(" / ")))
}

fn read_with_app_server(exe: &Path) -> Result<Option<CodexQuotaResult>, String> {
    let mut child = Command::new(exe)
        .args(["-s", "read-only", "-a", "never", "app-server"])
        .current_dir(user_profile())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("app-server 启动失败（{e}）"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let msgs = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"local-deck","title":"LocalDeck","version":"2.0.0"},"capabilities":{"experimentalApi":true}}}"#,
            r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"account/read","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"account/rateLimits/read","params":{"excludeResetCreditDetails":true}}"#,
        ];
        for m in msgs {
            let _ = writeln!(stdin, "{m}");
        }
        let _ = stdin.flush();
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "app-server 无输出管道".to_string())?;
    let (tx, rx) = std::sync::mpsc::channel::<Option<CodexQuotaResult>>();

    std::thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if val.get("id").and_then(|v| v.as_i64()) != Some(3) {
                    continue;
                }
                if val.get("error").is_some() {
                    let _ = tx.send(None);
                    return;
                }
                if let Some(result) = val.get("result") {
                    let _ = tx.send(parse_app_server_result(result));
                    return;
                }
            }
        }
        let _ = tx.send(None);
    });

    let res = match rx.recv_timeout(Duration::from_secs(12)) {
        Ok(r) => Ok(r),
        Err(_) => Err("app-server 响应超时".into()),
    };
    let _ = child.kill();
    let _ = child.wait();
    res
}

fn read_with_http() -> Result<Option<CodexQuotaResult>, String> {
    let auth_path = AppPaths::codex_home().join("auth.json");
    if !auth_path.is_file() {
        return Err("未找到 Codex 登录信息".into());
    }
    let raw = fs::read_to_string(&auth_path).map_err(|_| "Codex 登录信息不可读".to_string())?;
    let doc: Value = serde_json::from_str(&raw).map_err(|_| "Codex 登录信息不可读".to_string())?;
    let tokens = doc
        .get("tokens")
        .ok_or_else(|| "Codex 登录信息不完整".to_string())?;
    let access_token = tokens
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if access_token.is_empty() {
        return Err("Codex 尚未登录".into());
    }
    let account_id = tokens
        .get("account_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    let auth_header = format!("Bearer {access_token}");
    let mut headers = vec![
        ("Authorization", auth_header.as_str()),
        ("Accept", "application/json"),
        ("User-Agent", "LocalDeck/2.0"),
    ];
    if !account_id.is_empty() {
        headers.push(("ChatGPT-Account-Id", account_id));
    }

    let resp = http::get_json("https://chatgpt.com/backend-api/wham/usage", &headers, 12_000)
        .map_err(|e| format!("额度接口异常（{e}）"))?;
    if resp.status == 401 {
        return Err("Codex 登录已过期，请重新登录".into());
    }
    if !(200..300).contains(&resp.status) {
        return Err(format!("额度接口返回 {}", resp.status));
    }
    let body: Value =
        serde_json::from_str(&resp.body).map_err(|_| "额度接口返回了未知格式".to_string())?;
    Ok(parse_http_result(&body))
}

fn read_from_rollout_logs() -> Option<CodexQuotaResult> {
    let home = AppPaths::codex_home();
    let mut files = Vec::<(SystemTime, PathBuf)>::new();
    for dir_name in ["sessions", "archived_sessions"] {
        collect_rollout_files(&home.join(dir_name), &mut files, 0);
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let start = Instant::now();
    for (_, path) in files.into_iter().take(12) {
        if start.elapsed() > Duration::from_secs(4) {
            break;
        }
        if let Some(res) = try_read_rollout_tail(&path) {
            return Some(res);
        }
    }
    None
}

fn collect_rollout_files(dir: &Path, out: &mut Vec<(SystemTime, PathBuf)>, depth: usize) {
    if depth > 5 || !dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_rollout_files(&p, out, depth + 1);
        } else if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                let mtime = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                out.push((mtime, p));
            }
        }
    }
}

fn try_read_rollout_tail(path: &Path) -> Option<CodexQuotaResult> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let take = len.min(4 * 1024 * 1024) as usize;
    f.seek(SeekFrom::End(-(take as i64))).ok()?;
    let mut buf = vec![0u8; take];
    let n = f.read(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    let now_unix = crate::quota::now_unix();
    for line in text.lines().rev() {
        let trimmed = line.trim();
        if trimmed.len() < 20 || !trimmed.contains("\"rate_limits\"") {
            continue;
        }
        if let Some(parsed) = parse_rollout_line(trimmed, now_unix) {
            return Some(parsed);
        }
    }
    None
}

fn find_window_minutes(win: &Value) -> Option<i32> {
    for key in ["windowDurationMins", "window_minutes", "windowMinutes"] {
        if let Some(m) = win.get(key).and_then(|v| v.as_i64()) {
            if m > 0 {
                return Some(m as i32);
            }
        }
    }
    for key in ["limit_window_seconds", "windowSeconds"] {
        if let Some(s) = win.get(key).and_then(|v| v.as_i64()) {
            if s > 0 {
                return Some(((s as f64) / 60.0).round().max(1.0) as i32);
            }
        }
    }
    None
}

fn parse_window(parent: &Value, prop: &str) -> Option<CodexQuotaWindow> {
    let win = parent.get(prop)?;
    if !win.is_object() {
        return None;
    }
    let used = win
        .get("usedPercent")
        .and_then(|v| v.as_f64())
        .or_else(|| win.get("used_percent").and_then(|v| v.as_f64()));
    let mins = find_window_minutes(win);
    let mut reset_at = None;
    for key in ["resetsAt", "resets_at", "reset_at"] {
        if let Some(epoch) = win.get(key).and_then(|v| v.as_i64()) {
            if epoch > 0 {
                reset_at = Some(epoch);
                break;
            }
        }
    }
    if used.is_none() && mins.is_none() && reset_at.is_none() {
        return None;
    }
    Some(CodexQuotaWindow {
        used_percent: used.unwrap_or(0.0).clamp(0.0, 100.0).round() as i32,
        window_minutes: mins.unwrap_or(0),
        resets_at: reset_at,
    })
}

fn build_result(
    first: Option<CodexQuotaWindow>,
    second: Option<CodexQuotaWindow>,
    plan_type: Option<String>,
    reset_credits: Option<i32>,
    source: &str,
    stale: bool,
    note: Option<String>,
) -> Option<CodexQuotaResult> {
    let mut wins: Vec<CodexQuotaWindow> = [first, second].into_iter().flatten().collect();
    if wins.is_empty() {
        return None;
    }
    wins.sort_by_key(|w| if w.window_minutes <= 0 { i32::MAX } else { w.window_minutes });
    let primary = Some(wins.remove(0));
    let secondary = if wins.is_empty() { None } else { Some(wins.remove(0)) };
    Some(CodexQuotaResult {
        primary,
        secondary,
        plan_type,
        reset_credits,
        source: source.into(),
        is_stale: stale,
        note,
    })
}

pub fn parse_app_server_result(result: &Value) -> Option<CodexQuotaResult> {
    let snapshot = if let Some(by_id) = result.get("rateLimitsByLimitId").and_then(|v| v.as_object()) {
        by_id.get("codex").or_else(|| by_id.values().next())?
    } else {
        result.get("rateLimits")?
    };
    if !snapshot.is_object() {
        return None;
    }
    let primary = parse_window(snapshot, "primary");
    let secondary = parse_window(snapshot, "secondary");
    let plan = snapshot.get("planType").and_then(|v| v.as_str()).map(str::to_string);
    let credits = result
        .get("rateLimitResetCredits")
        .and_then(|c| c.get("availableCount"))
        .and_then(|v| v.as_i64())
        .map(|c| c as i32);
    let reached = snapshot
        .get("rateLimitReachedType")
        .and_then(|v| v.as_str())
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    build_result(
        primary,
        secondary,
        plan,
        credits,
        "APP-SERVER",
        false,
        if reached { Some("当前窗口已触发限额".into()) } else { None },
    )
}

pub fn parse_http_result(root: &Value) -> Option<CodexQuotaResult> {
    let rate_limit = root.get("rate_limit")?;
    if !rate_limit.is_object() {
        return None;
    }
    let primary = parse_window(rate_limit, "primary_window");
    let secondary = parse_window(rate_limit, "secondary_window");
    let plan = root.get("plan_type").and_then(|v| v.as_str()).map(str::to_string);
    let credits = root
        .get("rate_limit_reset_credits")
        .and_then(|c| c.get("available_count"))
        .and_then(|v| v.as_i64())
        .map(|c| c as i32);
    let reached = rate_limit
        .get("limit_reached")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    build_result(
        primary,
        secondary,
        plan,
        credits,
        "HTTP",
        false,
        if reached { Some("当前窗口已触发限额".into()) } else { None },
    )
}

pub fn parse_rollout_line(line: &str, now_unix: i64) -> Option<CodexQuotaResult> {
    let root: Value = serde_json::from_str(line).ok()?;
    let payload = root.get("payload")?;
    if payload.get("type").and_then(|v| v.as_str()) != Some("token_count") {
        return None;
    }
    let rl = payload.get("rate_limits")?;
    if !rl.is_object() {
        return None;
    }
    let primary = parse_window(rl, "primary");
    let secondary = parse_window(rl, "secondary");
    let plan = rl.get("plan_type").and_then(|v| v.as_str()).map(str::to_string);
    let ts_unix = root
        .get("timestamp")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp())
        .unwrap_or(now_unix);
    let stale = now_unix - ts_unix > 900;
    build_result(
        primary,
        secondary,
        plan,
        None,
        "本地记录",
        stale,
        if stale { Some("本地快照，可能已过期".into()) } else { None },
    )
}
