//! `talkloft traces list|show|diff` (playground.md 「CLI」, D-17). 읽기 전용이다.
//!
//! 기록 DB 를 [`Store::open_read_only`] 로 연다. 앱이 쓰는 중이어도 읽고, 파일을 만들거나 마이그레이션하지 않는다.
//! core 의 플레이그라운드 서비스가 아직 없어서 store 를 직접 읽는다 — 서비스가 생기면 그 뒤로 옮긴다.
//!
//! 사용자가 자기 기록을 보려고 부르는 명령이라 받아쓴 텍스트를 표준 출력에 쓴다. 오류 문구에는 발화 ID 와
//! 경로만 싣는다. `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use crate::output;
use anyhow::{Result, anyhow, bail};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use talkloft_store::{
    Correction, ReadOnlyStore, SensitiveText, Store, UnixMillis, Utterance, UtteranceFields,
    UtteranceId,
};

/// 사람용 출력을 한 줄씩 문자열에 모은다. 다 모은 뒤 [`output::print`] 로 한 번에 쓴다.
macro_rules! w {
    ($out:expr, $($arg:tt)*) => {{
        $out.push_str(&format!($($arg)*));
        $out.push('\n');
    }};
}

#[derive(Args)]
pub struct TracesArgs {
    #[command(subcommand)]
    command: TracesCommand,
    /// 기록 DB 파일. 없으면 데이터 폴더의 talkloft.db
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// 결과를 JSON 으로 표준 출력에 쓴다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum TracesCommand {
    /// 최근 발화 목록 (새것부터)
    List(ListArgs),
    /// 발화 하나의 단계별 상세
    Show(ShowArgs),
    /// 단계별 텍스트 변화: STT 원문 → 사전 치환 → 최종 → 수정
    Diff(DiffArgs),
}

