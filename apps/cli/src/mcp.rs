//! `talkloft mcp`: stdio MCP 서버(playground.md 「MCP 서버」). 프로토콜·도구·확인·가리기는 `talkloft-mcp` 가 하고,
//! 이 파일은 그 [`Backend`] 를 CLI 명령과 같은 함수로 구현한다 — 도구 결과가 그 명령의 `--json` 과 같다.
//!
//! 표준 출력은 MCP 메시지 전용이다(규칙 13). 안내는 표준 오류에, 로그는 데이터 폴더의 `logs/mcp-*.log` 에만 쓴다
//! (`main` 이 `LogKind::Mcp` 로 건다).

use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::anyhow;
use clap::Args;
use serde_json::Value;
use talkloft_core::playground::{
    self, ExperimentRequest, MissingProfile, PlaygroundError, TraceFilter,
};
use talkloft_mcp::{
    Backend, BackendError, BackendResult, Confirmed, Options, ProposeRequest, StatsRequest,
};

use crate::proposal::ProposeOptions;

#[derive(Args)]
pub struct McpArgs {
    /// 데이터 폴더(설정 DB·기록 DB의 위치). 로그도 그 아래 logs/에 저장합니다. 생략하면 이 OS의 기본 위치
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// 받아쓴 본문과 프롬프트 본문 대신 길이와 차이 위치만 보냅니다(에이전트의 모델 제공자에게 본문을 보내지 않음)
    #[arg(long)]
    redact: bool,
}

impl McpArgs {
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }
}

pub fn run(args: McpArgs) -> ExitCode {
    let data_dir = match crate::settings::data_dir(args.data_dir) {
        Ok(dir) => dir,
        Err(error) => {
            eprintln!("talkloft mcp: {error:#}");
            return ExitCode::FAILURE;
        }
    };
    let options = Options {
        redact: args.redact,
    };
    // 클라이언트의 MCP 로그에 남는 안내. 에이전트에게는 `initialize` 의 `instructions` 와 첫 결과(도구·리소스)로 간다.
    eprintln!(
        "talkloft mcp: stdio MCP 서버(데이터 폴더 {}). {}",
        data_dir.display(),
        if options.redact {
            talkloft_mcp::REDACTED_NOTICE
        } else {
            talkloft_mcp::PRIVACY_NOTICE
        }
    );
    tracing::info!(redact = options.redact, "mcp server started");
    let backend = CliBackend { data_dir };
    let result = talkloft_mcp::serve(&backend, options, io::stdin().lock(), io::stdout().lock());
    tracing::info!(ok = result.is_ok(), "mcp server stopped");
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("talkloft mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

/// CLI 명령의 값 함수들을 부르는 백엔드. 실패 문구는 CLI 가 표준 오류에 쓰는 것과 같다.
struct CliBackend {
    data_dir: PathBuf,
}

impl CliBackend {
    fn dir(&self) -> Option<PathBuf> {
        Some(self.data_dir.clone())
    }

    fn history_db(&self) -> anyhow::Result<talkloft_store::ReadOnlyStore> {
        crate::traces::open(
            &self.data_dir.join(talkloft_runtime::paths::DB_FILE),
            crate::traces::DbHint::DataDir,
        )
    }
}

/// 실패 문구는 CLI 와 같다. 없는 발화·프로필은 「없음」으로 표시한다(리소스 읽기가 `-32002` 로 돌린다).
fn done(result: anyhow::Result<Value>) -> BackendResult {
    result.map_err(|error| {
        let message = format!("{error:#}");
        match error.downcast_ref::<PlaygroundError>() {
            Some(PlaygroundError::UnknownTrace(_) | PlaygroundError::UnknownProfile(_)) => {
                BackendError::not_found(message)
            }
            _ => BackendError::from(message),
        }
    })
}

/// 예상 호출 수가 한도를 넘었다. core 가 제공자를 하나도 부르지 않고 거부했다.
fn too_many_calls(estimated: u64, limit: u64) -> anyhow::Error {
    anyhow!(
        "예상 호출 수 {estimated}회가 한 번에 허용하는 {limit}회를 넘습니다(아무것도 부르지 않았습니다). 트레이스나 변형을 줄이거나, 사용자에게 비용을 확인받은 뒤 `confirm_calls: true`로 다시 호출하세요"
    )
}

impl Backend for CliBackend {
    fn list_traces(&self, filter: TraceFilter) -> BackendResult {
        done((|| {
            let store = self.history_db()?;
            let rows = playground::select_traces(&store, &filter)?;
            Ok(playground::trace_list_json(&rows))
        })())
    }

    fn get_trace(&self, id: &str, prompt: bool) -> BackendResult {
        done((|| {
            Ok(playground::trace_detail(&self.history_db()?, id, prompt)?)
        })())
    }

    fn diff_trace(&self, id: &str) -> BackendResult {
        done((|| Ok(playground::trace_diff(&self.history_db()?, id)?))())
    }

    fn get_prompt(&self, profile: Option<&str>, layers: bool) -> BackendResult {
        done(crate::playground::prompt_view_in(self.dir(), profile).map(|v| v.to_json(layers)))
    }

    fn run_experiment(&self, request: ExperimentRequest, confirm_calls: bool) -> BackendResult {
        done(
            crate::playground::run_experiment(self.dir(), request, confirm_calls, too_many_calls)
                .map(|report| report.to_json()),
        )
    }

    fn propose(&self, request: ProposeRequest) -> BackendResult {
        let options =
            ProposeOptions::new(request.traces, request.eval_manifest, request.confirm_calls);
        done(
            crate::proposal::make_proposal(
                self.dir(),
                request.patch,
                MissingProfile::Error,
                options,
                too_many_calls,
            )
            .map(|proposed| crate::proposal::proposal_json(&proposed)),
        )
    }

    fn apply(&self, _confirmed: Confirmed, proposal_id: &str, force: bool) -> BackendResult {
        done(
            crate::proposal::apply_at(self.dir(), proposal_id, force)
                .map(|applied| crate::proposal::apply_json(&applied)),
        )
    }

    fn rollback(&self, _confirmed: Confirmed, change_id: &str) -> BackendResult {
        done(
            crate::proposal::rollback_at(self.dir(), change_id, true)
                .map(|rolled| crate::proposal::rollback_json(&rolled)),
        )
    }

    fn history(&self, limit: u32) -> BackendResult {
        done(
            crate::proposal::history_at(self.dir(), limit)
                .map(|(changes, versions)| crate::proposal::history_json(&changes, &versions)),
        )
    }

    fn stats(&self, request: StatsRequest) -> BackendResult {
        let options = crate::stats::StatsOptions {
            since: request.since.as_deref(),
            until: request.until.as_deref(),
            group_by: request.group_by.map(|by| by.as_str()),
            profile: request.profile.as_deref(),
            app: request.app.as_deref(),
        };
        done(crate::stats::stats_report(self.dir(), &options).map(|report| report.to_json()))
    }
}
