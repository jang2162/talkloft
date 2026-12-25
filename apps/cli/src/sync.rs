//! `talkloft sync status·now` (D-71 「크레이트 배치」: 에이전트가 동기화 상태를 읽을 수 있게, `--json`)와 키 교체·복구
//! (`rotate-key`·`recover`·`unlock`, D-79).
//!
//! 연결은 앱의 「동기화」 화면에서 한다. CLI 는 설정 DB를 만들지 않고 판을 올리지 않는다. `status` 는 설정 DB 만 읽고
//! 서버에 묻지 않는다. `now` 는 연결했을 때만 그 서버 하나와 한 번 동기화한다(구현 안내 규칙 11 의 「지금 동기화」).
//! 받은 값은 앱과 같은 검증을 지나고(`talkloft_runtime::sync::SettingsGate`), 앱이 켜져 있으면 2초 안에 알아챈다.
//! `--json` 이면 표준 출력에는 JSON 값 하나만 쓴다(규칙 13).
//!
//! 복구 암호문구는 명령줄 인자로 받지 않는다(프로세스 목록·셸 기록에 남는다). 표준 입력의 첫 줄로만 받고, 출력에는
//! 동기화 키·암호문구·복구본이 나오지 않는다.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use secrecy::SecretString;
use serde_json::{Value, json};
use talkloft_config::Platform;
use talkloft_runtime::sync::{SyncDriver, SyncOutcome, SyncProblem, SyncStatus};

use crate::output;
use crate::settings::{data_dir, device_id};

#[derive(Args)]
pub struct SyncArgs {
    #[command(subcommand)]
    command: SyncCommand,
    /// 데이터 폴더(설정 DB의 위치). 생략하면 이 OS의 기본 위치
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum SyncCommand {
    /// 연결·마지막 동기화·업로드하지 못한 변경·항목별 켜짐과 보류. 서버에 요청하지 않습니다
    Status(OutputArgs),
    /// 지금 한 번 동기화합니다(연결된 경우에만 서버에 보냅니다)
    Now(OutputArgs),
    /// 동기화 키를 변경합니다(해제한 기기가 이전 키를 알고 있을 때). 다른 기기는 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 복구합니다
    RotateKey(RotateArgs),
    /// 복구 초대 링크(`<서버 주소>/recover/<코드>`)로 기존 계정에 연결하고 복구 암호문구(표준 입력 첫 줄)로 키를 복구합니다
    Recover(RecoverArgs),
    /// 복구 암호문구(표준 입력 첫 줄)로 서버의 복구본을 열어 동기화 키를 복구합니다(다른 기기가 키를 변경했을 때)
    Unlock(OutputArgs),
}

#[derive(Args)]
struct RotateArgs {
    /// 새 키의 복구본을 잠글 복구 암호문구를 표준 입력 첫 줄에서 읽습니다
    #[arg(
        long,
        conflicts_with = "no_recovery",
        required_unless_present = "no_recovery"
    )]
    passphrase_stdin: bool,
    /// 복구본 없이 변경합니다. 서버의 이전 복구본은 삭제됩니다(모든 기기를 잃으면 서버의 데이터를 열 수 없습니다)
    #[arg(long)]
    no_recovery: bool,
    #[command(flatten)]
    out: OutputArgs,
}

#[derive(Args)]
struct RecoverArgs {
    /// 관리자가 만든 복구 초대 링크
    link: String,
    #[command(flatten)]
    out: OutputArgs,
}

#[derive(Args)]
struct OutputArgs {
    #[arg(long)]
    json: bool,
}

impl SyncArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

pub fn run(args: SyncArgs) -> ExitCode {
    let (json, result) = match args.command {
        SyncCommand::Status(out) => (out.json, run_status(args.data_dir, out.json)),
        SyncCommand::Now(out) => (out.json, run_now(args.data_dir, out.json)),
        SyncCommand::RotateKey(rotate) => (
            rotate.out.json,
            run_rotate(args.data_dir, rotate.passphrase_stdin, rotate.out.json),
        ),
        SyncCommand::Recover(recover) => (
            recover.out.json,
            run_recover(args.data_dir, Some(&recover.link), recover.out.json),
        ),
        SyncCommand::Unlock(out) => (out.json, run_recover(args.data_dir, None, out.json)),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            if json {
                let value = json!({ "error": { "kind": "cli", "message": format!("{error:#}") } });
                let _ = output::print(&format!("{value}\n"));
            } else {
                eprintln!("talkloft sync: {error:#}");
            }
            ExitCode::FAILURE
        }
    }
}

