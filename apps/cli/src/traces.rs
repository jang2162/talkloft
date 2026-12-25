//! `talkloft traces list|show|diff` (playground.md 「CLI」, D-17). 읽기 전용이다. `traces purge-audio` 만 기록 DB 를 열지
//! 않고 데이터 폴더의 보관 오디오(최근 오디오 보관, D-17)를 지운다.
//!
//! 기록 DB 를 [`Store::open_read_only`] 로 연다. 앱이 쓰는 중이어도 읽고, 파일을 만들거나 마이그레이션하지 않는다.
//! 거르기와 JSON 조립은 core 플레이그라운드 서비스([`talkloft_core::playground::select_traces`]·
//! [`trace_detail`](talkloft_core::playground::trace_detail)·[`trace_diff`](talkloft_core::playground::trace_diff))가
//! 한다 — MCP 의 `list_traces`·`get_trace`·`diff_trace` 와 같은 값이다. 이 파일은 인자·DB 열기·사람용 출력만 맡는다.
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
use serde_json::Value;
use talkloft_core::playground::{self, TraceRow as Row, format_utc};
use talkloft_store::{ReadOnlyStore, Store, UtteranceFields};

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
    /// 기록 DB 파일. 생략하면 데이터 폴더의 talkloft.db
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    /// 결과를 JSON으로 표준 출력에 출력합니다
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum TracesCommand {
    /// 최근 발화 목록(최신순)
    List(ListArgs),
    /// 발화 하나의 단계별 상세
    Show(ShowArgs),
    /// 단계별 텍스트 변화: STT 원문 → 사전 치환 → 최종 → 수정
    Diff(DiffArgs),
    /// 보관된 최근 오디오(`history.keep_recent_audio`)를 모두 삭제합니다. 기록 DB가 있는 폴더의 audio/recent/를 비웁니다
    PurgeAudio,
}

