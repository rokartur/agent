//! Owner-socket reports. Only the running app picks the files and applies usage consent.
use super::{UsageSummaryInput, UsageTokens, access::UsageAccessState, check, limits, paths, report};
use ade_core::store::{Store, now_ms};
use jiff::{Zoned, civil::Date, tz::TimeZone};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};

const HELP: &str = "Usage: usage limits | usage tokens|cost [--since YYYY-MM-DD] [--until YYYY-MM-DD] [--base-dir DIR]";

/// The directory selects a running instance. Never forward a client-supplied path to the server.
pub(crate) fn target(args: &[String]) -> Result<(Option<PathBuf>, Vec<String>), String> {
    let mut args = args.to_vec();
    let mut root = std::env::var_os("T3CODE_HOME").filter(|p| !p.is_empty()).map(PathBuf::from);
    if let Some(at) = args.iter().position(|v| v == "--base-dir") {
        let path = args.get(at + 1).filter(|v| !v.is_empty() && !v.starts_with("--")).ok_or(HELP)?;
        root = Some(PathBuf::from(path));
        args.drain(at..at + 2);
    }
    let root = root.map(std::path::absolute).transpose().map_err(|_| "Cannot resolve the base directory.")?;
    parse(&args, Zoned::now().date())?;
    Ok((root, args))
}

fn parse(args: &[String], today: Date) -> Result<Option<(Date, Date)>, String> {
    let Some((kind, flags)) = args.split_first() else { return Err(HELP.into()) };
    if kind == "limits" && flags.is_empty() {
        return Ok(None);
    }
    if !matches!(kind.as_str(), "tokens" | "cost") || flags.len() % 2 != 0 {
        return Err(HELP.into());
    }
    let (mut since, mut until) = (None, None);
    for pair in flags.as_chunks::<2>().0 {
        let day = pair[1].parse::<Date>().ok().filter(|d| d.to_string() == pair[1]).ok_or("Expected a calendar date in YYYY-MM-DD format.")?;
        match pair[0].as_str() {
            "--since" if since.is_none() => since = Some(day),
            "--until" if until.is_none() => until = Some(day),
            _ => return Err(HELP.into()),
        }
    }
    let (start, end) = (since.unwrap_or(today), until.unwrap_or(today));
    if start > end {
        return Err("--since must not be after --until.".into());
    }
    Ok(Some((start, end)))
}

fn edges(mut day: Date, until: Date, zone: &TimeZone) -> Result<Vec<u64>, String> {
    let mut result = Vec::new();
    loop {
        let instant = day.to_zoned(zone.clone()).map_err(|_| "Invalid local date.")?;
        result.push(u64::try_from(instant.timestamp().as_millisecond()).map_err(|_| "Choose a date after the Unix epoch.")?);
        if day > until {
            break;
        }
        if result.len() > 400 {
            return Err("Choose at most 400 days.".into());
        }
        day = day.tomorrow().map_err(|_| "Invalid end date.")?;
    }
    check(&result)?;
    Ok(result)
}

fn totals(tokens: UsageTokens, reasoning: u64) -> Value {
    json!({"uncachedInputTokens":tokens.uncached_input,"cachedInputTokens":tokens.cached_input,"cacheCreationTokens":tokens.cache_creation,"outputTokens":tokens.output,"reasoningTokens":reasoning})
}

fn iso_time(ms: u64) -> Option<String> {
    jiff::Timestamp::from_millisecond(i64::try_from(ms).ok()?).ok().map(|time| time.to_string())
}

fn limit_account(group: &super::UsageLimitGroup) -> Value {
    let windows: Vec<_> = group
        .windows
        .iter()
        .map(|window| {
            let kind = match window.window.as_str() {
                "5h" => "session",
                "7d" => "weekly",
                "30d" => "monthly",
                _ => "other",
            };
            let used = window.used.clamp(0.0, 100.0);
            let mut row = json!({
                "id": window.window, "label": window.window, "kind": kind,
                "usedPercent": used, "remainingPercent": 100.0 - used,
            });
            if window.resets_at != 0
                && let Some(reset) = window.resets_at.checked_mul(1000).and_then(iso_time)
            {
                row["resetsAt"] = json!(reset);
            }
            row
        })
        .collect();
    let name = if group.account.is_empty() { &group.provider } else { &group.account };
    json!({
        "id": format!("{}:{}", group.provider, group.account), "driver": group.provider,
        "displayName": name, "sourceLabel": "Local",
        "limits": {"checkedAt": iso_time(group.observed_at), "windows": windows}
    })
}

