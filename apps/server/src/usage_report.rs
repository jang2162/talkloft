//! `usage` 명령: 한 달의 합계를 표나 JSON 으로 낸다.

use anyhow::{Context, bail};
use jiff::civil::Date;
use serde_json::{Value, json};
use talkloft_server::usage::today;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::{TokenCounts, UsageOwner, UsageRange};

pub struct Shown {
    pub account: Option<String>,
    pub month: Option<String>,
    pub by_device: bool,
    pub upstream: bool,
    pub json: bool,
}

/// `2026-12` 의 첫날. 없으면 이번 달.
fn first_day(month: Option<&str>) -> anyhow::Result<Date> {
    let Some(month) = month else {
        return Ok(today().first_of_month());
    };
    // 날짜 전체나 다른 꼴도 읽히지 않게 길이를 함께 본다.
    let parsed = (month.len() == 7)
        .then(|| format!("{month}-01").parse().ok())
        .flatten();
    parsed.context("--month must look like 2026-12")
}

/// 한 줄: (칸 이름, 값). 표와 JSON 이 같은 순서로 쓴다.
type Row = Vec<(&'static str, Value)>;

fn owner_cells(owner: UsageOwner) -> Row {
    let mut cells = vec![
        ("account", json!(owner.account_id)),
        ("name", json!(owner.account_name)),
    ];
    if let Some(device) = owner.device_id {
        cells.push(("device", json!(device)));
        cells.push(("device_name", json!(owner.device_name)));
    }
    cells
}

fn token_cells(tokens: &TokenCounts) -> Row {
    vec![
        ("input_tokens", json!(tokens.input)),
        ("output_tokens", json!(tokens.output)),
        ("estimated_input_tokens", json!(tokens.estimated_input)),
        ("estimated_output_tokens", json!(tokens.estimated_output)),
    ]
}

fn rows(db: &Db, shown: &Shown, range: &UsageRange<'_>) -> anyhow::Result<Vec<Row>> {
    if shown.upstream {
        let found = db.upstream_usage(range)?;
        return Ok(found
            .into_iter()
            .map(|row| {
                let counts = row.counts;
                let mut cells = owner_cells(row.owner);
                cells.extend([
                    ("role", json!(row.role)),
                    ("upstream", json!(row.upstream)),
                    ("model", json!(row.model)),
                    ("calls", json!(counts.calls)),
                    ("failed_calls", json!(counts.failed_calls)),
                    ("unknown_token_calls", json!(counts.unknown_token_calls)),
                    ("audio_ms", json!(counts.audio_ms)),
                ]);
                cells.extend(token_cells(&counts.tokens));
                cells
            })
            .collect());
    }
    Ok(db
        .usage(range)?
        .into_iter()
        .map(|(owner, counts)| {
            let mut cells = owner_cells(owner);
            cells.extend([
                ("utterances", json!(counts.utterances)),
                ("gateway_requests", json!(counts.gateway_requests)),
                ("sync_requests", json!(counts.sync_requests)),
                ("audio_ms", json!(counts.audio_ms)),
            ]);
            cells.extend(token_cells(&counts.tokens));
            cells
        })
        .collect())
}

pub fn print(db: &Db, shown: &Shown) -> anyhow::Result<()> {
    let first = first_day(shown.month.as_deref())?;
    if let Some(id) = &shown.account
        && !db.accounts()?.iter().any(|a| a.id == *id)
    {
        bail!("no account {id}");
    }
    let (from, to) = (first.to_string(), first.last_of_month().to_string());
    let range = UsageRange {
        from: &from,
        to: &to,
        account: shown.account.as_deref(),
        by_device: shown.by_device,
    };
    let rows = rows(db, shown, &range)?;
    let month = &from[..7];
    if shown.json {
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|row| Value::Object(row.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()))
            .collect();
        println!("{}", json!({ "month": month, "rows": rows }));
        return Ok(());
    }
    let Some(header) = rows.first() else {
        println!("no usage in {month} (UTC)");
        return Ok(());
    };
    let names: Vec<&str> = header.iter().map(|(name, _)| *name).collect();
    println!("{}", names.join("\t"));
    for row in &rows {
        let cells: Vec<String> = row.iter().map(|(_, value)| cell(value)).collect();
        println!("{}", cells.join("\t"));
    }
    Ok(())
}

fn cell(value: &Value) -> String {
    match value {
        Value::Null => "-".to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
