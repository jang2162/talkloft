//! `talkloft relay check <id> [--json]` (D-74 「크레이트 배치」): 설정의 릴레이(`pipeline.relays.<id>`)에 연결 확인을 한 번
//! 한다(`GET /v1/info`, 구현 안내 규칙 11 — 사람이 부를 때만). 설정 DB 는 읽기 전용으로 읽고, 그 릴레이의 토큰만 보안
//! 저장소에서 읽는다(다른 제공자의 키는 읽지 않는다). `--json` 이면 표준 출력에 JSON 값 하나만 쓴다(규칙 13).
//!
//! 토큰·주소의 userinfo 는 출력에 싣지 않는다. 업스트림 목록은 릴레이의 자기 신고다.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use talkloft_runtime::relay::relay_proto::{Destination, RelayInfo};
use talkloft_runtime::relay::{RelayCheckFailure, check, reads_this_bundle};

use crate::output;
use crate::settings::data_dir;

#[derive(Args)]
pub struct RelayArgs {
    #[command(subcommand)]
    command: RelayCommand,
    /// 데이터 폴더(설정 DB의 위치). 생략하면 이 OS의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum RelayCommand {
    /// 릴레이에 한 번 요청해 연결·토큰·버전과 업스트림 상태를 확인합니다
    Check {
        /// `pipeline.relays`의 릴레이 ID
        id: String,
        #[arg(long)]
        json: bool,
    },
}

impl RelayArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

pub fn run(args: RelayArgs) -> ExitCode {
    let RelayCommand::Check { id, json } = args.command;
    match run_check(args.data_dir, &id, json) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            if json {
                let value = json!({ "error": { "code": "cli", "message": format!("{error:#}") } });
                let _ = output::print(&format!("{value}\n"));
            } else {
                eprintln!("talkloft relay: {error:#}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run_check(data_dir_arg: Option<PathBuf>, id: &str, json: bool) -> Result<bool> {
    let dir = data_dir(data_dir_arg)?;
    let config = crate::playground::read_settings(&dir)?;
    let secrets = talkloft_runtime::secrets::system();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("tokio 런타임을 만들지 못했습니다")?;
    let result = runtime.block_on(check(&config, &secrets, id));
    let ok = result.is_ok();
    let text = if json {
        format!("{}\n", check_json(id, &result))
    } else {
        check_text(id, &result)
    };
    output::print(&text)?;
    Ok(ok)
}

/// `--json` 의 값: `{ relay, ok, info?, reads_bundle?, error? }`.
pub fn check_json(id: &str, result: &Result<RelayInfo, RelayCheckFailure>) -> Value {
    match result {
        Ok(info) => json!({
            "relay": id,
            "ok": true,
            "reads_bundle": reads_this_bundle(info),
            "info": info,
        }),
        Err(failure) => json!({
            "relay": id,
            "ok": false,
            "error": { "code": failure.code(), "message": failure.to_string() },
        }),
    }
}

/// 사람용 결과.
pub fn check_text(id: &str, result: &Result<RelayInfo, RelayCheckFailure>) -> String {
    let mut out = String::new();
    match result {
        Ok(info) => {
            let _ = writeln!(
                out,
                "릴레이 {id}: 연결됨 (릴레이 {}, 프로토콜 {}, 설정 묶음 스키마 {})",
                info.relay_version, info.protocol, info.bundle_schema
            );
            if !reads_this_bundle(info) {
                let _ = writeln!(
                    out,
                    "  경고: 릴레이가 이 앱의 설정 묶음(스키마 {})을 읽지 못합니다. 통합 처리 발화는 모두 단계별로 처리됩니다. 릴레이 이미지를 앱과 같은 버전으로 업데이트하세요",
                    talkloft_runtime::relay::BUNDLE_SCHEMA
                );
            }
            if info.upstreams.is_empty() {
                let _ = writeln!(out, "  업스트림 없음");
            }
            for u in &info.upstreams {
                let destination = match &u.destination {
                    Destination::OwnServer => "내 서버".to_owned(),
                    Destination::Cloud { vendor } => format!("클라우드 {vendor}"),
                };
                let _ = writeln!(
                    out,
                    "  {} {:<3} {} ({}, {}, {})",
                    u.id,
                    serde_plain(&u.role),
                    u.host,
                    destination,
                    serde_plain(&u.retention),
                    serde_plain(&u.status),
                );
            }
        }
        Err(failure) => {
            let _ = writeln!(
                out,
                "릴레이 {id}: 연결 확인 실패 ({}): {failure}",
                failure.code()
            );
        }
    }
    out
}

/// 열거값의 설정 글자(`own_server`, `up` …).
fn serde_plain(value: &impl serde::Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(bundle_schema: u32) -> RelayInfo {
        serde_json::from_value(json!({
            "protocol": 1, "relay_version": "0.1.0", "bundle_schema": bundle_schema,
            "upstreams": [
                { "id": "gpu", "role": "stt", "destination": { "kind": "own_server" },
                  "host": "10.0.0.5:8080", "retention": "not_stored", "status": "down" },
                { "id": "claude", "role": "llm", "destination": { "kind": "cloud", "vendor": "anthropic" },
                  "host": "api.anthropic.com", "retention": "vendor_policy", "status": "unchecked" }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_reachable_relay_is_reported_with_its_upstreams() {
        let ok = Ok(info(talkloft_runtime::relay::BUNDLE_SCHEMA));
        let value = check_json("home", &ok);
        assert_eq!(value["ok"], true);
        assert_eq!(value["reads_bundle"], true);
        assert_eq!(value["info"]["upstreams"][0]["status"], "down");
        let text = check_text("home", &ok);
        assert!(text.contains("릴레이 home: 연결됨"), "{text}");
        assert!(
            text.contains("gpu stt 10.0.0.5:8080 (내 서버, not_stored, down)"),
            "{text}"
        );
        assert!(text.contains("클라우드 anthropic"), "{text}");
        assert!(!text.contains("경고"), "{text}");
    }

    #[test]
    fn an_older_relay_is_warned_about() {
        let old = Ok(info(1));
        assert_eq!(check_json("home", &old)["reads_bundle"], false);
        assert!(check_text("home", &old).contains("경고"));
    }

    #[test]
    fn failures_carry_a_code() {
        let failed = Err(RelayCheckFailure::UnknownRelay("nowhere".into()));
        let value = check_json("nowhere", &failed);
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], "unknown_relay");
        let failed = Err(RelayCheckFailure::Check(
            talkloft_runtime::relay::RelayCheckError::Unauthorized,
        ));
        assert_eq!(check_json("home", &failed)["error"]["code"], "unauthorized");
        assert!(check_text("home", &failed).contains("(unauthorized)"));
    }
}