#[derive(Args)]
struct ListArgs {
    /// 이 기간 안의 발화만 (예: 30m, 12h, 1d, 2w)
    #[arg(long, value_parser = parse_since)]
    since: Option<Duration>,
    /// 이 프로필의 발화만
    #[arg(long)]
    profile: Option<String>,
    /// 말투 등급이나 종결 어미가 바뀐 발화만
    #[arg(long)]
    tone_changed: bool,
    /// STT·LLM 제공자가 실패해 폴백한 발화만
    #[arg(long)]
    fallback: bool,
    /// 사용자가 수정한 발화만
    #[arg(long)]
    corrected: bool,
    /// 최대 개수 (거른 뒤에 자른다)
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

#[derive(Args)]
struct ShowArgs {
    /// 발화 ID (ULID)
    id: String,
    /// LLM 에 보낸 프롬프트(프롬프트 버전의 system 텍스트와 층)를 함께 싣는다
    #[arg(long)]
    prompt: bool,
}

#[derive(Args)]
struct DiffArgs {
    /// 발화 ID (ULID)
    id: String,
}

pub fn run(args: TracesArgs) -> ExitCode {
    match dispatch(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft traces: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: TracesArgs) -> Result<()> {
    let db = match args.db {
        Some(db) => db,
        None => default_db_path()?,
    };
    let store = open(&db)?;
    let value = match args.command {
        TracesCommand::List(list) => {
            let rows = list_rows(&store, &list)?;
            if !args.json {
                output::print(&render_list(&rows))?;
                return Ok(());
            }
            json!({ "traces": rows.iter().map(list_json).collect::<Vec<_>>() })
        }
        TracesCommand::Show(show) => {
            let (u, correction) = load(&store, &show.id)?;
            let prompt = if show.prompt {
                Some(prompt_json(&store, &u.fields)?)
            } else {
                None
            };
            let value = show_json(&u, correction.as_ref(), prompt);
            if !args.json {
                output::print(&render_show(&value))?;
                return Ok(());
            }
            value
        }
        TracesCommand::Diff(diff) => {
            let (u, correction) = load(&store, &diff.id)?;
            let value = diff_json(&u, correction.as_ref());
            if !args.json {
                output::print(&render_diff(&value))?;
                return Ok(());
            }
            value
        }
    };
    output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    Ok(())
}

fn open(db: &Path) -> Result<ReadOnlyStore> {
    // 없는 파일을 SQLite 의 「열 수 없다」 대신 알아볼 수 있는 문구로 알린다. 읽기 전용 열기는 파일을 만들지 않는다.
    if !db.exists() {
        bail!(
            "기록 DB `{}` 가 없다. 앱으로 받아쓰기를 한 번 했는지, 경로가 다르면 `--db` 로 준다",
            db.display()
        );
    }
    Store::open_read_only(db).map_err(|error| {
        if is_read_only_failure(&error) {
            let folder = db.parent().unwrap_or(Path::new("."));
            anyhow!(
                "기록 DB `{}` 를 열 수 없다: 폴더 `{}` 에 쓰기 권한이 없다. 기록 DB 는 WAL 이라 읽기만 해도 같은 폴더에 \
                 공유 메모리 파일(`-shm`)을 만든다. 쓰기 권한이 있는 폴더로 DB 파일을(`-wal` 파일이 있으면 함께) 복사해 \
                 `--db` 로 준다",
                db.display(),
                folder.display()
            )
        } else {
            anyhow::Error::new(error).context(format!("기록 DB `{}` 를 열 수 없다", db.display()))
        }
    })
}

/// 읽기 전용 열기가 「쓰려 했다」로 실패했다. SQLite 는 WAL DB 를 읽을 때도 `-shm` 을 만들거나 쓰므로, 폴더나 그 파일에
/// 쓰기 권한이 없으면 `SQLITE_READONLY` 계열(폴더면 `SQLITE_READONLY_DIRECTORY`)로 실패한다.
fn is_read_only_failure(error: &talkloft_store::Error) -> bool {
    matches!(
        error,
        talkloft_store::Error::Sqlite(rusqlite::Error::SqliteFailure(failure, _))
            if failure.code == rusqlite::ErrorCode::ReadOnly
    )
}

fn load(store: &ReadOnlyStore, id: &str) -> Result<(Utterance, Option<Correction>)> {
    let parsed: UtteranceId = id
        .parse()
        .map_err(|e| anyhow!("발화 ID `{id}` 가 ULID 가 아니다: {e}"))?;
    let utterance = store
        .get_utterance(&parsed)?
        .ok_or_else(|| anyhow!("발화 `{id}` 가 없다(지웠거나 다른 DB 의 발화)"))?;
    let correction = store.latest_correction(&parsed)?;
    Ok((utterance, correction))
}

// --- 데이터 폴더 ---

/// 설계(config.md 「위치」)의 데이터 폴더 안 `talkloft.db`. 데이터 폴더를 정하는 일은 runtime 몫이라,
/// runtime 이 생기면 이 함수는 그쪽으로 옮긴다.
fn default_db_path() -> Result<PathBuf> {
    db_path_for(std::env::consts::OS, |key| std::env::var_os(key)).ok_or_else(|| {
        anyhow!(
            "이 OS({})의 데이터 폴더가 정해져 있지 않거나 환경 변수가 비어 있다. `--db` 로 기록 DB 경로를 준다",
            std::env::consts::OS
        )
    })
}

/// 데이터 폴더(`talkloft_runtime::paths`) 안의 `talkloft.db`. 설계에 없는 OS 는 `None`.
fn db_path_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    Some(talkloft_runtime::paths::data_dir_for(os, env)?.join(talkloft_runtime::paths::DB_FILE))
}

// --- list ---

struct Row {
    utterance: Utterance,
    correction: Option<Correction>,
}

fn list_rows(store: &ReadOnlyStore, args: &ListArgs) -> Result<Vec<Row>> {
    let since = args.since.map(|d| {
        let ms = i64::try_from(d.as_millis()).unwrap_or(i64::MAX);
        UnixMillis::now().0.saturating_sub(ms)
    });
    // 거르기는 store 에 쿼리가 없어 여기서 한다. 목록은 새것부터라 기간 밖이 나오면 멈춘다.
    let mut rows = Vec::new();
    for utterance in store.recent_utterances(u32::MAX)? {
        if rows.len() >= args.limit {
            break;
        }
        if since.is_some_and(|since| utterance.created_at.0 < since) {
            break;
        }
        let f = &utterance.fields;
        if args
            .profile
            .as_ref()
            .is_some_and(|p| f.profile_id.as_ref() != Some(p))
        {
            continue;
        }
        if args.tone_changed && !tone_changed(f) {
            continue;
        }
        if args.fallback && !fell_back(f) {
            continue;
        }
        let correction = store.latest_correction(&utterance.id)?;
        if args.corrected && correction.is_none() {
            continue;
        }
        rows.push(Row {
            utterance,
            correction,
        });
    }
    Ok(rows)
}

/// 말투 등급이 바뀌었거나, 등급은 같아도 종결 어미가 바뀐 문장이 있다(playground.md 「말투 변화 감지」).
fn tone_changed(f: &UtteranceFields) -> bool {
    f.tone_shift.is_some() || f.ending_changes.is_some_and(|n| n > 0)
}

/// LLM 이 폴백으로 끝났거나(`fallback_*`), 체인에서 실패한 시도가 있었거나, STT 시도가 실패했다.
/// 사용자가 취소한 시도(`cancelled`)는 제공자 실패가 아니라 세지 않는다.
fn fell_back(f: &UtteranceFields) -> bool {
    let failed = |attempts: Option<&Value>| {
        attempts.and_then(Value::as_array).is_some_and(|a| {
            a.iter()
                .any(|t| t["outcome"] != "ok" && t["outcome"] != "cancelled")
        })
    };
    let llm_attempts = json_column(f.llm_attempts_json.as_ref().map(SensitiveText::expose));
    let stt_params = json_column(f.stt_params_json.as_deref());
    f.llm_skipped_reason
        .as_deref()
        .is_some_and(|r| r.starts_with("fallback_"))
        || failed(Some(&llm_attempts))
        || failed(stt_params.get("failed_attempts"))
}

fn list_json(row: &Row) -> Value {
    let u = &row.utterance;
    let f = &u.fields;
    json!({
        "id": u.id.to_string(),
        "created_at": format_utc(u.created_at),
        "created_at_ms": u.created_at.0,
        "profile_id": f.profile_id,
        "app_id": f.app_id,
        "mode": f.mode.map(|m| m.as_str()),
        "status": f.status.as_str(),
        "stt_provider": f.stt_provider,
        "stt_model": f.stt_model,
        "llm_provider": f.llm_provider,
        "llm_model": f.llm_model,
        "llm_skipped_reason": f.llm_skipped_reason,
        "fallback": fell_back(f),
        "audio_ms": f.audio_ms,
        "latency_ms": f.latency_ms,
        "tone_shift": f.tone_shift,
        "ending_changes": f.ending_changes,
        "corrected": row.correction.is_some(),
        "final_text": expose(&f.final_text),
        "corrected_text": row.correction.as_ref().map(|c| c.corrected_text.expose()),
    })
}

fn render_list(rows: &[Row]) -> String {
    let mut out = String::new();
    if rows.is_empty() {
        w!(out, "조건에 맞는 발화가 없다.");
        return out;
    }
    w!(
        out,
        "| 시각 (UTC) | ID | 프로필 | 앱 | 상태 | STT / LLM | 지연 | 말투 | 텍스트 |"
    );
    w!(
        out,
        "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"
    );
    for row in rows {
        let u = &row.utterance;
        let f = &u.fields;
        let llm = match (&f.llm_provider, &f.llm_skipped_reason) {
            (Some(p), _) => p.clone(),
            (None, Some(reason)) => format!("({reason})"),
            (None, None) => "-".to_owned(),
        };
        // 수정이 있으면 사용자가 원한 결과를, 없으면 입력한 결과를, 그것도 없으면 STT 원문을 보인다.
        let (mark, text) = match (&row.correction, &f.final_text, &f.raw_text) {
            (Some(c), _, _) => ("✎ ", Some(c.corrected_text.expose())),
            (None, Some(t), _) => ("", Some(t.expose())),
            (None, None, Some(t)) => ("STT: ", Some(t.expose())),
            (None, None, None) => ("", None),
        };
        w!(
            out,
            "| {} | {} | {} | {} | {} | {} / {} | {} | {} | {} |",
            format_utc(u.created_at)
                .replace('T', " ")
                .trim_end_matches('Z'),
            u.id,
            cell(f.profile_id.as_deref()),
            cell(f.app_id.as_deref()),
            f.status,
            cell(f.stt_provider.as_deref()),
            llm,
            ms(f.latency_ms),
            tone_cell(f),
            text.map_or("-".to_owned(), |t| format!("{mark}{}", preview(t, 40))),
        );
    }
    out
}

fn tone_cell(f: &UtteranceFields) -> String {
    match (&f.tone_shift, f.ending_changes) {
        (Some(shift), Some(n)) if n > 0 => format!("{shift} (어미 {n})"),
        (Some(shift), _) => shift.clone(),
        (None, Some(n)) if n > 0 => format!("어미 {n}"),
        _ => "-".to_owned(),
    }
}

// --- show ---

fn show_json(u: &Utterance, correction: Option<&Correction>, prompt: Option<Value>) -> Value {
    let f = &u.fields;
    let mut llm = json!({
        "provider": f.llm_provider,
        "model": f.llm_model,
        "skipped_reason": f.llm_skipped_reason,
        "ms": f.llm_ms,
        "attempts": json_column(expose(&f.llm_attempts_json)),
        "params": json_column(f.llm_params_json.as_deref()),
        "prompt_version_id": f.prompt_version_id.as_ref().map(|p| p.as_str()),
        "fewshot_ids": json_column(f.fewshot_ids.as_deref()),
        "raw_output": expose(&f.llm_raw_output),
        "guard": json_column(expose(&f.guard_json)),
        "input_tokens": f.llm_input_tokens,
        "output_tokens": f.llm_output_tokens,
    });
    if let Some(prompt) = prompt {
        llm["prompt"] = prompt;
    }
    json!({
        "id": u.id.to_string(),
        "device_id": u.device_id.to_string(),
        "created_at": format_utc(u.created_at),
        "created_at_ms": u.created_at.0,
        "updated_at_ms": u.updated_at.0,
        "status": f.status.as_str(),
        "mode": f.mode.map(|m| m.as_str()),
        "input": {
            "app_id": f.app_id,
            "profile_id": f.profile_id,
            "input_device": f.input_device,
            "audio_ms": f.audio_ms,
            "audio_path": f.audio_path,
        },
        "selection": {
            "text": expose(&f.selected_text),
            "len": f.selected_text_len,
            "hash": f.selected_text_hash,
            "source": f.selection_source.map(|s| s.as_str()),
            "editable": f.selection_editable,
        },
        "stt": {
            "provider": f.stt_provider,
            "model": f.stt_model,
            "language": f.language,
            "params": json_column(f.stt_params_json.as_deref()),
            "chunk_count": f.chunk_count,
            "chunks": json_column(expose(&f.chunks_json)),
            "tail_ms": f.stt_tail_ms,
            "text": expose(&f.raw_text),
        },
        "replace": {
            "hits": json_column(expose(&f.dictionary_hits_json)),
            "text": expose(&f.replaced_text),
        },
        "llm": llm,
        "result": {
            "final_text": expose(&f.final_text),
            "output_mode": f.output_mode.map(|m| m.as_str()),
            "latency_ms": f.latency_ms,
            "preview_ms": f.preview_ms,
            "preview_edit_count": f.preview_edit_count,
            "tone_shift": f.tone_shift,
            "ending_changes": f.ending_changes,
        },
        "correction": correction.map(|c| json!({
            "id": c.id.to_string(),
            "created_at": format_utc(c.created_at),
            "created_at_ms": c.created_at.0,
            "source": c.source.as_str(),
            "corrected_text": c.corrected_text.expose(),
            "edit_ops": json_column(expose(&c.edit_ops_json)),
            "use_as_example": c.use_as_example,
        })),
    })
}

/// 트레이스가 가리키는 프롬프트 버전. 원본 요청은 남기지 않으므로 system 텍스트와 층으로 보인다
/// (LLM 입력은 `replace.text`, 매개변수는 `llm.params`).
fn prompt_json(store: &ReadOnlyStore, f: &UtteranceFields) -> Result<Value> {
    let Some(id) = &f.prompt_version_id else {
        return Ok(Value::Null);
    };
    Ok(match store.get_prompt_version(id)? {
        Some(p) => json!({
            "id": p.id.as_str(),
            "base_version": p.base_version,
            "source": p.source.as_str(),
            "created_at": format_utc(p.created_at),
            "system_text": p.system_text.expose(),
            "layers": json_column(Some(p.layers_json.expose())),
        }),
        None => Value::Null,
    })
}

fn render_show(v: &Value) -> String {
    let mut out = String::new();
    let s = |v: &Value| match v {
        Value::Null => "-".to_owned(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let ms = |v: &Value| v.as_i64().map_or("-".to_owned(), |n| format!("{n}ms"));
    w!(out, "발화 {}", s(&v["id"]));
    w!(
        out,
        "  시각 {}  상태 {}  모드 {}",
        s(&v["created_at"]),
        s(&v["status"]),
        s(&v["mode"])
    );

    let i = &v["input"];
    w!(out, "\n[입력]");
    w!(
        out,
        "  앱 {}  프로필 {}  장치 {}  녹음 {}",
        s(&i["app_id"]),
        s(&i["profile_id"]),
        s(&i["input_device"]),
        ms(&i["audio_ms"])
    );
    if !i["audio_path"].is_null() {
        w!(out, "  오디오 {}", s(&i["audio_path"]));
    }
    let sel = &v["selection"];
    if !sel["source"].is_null() || !sel["text"].is_null() {
        w!(
            out,
            "  선택 텍스트 ({}, 편집 가능 {}, {}자): {}",
            s(&sel["source"]),
            s(&sel["editable"]),
            s(&sel["len"]),
            s(&sel["text"])
        );
    }

    let stt = &v["stt"];
    w!(out, "\n[STT]");
    w!(
        out,
        "  {} / {}  언어 {}  조각 {}개  꼬리 {}",
        s(&stt["provider"]),
        s(&stt["model"]),
        s(&stt["language"]),
        s(&stt["chunk_count"]),
        ms(&stt["tail_ms"])
    );
    w!(out, "  매개변수 {}", s(&stt["params"]));
    for (n, c) in stt["chunks"].as_array().into_iter().flatten().enumerate() {
        w!(
            out,
            "  조각 {} [{}–{}ms, 전사 {}]: {}",
            n + 1,
            s(&c["start_ms"]),
            s(&c["end_ms"]),
            ms(&c["stt_ms"]),
            s(&c["text"])
        );
        if !c["context_prompt"].is_null() {
            w!(out, "    문맥 프롬프트: {}", s(&c["context_prompt"]));
        }
    }
    w!(out, "  원문: {}", s(&stt["text"]));

    let r = &v["replace"];
    w!(out, "\n[사전 치환]");
    for h in r["hits"].as_array().into_iter().flatten() {
        w!(
            out,
            "  {} → {} (규칙 `{}`, {}–{})",
            s(&h["from"]),
            s(&h["to"]),
            s(&h["match"]),
            s(&h["start"]),
            s(&h["end"])
        );
    }
    w!(out, "  치환 후: {}", s(&r["text"]));

    let l = &v["llm"];
    w!(out, "\n[LLM]");
    w!(
        out,
        "  {} / {}  {}  토큰 {}/{}",
        s(&l["provider"]),
        s(&l["model"]),
        ms(&l["ms"]),
        s(&l["input_tokens"]),
        s(&l["output_tokens"])
    );
    if !l["skipped_reason"].is_null() {
        w!(out, "  건너뜀: {}", s(&l["skipped_reason"]));
    }
    for a in l["attempts"].as_array().into_iter().flatten() {
        let detail = if a["detail"].is_null() {
            String::new()
        } else {
            format!(" ({})", s(&a["detail"]))
        };
        w!(
            out,
            "  시도 {}: {} {}{detail}",
            s(&a["provider"]),
            s(&a["outcome"]),
            ms(&a["elapsed_ms"])
        );
    }
    w!(
        out,
        "  프롬프트 버전 {}  few-shot {}  매개변수 {}",
        s(&l["prompt_version_id"]),
        s(&l["fewshot_ids"]),
        s(&l["params"])
    );
    w!(out, "  원본 응답: {}", s(&l["raw_output"]));
    w!(out, "  출력 검사: {}", s(&l["guard"]));
    if let Some(p) = l.get("prompt") {
        if p.is_null() {
            w!(out, "  프롬프트: 기록 없음");
        } else {
            w!(
                out,
                "  프롬프트 ({}, {}):\n{}",
                s(&p["base_version"]),
                s(&p["source"]),
                indent(&s(&p["system_text"]))
            );
            w!(out, "  층: {}", s(&p["layers"]));
        }
    }

    let res = &v["result"];
    w!(out, "\n[결과]");
    w!(out, "  최종: {}", s(&res["final_text"]));
    w!(
        out,
        "  출력 {}  지연 {}  미리보기 {} (바꾼 조각 {})",
        s(&res["output_mode"]),
        ms(&res["latency_ms"]),
        ms(&res["preview_ms"]),
        s(&res["preview_edit_count"])
    );
    w!(
        out,
        "  말투 변화 {}  바뀐 어미 {}",
        s(&res["tone_shift"]),
        s(&res["ending_changes"])
    );

    w!(out, "\n[수정]");
    match &v["correction"] {
        Value::Null => w!(out, "  없음"),
        c => {
            w!(
                out,
                "  {} ({}{})",
                s(&c["created_at"]),
                s(&c["source"]),
                if c["use_as_example"] == true {
                    ", 예시 후보"
                } else {
                    ""
                }
            );
            w!(out, "  {}", s(&c["corrected_text"]));
        }
    }
    out
}

// --- diff ---

fn diff_json(u: &Utterance, correction: Option<&Correction>) -> Value {
    let f = &u.fields;
    let stages: Vec<(&str, &str)> = [
        ("stt", expose(&f.raw_text)),
        ("replaced", expose(&f.replaced_text)),
        ("final", expose(&f.final_text)),
        ("corrected", correction.map(|c| c.corrected_text.expose())),
    ]
    .into_iter()
    .filter_map(|(stage, text)| Some((stage, text?)))
    .collect();
    let steps: Vec<Value> = stages
        .windows(2)
        .map(|pair| {
            let ((from, a), (to, b)) = (pair[0], pair[1]);
            let ops = word_diff(a, b);
            json!({
                "from": from,
                "to": to,
                "changed": ops.iter().any(|op| op.kind != OpKind::Equal),
                "ops": ops.iter().map(|op| json!({ "op": op.kind.as_str(), "text": op.text })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "id": u.id.to_string(),
        "stages": stages.iter().map(|(stage, text)| json!({ "stage": stage, "text": text })).collect::<Vec<_>>(),
        "steps": steps,
        "tone": { "shift": f.tone_shift, "ending_changes": f.ending_changes },
    })
}

fn render_diff(v: &Value) -> String {
    let mut out = String::new();
    let label = |stage: &str| match stage {
        "stt" => "STT 원문",
        "replaced" => "사전 치환",
        "final" => "최종",
        "corrected" => "수정",
        _ => "?",
    };
    w!(out, "발화 {}", v["id"].as_str().unwrap_or("-"));
    let stages = v["stages"].as_array().cloned().unwrap_or_default();
    let Some(first) = stages.first() else {
        w!(out, "  텍스트 기록이 없다.");
        return out;
    };
    w!(
        out,
        "  {}: {}",
        label(first["stage"].as_str().unwrap_or("")),
        first["text"].as_str().unwrap_or("")
    );
    for step in v["steps"].as_array().into_iter().flatten() {
        let line = if step["changed"] == true {
            render_ops(&step["ops"])
        } else {
            "(변화 없음)".to_owned()
        };
        w!(
            out,
            "  {}: {line}",
            label(step["to"].as_str().unwrap_or(""))
        );
    }
    let tone = &v["tone"];
    let shift = tone["shift"].as_str().unwrap_or("없음");
    // 종결 어미는 LLM 단계를 지나 말투를 잰 발화에만 있다. 재지 않은 것을 「-개」로 쓰지 않는다.
    let endings = tone["ending_changes"]
        .as_i64()
        .map_or("재지 않음".to_owned(), |n| format!("{n}개"));
    w!(out, "  말투 변화: {shift}, 바뀐 종결 어미 {endings}");
    out
}

/// git `--word-diff` 처럼 지운 것은 `[-…-]`, 넣은 것은 `{+…+}` 로 감싸고, 바꿔 쓴 짝은 붙여 쓴다.
fn render_ops(ops: &Value) -> String {
    let mut out = String::new();
    let mut prev = None;
    for op in ops.as_array().into_iter().flatten() {
        let text = op["text"].as_str().unwrap_or("");
        let kind = op["op"].as_str();
        if prev.is_some() && !(prev == Some(Some("delete")) && kind == Some("insert")) {
            out.push(' ');
        }
        match kind {
            Some("delete") => out.push_str(&format!("[-{text}-]")),
            Some("insert") => out.push_str(&format!("{{+{text}+}}")),
            _ => out.push_str(text),
        }
        prev = Some(kind);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpKind {
    Equal,
    Delete,
    Insert,
}

impl OpKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::Delete => "delete",
            Self::Insert => "insert",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Op {
    kind: OpKind,
    text: String,
}

/// 이보다 큰 표는 만들지 않고 통째로 바뀐 것으로 본다. 발화 하나는 수백 단어를 넘지 않는다.
const DIFF_CELL_LIMIT: usize = 4_000_000;

/// 공백으로 나눈 단어 단위 차이(최장 공통 부분열). 바뀐 구간에서는 지운 것이 넣은 것보다 앞에 온다.
fn word_diff(a: &str, b: &str) -> Vec<Op> {
    let a: Vec<&str> = a.split_whitespace().collect();
    let b: Vec<&str> = b.split_whitespace().collect();
    let mut steps: Vec<(OpKind, &str)> = Vec::new();
    if a.len().saturating_mul(b.len()) > DIFF_CELL_LIMIT {
        steps.extend(a.iter().map(|w| (OpKind::Delete, *w)));
        steps.extend(b.iter().map(|w| (OpKind::Insert, *w)));
    } else {
        // lcs[i][j] = a[i..] 와 b[j..] 의 최장 공통 부분열 길이.
        let mut lcs = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                lcs[i][j] = if a[i] == b[j] {
                    lcs[i + 1][j + 1] + 1
                } else {
                    lcs[i + 1][j].max(lcs[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        let mut pending_inserts = Vec::new();
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                steps.append(&mut pending_inserts);
                steps.push((OpKind::Equal, a[i]));
                i += 1;
                j += 1;
            } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
                pending_inserts.push((OpKind::Insert, b[j]));
                j += 1;
            } else {
                steps.push((OpKind::Delete, a[i]));
                i += 1;
            }
        }
        steps.append(&mut pending_inserts);
    }

    let mut ops: Vec<Op> = Vec::new();
    for (kind, word) in steps {
        match ops.last_mut() {
            Some(last) if last.kind == kind => {
                last.text.push(' ');
                last.text.push_str(word);
            }
            _ => ops.push(Op {
                kind,
                text: word.to_owned(),
            }),
        }
    }
    ops
}

// --- 값 다루기 ---

fn expose(text: &Option<SensitiveText>) -> Option<&str> {
    text.as_ref().map(SensitiveText::expose)
}

/// JSON 이 든 TEXT 열을 값으로 푼다. 풀리지 않으면 문자열 그대로 둔다.
fn json_column(text: Option<&str>) -> Value {
    match text {
        None => Value::Null,
        Some(text) => serde_json::from_str(text).unwrap_or_else(|_| Value::from(text)),
    }
}

/// `30m`, `12h`, `1d`, `2w`.
fn parse_since(s: &str) -> Result<Duration, String> {
    let bad = || format!("`{s}` 는 기간이 아니다. 30m, 12h, 1d, 2w 처럼 쓴다");
    let split = s.find(|c: char| !c.is_ascii_digit()).ok_or_else(bad)?;
    let (n, unit) = s.split_at(split);
    let n: u64 = n.parse().map_err(|_| bad())?;
    let secs = match unit {
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return Err(bad()),
    };
    Ok(Duration::from_secs(n.checked_mul(secs).ok_or_else(bad)?))
}

/// `YYYY-MM-DDTHH:MM:SSZ`.
fn format_utc(t: UnixMillis) -> String {
    let secs = t.0.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = crate::eval::civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn ms(v: Option<i64>) -> String {
    v.map_or("-".to_owned(), |n| format!("{n}ms"))
}

fn cell(v: Option<&str>) -> &str {
    v.unwrap_or("-")
}

/// 표 한 칸에 들어가게 줄바꿈과 `|` 를 지우고 `max` 글자에서 자른다.
fn preview(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect::<String>()
        .replace('|', "\\|");
    if flat.chars().count() <= max {
        flat
    } else {
        let mut cut: String = flat.chars().take(max).collect();
        cut.push('…');
        cut
    }
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|l| format!("    {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(a: &str, b: &str) -> Vec<(&'static str, String)> {
        word_diff(a, b)
            .into_iter()
            .map(|op| (op.kind.as_str(), op.text))
            .collect()
    }

    #[test]
    fn word_diff_groups_runs_and_puts_deletes_first() {
        assert_eq!(
            ops("a b c d", "a x y d"),
            [
                ("equal", "a".to_owned()),
                ("delete", "b c".to_owned()),
                ("insert", "x y".to_owned()),
                ("equal", "d".to_owned()),
            ]
        );
        assert_eq!(
            ops("같다 같다", "같다  같다"),
            [("equal", "같다 같다".to_owned())]
        );
        assert_eq!(ops("", "새 말"), [("insert", "새 말".to_owned())]);
        assert_eq!(ops("지운 말", ""), [("delete", "지운 말".to_owned())]);
        assert!(ops("", "").is_empty());
    }

    #[test]
    fn word_diff_keeps_every_word() {
        let (a, b) = ("x a y b z", "a q b r");
        let d = word_diff(a, b);
        let side = |keep: OpKind| {
            d.iter()
                .filter(|op| op.kind == OpKind::Equal || op.kind == keep)
                .map(|op| op.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(side(OpKind::Delete), a);
        assert_eq!(side(OpKind::Insert), b);
    }

    #[test]
    fn since_units() {
        assert_eq!(parse_since("30m"), Ok(Duration::from_secs(1_800)));
        assert_eq!(parse_since("12h"), Ok(Duration::from_secs(43_200)));
        assert_eq!(parse_since("1d"), Ok(Duration::from_secs(86_400)));
        assert_eq!(parse_since("2w"), Ok(Duration::from_secs(1_209_600)));
        for bad in [
            "",
            "d",
            "1",
            "1y",
            "-1d",
            "1.5d",
            "1 d",
            "99999999999999999999d",
        ] {
            assert!(parse_since(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn db_path_follows_config_md_locations() {
        let env = |key: &str| match key {
            "HOME" => Some(OsString::from("/Users/me")),
            "LOCALAPPDATA" => Some(OsString::from(r"C:\Users\me\AppData\Local")),
            _ => None,
        };
        assert_eq!(
            db_path_for("macos", env),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/talkloft/data/talkloft.db"
            ))
        );
        assert_eq!(
            db_path_for("windows", env),
            Some(
                PathBuf::from(r"C:\Users\me\AppData\Local")
                    .join("talkloft")
                    .join("talkloft.db")
            )
        );
        assert_eq!(db_path_for("linux", env), None);
        assert_eq!(db_path_for("macos", |_| Some(OsString::new())), None);
        assert_eq!(db_path_for("windows", |_| None), None);
    }

    #[test]
    fn utc_format() {
        assert_eq!(format_utc(UnixMillis(0)), "1970-01-01T00:00:00Z");
        assert_eq!(
            format_utc(UnixMillis(1_704_067_200_000 + 3_661_999)),
            "2024-01-01T01:01:01Z"
        );
        assert_eq!(format_utc(UnixMillis(-1)), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn fallback_detection() {
        let mut f = UtteranceFields::new(talkloft_store::UtteranceStatus::Inserted);
        assert!(!fell_back(&f));
        f.llm_attempts_json = Some(SensitiveText::new(r#"[{"outcome":"ok"}]"#));
        f.stt_params_json = Some(r#"{"failed_attempts":[]}"#.into());
        assert!(!fell_back(&f));

        let mut llm_chain = f.clone();
        llm_chain.llm_attempts_json = Some(SensitiveText::new(
            r#"[{"outcome":"Timeout"},{"outcome":"ok"}]"#,
        ));
        assert!(fell_back(&llm_chain));

        let mut raw = f.clone();
        raw.llm_skipped_reason = Some("fallback_auth".into());
        assert!(fell_back(&raw));
        let mut short = f.clone();
        short.llm_skipped_reason = Some("short_utterance".into());
        assert!(!fell_back(&short));
        // 결정 14: 꺼진 프로필은 정책으로 건너뛴 것이지 폴백이 아니다.
        let mut disabled = f.clone();
        disabled.llm_skipped_reason = Some("disabled".into());
        assert!(!fell_back(&disabled));

        // 사용자가 LLM 도중 취소한 것은 제공자 실패가 아니다(core chain 은 `cancelled` 시도를 남긴다).
        let mut cancelled = f.clone();
        cancelled.llm_attempts_json = Some(SensitiveText::new(r#"[{"outcome":"cancelled"}]"#));
        assert!(!fell_back(&cancelled));
        let mut stt_cancelled = f.clone();
        stt_cancelled.stt_params_json =
            Some(r#"{"failed_attempts":[{"outcome":"cancelled"}]}"#.into());
        assert!(!fell_back(&stt_cancelled));

        let mut stt = f.clone();
        stt.stt_params_json = Some(r#"{"failed_attempts":[{"outcome":"Unavailable"}]}"#.into());
        assert!(fell_back(&stt));
    }

    #[test]
    fn tone_change_counts_endings_within_the_same_level() {
        let mut f = UtteranceFields::new(talkloft_store::UtteranceStatus::Inserted);
        assert!(!tone_changed(&f));
        f.ending_changes = Some(0);
        assert!(!tone_changed(&f));
        // "~거든요" → "~요": 등급은 해요체 그대로지만 말맛이 바뀌었다.
        f.ending_changes = Some(1);
        assert!(tone_changed(&f));
        f.ending_changes = None;
        f.tone_shift = Some("haeyo→hapsyo".into());
        assert!(tone_changed(&f));
    }

    #[test]
    fn preview_flattens_and_cuts() {
        assert_eq!(preview("a|b\nc", 10), "a\\|b c");
        assert_eq!(preview("가나다라마", 3), "가나다…");
    }
}