pub(crate) fn read(app: &AppHandle, args: &[String]) -> Result<Value, String> {
    let now = Zoned::now();
    let range = parse(args, now.date())?;
    let paths = paths(app.state::<Mutex<Store>>().inner())?;
    let Some((since, until)) = range else {
        let snapshot = limits(&paths, now_ms())?;
        let accounts: Vec<_> = snapshot.groups.iter().map(limit_account).collect();
        let notices: Vec<_> = snapshot.sources.iter().filter_map(|source| source.message.as_ref()).collect();
        return Ok(json!({
            "readAt": now.timestamp().to_string(), "cached": true, "accounts": accounts,
            "quotaSources": [], "notices": notices, "activity": snapshot.accounts,
            "groups": snapshot.groups, "local": snapshot.local, "sources": snapshot.sources,
        }));
    };
    let input = UsageSummaryInput { edges: edges(since, until, now.time_zone())?, aliases: None, prices: None };
    let summary = report(&paths, &input, now_ms());
    let requests: Vec<_> = paths
        .access
        .agents
        .iter()
        .filter(|item| item.state == UsageAccessState::Unanswered)
        .map(|item| {
            let id = item.agent.key();
            json!({"instanceId":id,"driver":id,"provider":id,"paths":[]})
        })
        .collect();
    let mut tokens = UsageTokens::default();
    let mut reasoning = 0;
    let (mut cost, mut savings, mut unpriced) = (0.0, 0.0, 0u64);
    let (mut known, mut missing) = (false, false);
    let mut buckets = Vec::new();
    for bucket in summary.buckets {
        tokens.uncached_input += bucket.tokens.uncached_input;
        tokens.cached_input += bucket.tokens.cached_input;
        tokens.cache_creation += bucket.tokens.cache_creation;
        tokens.output += bucket.tokens.output;
        reasoning += bucket.details.reasoning;
        cost += bucket.cost_usd;
        unpriced += u64::from(bucket.unpriced_records);
        if bucket.tokens.cached_input != 0 {
            known |= bucket.details.priced_cached > 0;
            missing |= bucket.details.priced_cached < bucket.tokens.cached_input;
            savings += bucket.details.savings;
        }
        let day = since.checked_add(jiff::Span::new().days(i64::from(bucket.index))).map_err(|_| "Invalid report date.")?;
        let source = if bucket.reported_records > 0 {
            "providerReported"
        } else if bucket.priced_records > 0 || bucket.custom_records > 0 {
            "modelPriced"
        } else {
            "unpriced"
        };
        buckets.push(json!({"day":day.to_string(),"sessions":bucket.sessions,"costSource":source,"unpricedTokens":bucket.unpriced_tokens.total(),"index":bucket.index,"provider":bucket.provider,"model":bucket.model,"records":bucket.records,"totals":totals(bucket.tokens, bucket.details.reasoning),
            "costUsd":bucket.cost_usd,"cacheSavingsUsd":bucket.details.savings,"pricedCachedInputTokens":bucket.details.priced_cached,"unpricedRecords":bucket.unpriced_records}));
    }
    let mut result = json!({"readAt":now.timestamp().to_string(),"timeZone":now.time_zone().iana_name().unwrap_or("local"),"sinceDay":since.to_string(),"untilDay":until.to_string(),
        "scanDurationMs":summary.scan_ms,"pricing":{"status":summary.pricing.status,"source":"Agent model catalog","knownModels":summary.pricing.known_models,"fetchedAt":summary.pricing.fetched_at.and_then(iso_time)},"sources":summary.sources,"buckets":buckets,"accessRequests":requests});
    if args[0] == "tokens" {
        result["totals"] = totals(tokens, reasoning);
        result["totalTokens"] = json!(tokens.total());
    } else {
        result["costKind"] = json!("api-equivalent");
        result["costUsd"] = json!(cost);
        result["cacheSavingsUsd"] = json!(savings);
        result["cacheSavingsStatus"] = json!(if buckets.is_empty() || (missing && !known) {
            "unavailable"
        } else if missing {
            "partial"
        } else {
            "complete"
        });
        result["unpricedRecords"] = json!(unpriced);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_calendar_day_can_have_23_hours_and_reversed_or_duplicate_flags_fail() {
        let day = Date::constant(2026, 3, 29);
        let zone = TimeZone::get("Europe/Warsaw").unwrap();
        let range = edges(day, day, &zone).unwrap();
        assert_eq!(range[1] - range[0], 23 * 3_600_000);
        for invalid in ["cost --until 2026-03-28", "tokens --since 2026-02-29", "limits --since 2026-03-20", "tokens --since 2026-03-21 --since 2026-03-22"] {
            assert!(parse(&invalid.split_whitespace().map(str::to_string).collect::<Vec<_>>(), day).is_err());
        }
    }
}