#[derive(Args)]
struct ListArgs {
    /// 이 기간 안의 발화만 (예: 30m, 12h, 1d, 2w)
    #[arg(long, value_parser = playground::parse_since)]
    since: Option<Duration>,
    /// 이 프로필의 발화만
    #[arg(long)]
    profile: Option<String>,
    /// 말투 등급이나 종결 어미가 변경된 발화만
    #[arg(long)]
    tone_changed: bool,
    /// STT·LLM 제공자가 실패해 폴백한 발화만
    #[arg(long)]
    fallback: bool,
    /// 사용자가 수정한 발화만
    #[arg(long)]
    corrected: bool,
    /// 최대 개수(필터를 적용한 뒤)
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

#[derive(Args)]
struct ShowArgs {
    /// 발화 ID (ULID)
    id: String,
    /// LLM에 보낸 프롬프트(프롬프트 버전의 system 텍스트와 층)를 함께 표시합니다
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
    if let TracesCommand::PurgeAudio = args.command {
        return purge_audio(&db, args.json);
    }
    let store = open(&db, DbHint::DbFile)?;
    let value = match args.command {
        TracesCommand::PurgeAudio => unreachable!("handled above"),
        TracesCommand::List(list) => {
            let rows = list_rows(&store, &list)?;
            if !args.json {
                output::print(&render_list(&rows))?;
                return Ok(());
            }
            playground::trace_list_json(&rows)
        }
        TracesCommand::Show(show) => {
            let value = playground::trace_detail(&store, &show.id, show.prompt)?;
            if !args.json {
                output::print(&render_show(&value))?;
                return Ok(());
            }
            value
        }
        TracesCommand::Diff(diff) => {
            let value = playground::trace_diff(&store, &diff.id)?;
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

/// 기록 DB 가 있는 데이터 폴더의 보관 오디오를 모두 지운다. 기록 DB 는 열지 않는다 — 기록의 `audio_path` 는 그대로
/// 남고, 다시 돌리기는 파일이 없는 트레이스를 `no_audio` 로 건너뛴다.
fn purge_audio(db: &Path, json: bool) -> Result<()> {
    let data_dir = db.parent().unwrap_or_else(|| Path::new("."));
    let audio = talkloft_runtime::recent_audio::RecentAudio::in_data_dir(data_dir);
    let dir = audio.dir();
    let removed = audio
        .purge()
        .map_err(|e| anyhow!("{}: 보관 오디오를 삭제하지 못했습니다: {e}", dir.display()))?;
    if json {
        let value = serde_json::json!({ "removed": removed, "dir": dir.display().to_string() });
        output::print(&format!("{}\n", serde_json::to_string_pretty(&value)?))?;
    } else {
        output::print(&format!(
            "보관 오디오 {removed}개를 삭제했습니다({})\n",
            dir.display()
        ))?;
    }
    Ok(())
}

/// 기록 DB 를 다른 곳에서 열려면 사람이 무엇을 주는가. 명령마다 받는 플래그가 다르다 — 없는 플래그를 안내하면
/// 안내대로 해도 명령줄 오류가 난다.
#[derive(Clone, Copy)]
pub(crate) enum DbHint {
    /// `traces --db <파일>`.
    DbFile,
    /// `replay`·`compare --data-dir <폴더>`: 기록 DB 와 설정 DB 가 같은 폴더에 있어야 한다.
    DataDir,
}

impl DbHint {
    fn other_path(self) -> &'static str {
        match self {
            Self::DbFile => "경로가 다르면 `--db`로 지정하세요",
            Self::DataDir => "데이터 폴더가 다르면 `--data-dir`로 지정하세요",
        }
    }

    fn copy_elsewhere(self) -> &'static str {
        match self {
            Self::DbFile => {
                "쓰기 권한이 있는 폴더로 DB 파일을(`-wal` 파일이 있으면 함께) 복사해 `--db`로 지정하세요"
            }
            Self::DataDir => {
                "쓰기 권한이 있는 폴더로 기록 DB와 설정 DB 파일을(`-wal` 파일이 있으면 함께) 복사해 그 폴더를 \
                 `--data-dir`로 지정하세요"
            }
        }
    }
}

pub(crate) fn open(db: &Path, hint: DbHint) -> Result<ReadOnlyStore> {
    // 없는 파일을 SQLite 의 「열 수 없다」 대신 알아볼 수 있는 문구로 알린다. 읽기 전용 열기는 파일을 만들지 않는다.
    if !db.exists() {
        bail!(
            "기록 DB `{}`가 없습니다. 앱으로 받아쓰기를 한 번 했는지, {}",
            db.display(),
            hint.other_path()
        );
    }
    Store::open_read_only(db).map_err(|error| {
        if is_read_only_failure(&error) {
            let folder = db.parent().unwrap_or(Path::new("."));
            anyhow!(
                "기록 DB `{}`를 열 수 없습니다: 폴더 `{}`에 쓰기 권한이 없습니다. 기록 DB는 WAL이라 읽기만 해도 같은 폴더에 \
                 공유 메모리 파일(`-shm`)을 만듭니다. {}",
                db.display(),
                folder.display(),
                hint.copy_elsewhere()
            )
        } else {
            anyhow::Error::new(error).context(format!("기록 DB `{}`를 열 수 없습니다", db.display()))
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

// --- 데이터 폴더 ---

/// 설계(config.md 「위치」)의 데이터 폴더 안 `talkloft.db`. 데이터 폴더를 정하는 일은 runtime 몫이라,
/// runtime 이 생기면 이 함수는 그쪽으로 옮긴다.
fn default_db_path() -> Result<PathBuf> {
    db_path_for(std::env::consts::OS, |key| std::env::var_os(key)).ok_or_else(|| {
        anyhow!(
            "이 OS({})의 데이터 폴더가 정해져 있지 않거나 환경 변수가 비어 있습니다. `--db`로 기록 DB 경로를 지정하세요",
            std::env::consts::OS
        )
    })
}

/// 데이터 폴더(`talkloft_runtime::paths`) 안의 `talkloft.db`. 설계에 없는 OS 는 `None`.
fn db_path_for(os: &str, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    Some(talkloft_runtime::paths::data_dir_for(os, env)?.join(talkloft_runtime::paths::DB_FILE))
}

// --- list ---

fn list_rows(store: &ReadOnlyStore, args: &ListArgs) -> Result<Vec<Row>> {
    let filter = playground::TraceFilter {
        since: args.since,
        profile: args.profile.clone(),
        tone_changed: args.tone_changed,
        fallback: args.fallback,
        corrected: args.corrected,
        limit: args.limit,
    };
    Ok(playground::select_traces(store, &filter)?)
}

fn render_list(rows: &[Row]) -> String {
    let mut out = String::new();
    if rows.is_empty() {
        w!(out, "조건에 맞는 받아쓰기가 없습니다.");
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
        w!(out, "  텍스트 기록이 없습니다.");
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
            "(변경 없음)".to_owned()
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

// --- 값 다루기 ---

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
    fn preview_flattens_and_cuts() {
        assert_eq!(preview("a|b\nc", 10), "a\\|b c");
        assert_eq!(preview("가나다라마", 3), "가나다…");
    }
}
