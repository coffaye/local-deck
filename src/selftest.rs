use crate::dpapi;
use crate::hardware::{format_rate, SystemSampler};
use crate::quota::{antigravity, claude, codex, deepseek, format_reset, minimax, now_unix};
use crate::settings::AppPaths;
use serde_json::Value;
use std::fs;
use std::time::Duration;

pub fn run() -> bool {
    let mut lines = Vec::<String>::new();
    let mut failures = 0usize;

    let mut check = |name: &str, ok: bool| {
        lines.push(format!("{}  {}", if ok { "PASS" } else { "FAIL" }, name));
        if !ok {
            failures += 1;
        }
    };

    // 1. DPAPI roundtrip (uses exact "LocalDeck.credential.v1" entropy)
    let dpapi_ok = dpapi::protect("sk-localdeck-selftest-0123456789")
        .and_then(|enc| {
            let dec = dpapi::unprotect(&enc)?;
            Ok(enc != "sk-localdeck-selftest-0123456789" && dec == "sk-localdeck-selftest-0123456789")
        })
        .unwrap_or(false);
    check("DPAPI roundtrip", dpapi_ok);

    // 2. Byte rate formatting
    check(
        "byte rate formatting",
        format_rate(188.0).contains("B/s")
            && format_rate(1536.0).contains("KB/s")
            && format_rate(3.0 * 1024.0 * 1024.0).contains("MB/s"),
    );

    // 3. Codex app-server parse
    let codex_as: Value = serde_json::from_str(
        r#"{"id":3,"result":{"rateLimits":{"limitId":"codex","planType":"plus","primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":1795068206},"secondary":{"usedPercent":0,"windowDurationMins":10080,"resetsAt":1795663497}},"rateLimitsByLimitId":{"codex":{"limitId":"codex","planType":"plus","primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":1795068206},"secondary":{"usedPercent":0,"windowDurationMins":10080,"resetsAt":1795663497}}},"rateLimitResetCredits":{"availableCount":2}}}"#,
    )
    .unwrap();
    let parsed_as = codex::parse_app_server_result(&codex_as["result"]);
    check(
        "Codex app-server parse",
        parsed_as.as_ref().map_or(false, |p| {
            p.primary.as_ref().map(|w| (w.used_percent, w.window_minutes)) == Some((100, 300))
                && p.secondary.as_ref().map(|w| w.used_percent) == Some(0)
                && p.reset_credits == Some(2)
                && p.plan_type.as_deref() == Some("plus")
        }),
    );

    // 4. Codex HTTP parse
    let codex_http: Value = serde_json::from_str(
        r#"{"plan_type":"plus","rate_limit":{"allowed":false,"limit_reached":true,"primary_window":{"used_percent":100,"limit_window_seconds":18000,"reset_at":1795068206},"secondary_window":{"used_percent":0,"limit_window_seconds":604800,"reset_at":1795663497}},"rate_limit_reset_credits":{"available_count":2}}"#,
    )
    .unwrap();
    let parsed_http = codex::parse_http_result(&codex_http);
    check(
        "Codex HTTP parse",
        parsed_http.as_ref().map_or(false, |p| {
            p.primary.as_ref().map(|w| w.window_minutes) == Some(300)
                && p.secondary.as_ref().map(|w| w.window_minutes) == Some(10080)
                && p.reset_credits == Some(2)
        }),
    );

    // 5. Codex rollout parse
    let rollout_line = r#"{"timestamp":"2026-11-19T02:29:10.092Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":99.0,"window_minutes":300,"resets_at":1795068206},"secondary":{"used_percent":79.0,"window_minutes":10080,"resets_at":1795056891},"plan_type":"plus"}}}"#;
    let parsed_rollout = codex::parse_rollout_line(rollout_line, now_unix());
    check(
        "Codex rollout parse",
        parsed_rollout.as_ref().map_or(false, |p| {
            p.primary.as_ref().map(|w| w.used_percent) == Some(99)
                && p.secondary.as_ref().map(|w| w.used_percent) == Some(79)
                && p.source == "本地记录"
        }),
    );

    // 6. DeepSeek balance parse
    let ds_json: Value = serde_json::from_str(
        r#"{"is_available":true,"balance_infos":[{"currency":"CNY","total_balance":"12.48","granted_balance":"2.00","topped_up_balance":"10.48"}]}"#,
    )
    .unwrap();
    let ds = deepseek::parse_balance(&ds_json);
    check(
        "DeepSeek balance parse",
        ds.as_ref().map_or(false, |p| {
            (p.total_balance - 12.48).abs() < 0.001
                && (p.granted_balance - 2.0).abs() < 0.001
                && (p.topped_up_balance - 10.48).abs() < 0.001
                && p.currency == "CNY"
                && p.is_available
        }),
    );

    // 7. Claude usage parse
    let cl_json: Value = serde_json::from_str(
        r#"{"balance":76.18474267,"isValid":true,"mode":"unrestricted","remaining":76.18474267,"unit":"USD","usage":{"today":{"actual_cost":0.8874935744,"cost":5.91662383}}}"#,
    )
    .unwrap();
    let cl = claude::parse_usage(&cl_json, "https://api.aijws.com/v1/usage");
    check(
        "Claude usage parse",
        cl.as_ref().map_or(false, |p| {
            p.is_valid
                && (p.balance - 76.18474267).abs() < 0.0001
                && (p.today_cost - 0.8874935744).abs() < 0.0001
                && p.currency == "USD"
        }),
    );

    // 8. Claude URL normalization
    check(
        "Claude config URL normalization",
        claude::normalize_query_url("https://api.aijws.com").as_deref()
            == Some("https://api.aijws.com/v1/usage")
            && claude::normalize_query_url("https://api.aijws.com/v1").as_deref()
                == Some("https://api.aijws.com/v1/usage"),
    );

    // 9. Codex reset formatting
    let now = now_unix();
    check(
        "Codex reset formatting",
        format_reset(Some(now + 6 * 86400 + 3600), now) == "6天后"
            && format_reset(Some(now + 38 * 60 + 30), now) == "38分后",
    );

    // 10. Antigravity dual-group command.data JSON parse
    let agy_json = r#"{"conversation_id":"","status":"SUCCESS","response":"Gemini Models\tWeekly Limit Remaining\t96%\t2026-12-04T10:47:19Z\n","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.9631,"reset_time":"2026-12-04T10:47:19Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0.85,"reset_time":"2026-11-27T15:47:19Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"},{"id":"3p-5h","window":"5h","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}"#;
    let agy = antigravity::parse_agy_output(agy_json);
    check(
        "Antigravity dual-group command.data parse",
        agy.as_ref().map_or(false, |p| {
            p.groups.len() == 2
                && p.groups[0].short_name == "GEMINI"
                && p.groups[0].five_hour.as_ref().map(|w| w.remaining_percent) == Some(85)
                && p.groups[0].weekly.as_ref().map(|w| w.remaining_percent) == Some(96)
                && p.groups[1].short_name == "CLAUDE"
                && p.groups[1].five_hour.as_ref().map(|w| (w.remaining_percent, w.resets_at))
                    == Some((100, None))
        }),
    );

    // 11. Antigravity error envelope returns None
    check(
        "Antigravity error envelope returns None",
        antigravity::parse_agy_output(r#"{"status":"ERROR","error":"Not authenticated"}"#).is_none(),
    );

    // 12. MiniMax M Plan parse
    let mm_json: Value = serde_json::from_str(
        r#"{"base_resp":{"status_code":0,"status_msg":"success"},"model_remains":[{"model_name":"general","current_interval_total_count":100,"current_interval_usage_count":86,"end_time":1795068206000,"current_weekly_total_count":1000,"current_weekly_usage_count":920,"weekly_end_time":1795663497000}]}"#,
    )
    .unwrap();
    let mm = minimax::parse_quota(&mm_json);
    check(
        "MiniMax M Plan parse",
        mm.as_ref().map_or(false, |p| {
            p.five_hour.as_ref().map(|w| w.remaining_percent) == Some(86)
                && p.weekly.as_ref().map(|w| w.remaining_percent) == Some(92)
                && p.five_hour.as_ref().and_then(|w| w.resets_at) == Some(1795068206)
        }),
    );

    // 13. Hardware sensor probe (sync init + short interval for PDH delta)
    let mut sampler = SystemSampler::new(false);
    std::thread::sleep(Duration::from_millis(300));
    let snap = sampler.sample("");
    let sensor_line = format!(
        "      CPU={:.1}%  MEM={:.1}% ({:.1}/{:.1}GB)  TEMP={}  iGPU={}({})  dGPU={}({}/{})  NET={}",
        snap.cpu_percent,
        snap.memory_percent,
        snap.used_memory_gb,
        snap.total_memory_gb,
        snap.cpu_temperature_c
            .map(|t| format!("{:.1}C", t))
            .unwrap_or_else(|| "n/a".into()),
        snap.integrated_gpu
            .usage_percent
            .map(|u| format!("{:.1}%", u))
            .unwrap_or_else(|| "n/a".into()),
        snap.integrated_gpu.name,
        snap.discrete_gpu
            .usage_percent
            .map(|u| format!("{:.1}%", u))
            .unwrap_or_else(|| "n/a".into()),
        snap.discrete_gpu
            .temperature_c
            .map(|t| format!("{:.1}C", t))
            .unwrap_or_else(|| "n/a".into()),
        snap.discrete_gpu.name,
        snap.adapter_name,
    );
    check(
        "hardware memory sensor",
        snap.total_memory_gb > 0.0 && snap.memory_percent >= 0.0 && snap.memory_percent <= 100.0,
    );

    // 14. All 31 quota layout combinations (1..=5 providers) + 0 fallback
    let mut combos_ok = true;
    for mask in 1u8..=crate::settings::QUOTA_MASK_ALL {
        let plan = crate::ui::renderer::plan_quota_rows(mask);
        let mut seen = 0u8;
        let mut count = 0usize;
        let mut agy_in_3col = false;
        let mut cl_row = 0u8;
        let mut ds_row = 0u8;

        for (r_idx, slice, r_len) in [
            (1u8, plan.row1_slice(), plan.row1_len),
            (2u8, plan.row2_slice(), plan.row2_len),
        ] {
            for p in slice.iter().flatten() {
                let bit = match p {
                    crate::ui::renderer::QuotaProvider::Codex => crate::settings::QUOTA_BIT_CODEX,
                    crate::ui::renderer::QuotaProvider::Antigravity => {
                        if r_len >= 3 {
                            agy_in_3col = true;
                        }
                        crate::settings::QUOTA_BIT_ANTIGRAVITY
                    }
                    crate::ui::renderer::QuotaProvider::Claude => {
                        cl_row = r_idx;
                        crate::settings::QUOTA_BIT_CLAUDE
                    }
                    crate::ui::renderer::QuotaProvider::DeepSeek => {
                        ds_row = r_idx;
                        crate::settings::QUOTA_BIT_DEEPSEEK
                    }
                    crate::ui::renderer::QuotaProvider::MiniMax => crate::settings::QUOTA_BIT_MINIMAX,
                };
                if (seen & bit) != 0 {
                    combos_ok = false;
                }
                seen |= bit;
                count += 1;
            }
        }
        if seen != mask || count != mask.count_ones() as usize || agy_in_3col {
            combos_ok = false;
        }
        if cl_row != 0 && ds_row != 0 && cl_row != ds_row {
            combos_ok = false;
        }
    }
    let zero_plan = crate::ui::renderer::plan_quota_rows(0);
    if zero_plan.row1_len + zero_plan.row2_len == 0 {
        combos_ok = false;
    }
    check("quota layout all 31 combinations (1..=5)", combos_ok);

    drop(check);
    lines.push(sensor_line);

    lines.push(if failures == 0 {
        "SELFTEST OK".into()
    } else {
        format!("SELFTEST FAILED ({failures})")
    });

    let content = lines.join("\r\n") + "\r\n";
    let _ = fs::write(AppPaths::selftest_file(), &content);
    print!("{content}");
    failures == 0
}