fn driver(data_dir_arg: Option<PathBuf>) -> Result<SyncDriver> {
    let dir = data_dir(data_dir_arg)?;
    let device = device_id(&dir)?;
    Ok(SyncDriver::new(
        dir,
        Platform::current(),
        talkloft_runtime::secrets::system(),
        device,
        talkloft_runtime::device::host_name(),
    ))
}

fn problem_json(problem: &SyncProblem) -> Value {
    json!({ "kind": problem.kind(), "message": problem.to_string() })
}

fn run_status(data_dir_arg: Option<PathBuf>, json: bool) -> Result<bool> {
    let driver = driver(data_dir_arg)?;
    let status = match driver.status() {
        Ok(status) => status,
        Err(problem) => return report_problem(&problem, json),
    };
    if json {
        output::print(&format!("{}\n", serde_json::to_value(&status)?))?;
    } else {
        output::print(&status_text(&status))?;
    }
    Ok(true)
}

fn run_now(data_dir_arg: Option<PathBuf>, json: bool) -> Result<bool> {
    let driver = driver(data_dir_arg)?;
    match runtime()?.block_on(driver.sync_now()) {
        Ok(outcome) => {
            if json {
                output::print(&format!("{}\n", json!({ "outcome": outcome })))?;
            } else {
                output::print(&outcome_text(&outcome))?;
            }
            Ok(true)
        }
        Err(problem) => report_problem(&problem, json),
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("tokio 런타임을 만들지 못했습니다")
}

/// 표준 입력의 첫 줄(끝의 줄바꿈을 뗀다). 비어 있으면 오류다.
fn passphrase_from_stdin() -> Result<SecretString> {
    let mut line = zeroize::Zeroizing::new(String::new());
    std::io::stdin()
        .read_line(&mut line)
        .context("표준 입력에서 복구 암호문구를 읽지 못했습니다")?;
    let trimmed = line.trim_end_matches(['\r', '\n']);
    anyhow::ensure!(
        !trimmed.is_empty(),
        "표준 입력의 첫 줄에 복구 암호문구를 입력하세요"
    );
    Ok(SecretString::from(trimmed.to_owned()))
}

fn run_rotate(data_dir_arg: Option<PathBuf>, with_passphrase: bool, json: bool) -> Result<bool> {
    let passphrase = with_passphrase.then(passphrase_from_stdin).transpose()?;
    let driver = driver(data_dir_arg)?;
    match runtime()?.block_on(driver.rotate_key(passphrase.as_ref())) {
        Ok(outcome) => {
            if json {
                output::print(&format!("{}\n", json!({ "rotated": outcome })))?;
            } else {
                let mut text = format!("동기화 키를 변경했습니다(버전 {})\n", outcome.key_version);
                text.push_str(if outcome.recovery_set {
                    "새 키의 복구본을 서버에 저장했습니다\n"
                } else {
                    "서버의 이전 복구본을 삭제했습니다(모든 기기를 잃으면 서버의 데이터를 열 수 없습니다)\n"
                });
                text.push_str(
                    "다른 기기는 이 기기의 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 복구하세요\n",
                );
                if let Err(error) = &outcome.sync {
                    text.push_str(&format!(
                        "이어진 동기화가 실패했습니다: {} ({}). 다음 동기화에서 이어서 합니다\n",
                        error.message, error.kind
                    ));
                }
                output::print(&text)?;
            }
            Ok(true)
        }
        Err(problem) => report_problem(&problem, json),
    }
}

fn run_recover(data_dir_arg: Option<PathBuf>, link: Option<&str>, json: bool) -> Result<bool> {
    let passphrase = passphrase_from_stdin()?;
    let driver = driver(data_dir_arg)?;
    let result = runtime()?.block_on(async {
        match link {
            Some(link) => driver.connect_recovery(link, &passphrase).await.map(|_| ()),
            None => driver.recover_key(&passphrase).await.map(|_| ()),
        }
    });
    match result {
        Ok(()) => {
            if json {
                output::print(&format!("{}\n", json!({ "recovered": true })))?;
            } else {
                output::print(
                    "동기화 키를 복구했습니다. `talkloft sync now`가 서버의 값을 받아 이 기기의 값과 병합합니다\n",
                )?;
            }
            Ok(true)
        }
        Err(problem) => report_problem(&problem, json),
    }
}

fn report_problem(problem: &SyncProblem, json: bool) -> Result<bool> {
    if json {
        output::print(&format!("{}\n", json!({ "error": problem_json(problem) })))?;
    } else {
        eprintln!("talkloft sync: {problem}");
    }
    Ok(false)
}

fn status_text(status: &SyncStatus) -> String {
    let Some(connection) = &status.connection else {
        return "동기화 서버에 연결하지 않았습니다(앱의 ‘동기화’ 화면에서 연결하세요)\n".to_owned();
    };
    let mut text = format!(
        "서버        {}\n이 기기      {}\n마지막 동기화 {}\n업로드 대기  {}\n",
        connection.server_url,
        connection.device_id,
        status
            .last_synced_at
            .map_or_else(|| "기록 없음".to_owned(), local_time),
        status.pending,
    );
    for scope in &status.scopes {
        let state = match (&scope.held, scope.enabled) {
            (Some(reason), _) => format!(
                "보류 ({})",
                serde_json::to_value(reason).unwrap_or_default()
            ),
            (None, true) => "켜짐".to_owned(),
            (None, false) => "꺼짐".to_owned(),
        };
        text.push_str(&format!("{:<11} {state}\n", scope.scope));
    }
    // 상태는 보안 저장소를 읽지 않는다. 키 판·키 없음·교체 중은 그 실행이 키를 다룬 뒤에야 알고, 이 명령은 실행마다 새
    // 프로세스라 늘 「모름」이다(`--json` 의 `null`). `talkloft sync now` 의 오류(`missing_secret`·`stale_key`)가 실제 값이다.
    match (status.needs_key, status.rotating) {
        (Some(needs_key), Some(rotating)) => text.push_str(&format!(
            "동기화 키    {}{}\n",
            if needs_key {
                "설정 안 됨(복구 암호문구로 복구합니다)".to_owned()
            } else {
                status
                    .key_version
                    .map_or_else(|| "설정됨".to_owned(), |v| format!("버전 {v}"))
            },
            if rotating {
                ", 교체가 끝나지 않음"
            } else {
                ""
            }
        )),
        _ => text.push_str(
            "동기화 키    이 명령은 보안 저장소를 읽지 않습니다(`talkloft sync now`가 키를 사용합니다)\n",
        ),
    }
    if let Some(error) = &status.last_error {
        text.push_str(&format!(
            "마지막 오류   {} ({})\n",
            error.message, error.kind
        ));
    }
    text
}

fn outcome_text(outcome: &SyncOutcome) -> String {
    let mut text = format!(
        "받은 항목 {}, 업로드 {}/{}\n",
        outcome.received, outcome.accepted, outcome.sent
    );
    for (scope, n) in &outcome.applied {
        text.push_str(&format!("{scope}: {n}개 변경됨\n"));
    }
    for (scope, n) in &outcome.overwritten {
        text.push_str(&format!(
            "{scope}: 이 기기의 변경 {n}개가 다른 기기의 더 나중 값으로 변경됨\n"
        ));
    }
    for (scope, reason) in &outcome.held {
        text.push_str(&format!(
            "{scope}: 보류 ({})\n",
            serde_json::to_value(reason).unwrap_or_default()
        ));
    }
    if outcome.rewound {
        text.push_str("서버가 이전 상태로 복원되어 처음부터 다시 받았습니다\n");
    }
    if outcome.gave_up {
        text.push_str("업로드가 세 번 거절되어 중지했습니다. 다음 동기화에서 다시 시도합니다\n");
    }
    text
}

fn local_time(millis: i64) -> String {
    jiff::Timestamp::from_millisecond(millis)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| millis.to_string())
}
