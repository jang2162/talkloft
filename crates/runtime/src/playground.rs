//! 플레이그라운드 서비스(core `playground`)에 넣을 재료(설정으로 만든 LLM 체인, 실행 결과 파일)와, 설정 DB 의 쓰기
//! 경로를 지나는 제안 적용·되돌리기(`prompt apply`·`rollback`)와 이력(`prompt history`).
//!
//! core 는 네트워크와 파일을 모르므로(규칙 1) 체인은 [`AssemblyChains`] 가 앱과 같은 [`Assembly`] 로 만들고, 결과는
//! [`RunFiles`] 가 데이터 폴더 `playground/runs/` 에 JSONL 로 쓴다(playground.md 「저장소 변경」 끝). 둘 다 기록 DB 와
//! 설정 DB 에 쓰지 않는다.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use std::collections::HashMap;

use serde_json::{Value, json};
use talkloft_config::settings::{Change, Part};
use talkloft_config::{ConfigSet, Platform};
use talkloft_core::LlmChain;
use talkloft_core::playground::{
    ExperimentKind, LlmChains, PatchRecord, ProposalOutcome, RunSink, RunWriter, USER_LAYER_PARTS,
    VariantChains, base_digest, changed_prompt_versions, preview_warnings,
};
use talkloft_store::{
    DeviceId, NewPromptProposal, PlaygroundStore, PromptProposal, PromptVersionSource, ProposalId,
    ProposalStatus, ReadOnlyStore, SensitiveText, SettingsChange, SettingsChangeId,
    SettingsChangeSource, SettingsStore,
};

use crate::secrets::Secrets;
use crate::settings::{
    Edit, LoadedSettings, UndoPreview, WriteError, Written, read_checked, undo_preview,
    write_agent_apply,
};
use talkloft_host::Assembly;

/// 데이터 폴더 안 실행 결과 폴더.
pub const RUNS_DIR: &str = "playground/runs";

/// 변형마다 그 설정으로 [`Assembly`] 를 만들어 체인을 낸다. 앱과 같은 제공자 설정과 API 키(보안 저장소)를 쓴다
/// (playground.md 「전체 구조」).
pub struct AssemblyChains {
    secrets: Secrets,
}

impl AssemblyChains {
    pub fn new(secrets: Secrets) -> Self {
        Self { secrets }
    }
}

impl LlmChains for AssemblyChains {
    fn prepare(&self, settings: Arc<ConfigSet>) -> Result<Box<dyn VariantChains>, String> {
        let assembly = Assembly::build(settings, &self.secrets).map_err(|e| e.to_string())?;
        Ok(Box::new(AssemblyVariant(assembly)))
    }
}

struct AssemblyVariant(Assembly);

impl VariantChains for AssemblyVariant {
    fn chain(&self, names: &[String]) -> Result<LlmChain, String> {
        self.0.llm_chain(names).map_err(|e| e.to_string())
    }

    /// 키를 얻지 못한 제공자. 그 제공자는 `auth` 로 실패하고 체인의 다음 칸으로 간다. 제공자 이름과 사유만 싣는다.
    fn warnings(&self) -> Vec<String> {
        self.0
            .key_problems()
            .iter()
            .map(|p| {
                format!(
                    "LLM 제공자 `{}`의 키를 얻지 못했습니다({}). 이 제공자는 실패하고 체인의 다음 칸으로 갑니다",
                    p.provider, p.error
                )
            })
            .collect()
    }
}

/// `<데이터 폴더>/playground/runs/<실행 ID>-<replay|compare>.jsonl` 에 쓴다. 받아쓴 내용이 들어 있어 unix 에서는
/// 새로 만드는 폴더를 0700, 파일을 0600 으로 만든다. 같은 이름이 있으면 덮지 않고 실패한다. 지우지 않는다 — 지우는
/// 것은 사람 몫이다.
pub struct RunFiles {
    dir: PathBuf,
}

impl RunFiles {
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join(RUNS_DIR),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl RunSink for RunFiles {
    fn open(&self, run_id: &str, kind: ExperimentKind) -> Result<Box<dyn RunWriter>, String> {
        let path = self.dir.join(format!("{run_id}-{}.jsonl", kind.as_str()));
        let file =
            create_private(&self.dir, &path).map_err(|e| format!("`{}`: {e}", path.display()))?;
        Ok(Box::new(RunFile { path, file }))
    }
}

/// 열린 실행 파일. 줄마다 바로 쓴다(버퍼에 모으지 않는다) — 중간에 끊겨도 쓴 줄이 남는다.
struct RunFile {
    path: PathBuf,
    file: fs::File,
}

impl RunWriter for RunFile {
    fn line(&mut self, line: &str) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        self.file
            .write_all(&bytes)
            .map_err(|e| format!("`{}`: {e}", self.path.display()))
    }

    fn finish(self: Box<Self>) -> Result<String, String> {
        self.file
            .sync_all()
            .map_err(|e| format!("`{}`: {e}", self.path.display()))?;
        Ok(self.path.display().to_string())
    }
}

fn create_private(dir: &Path, path: &Path) -> std::io::Result<fs::File> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        builder.mode(0o700);
        options.mode(0o600);
    }
    builder.create(dir)?;
    options.open(path)
}

// --- 제안 기록·적용·되돌리기·이력 (playground.md 「CLI」 `prompt propose`·`apply`·`rollback`·`history`) ---

/// 회귀 확인을 마친 제안을 기록 DB 에 열린(`open`) 제안으로 남긴다. 제안 행을 넣는 길은 이것 하나다(CLI·MCP) — 행의
/// 변경안·미리보기(경고 포함)가 늘 회귀 확인 결과에서 오므로, 확인을 거치지 않은 「경고 없는 열린 제안」이 생기지
/// 않는다.
pub fn record_proposal(
    history: &PlaygroundStore,
    device_id: DeviceId,
    outcome: &ProposalOutcome,
) -> Result<PromptProposal, talkloft_store::Error> {
    history.insert_prompt_proposal(&NewPromptProposal {
        device_id,
        patch_json: SensitiveText::new(outcome.patch_json.to_string()),
        preview_json: Some(SensitiveText::new(outcome.preview_json().to_string())),
        status: ProposalStatus::Open,
    })
}

/// 적용 결과.
#[derive(Debug)]
pub struct AppliedProposal {
    pub proposal: ProposalId,
    pub written: Written,
    /// 이번 적용으로 바뀐 프롬프트 버전(출처 `agent_apply` 로 남겼다).
    pub prompt_versions: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("제안 `{0}`이 없습니다")]
    UnknownProposal(ProposalId),
    #[error("제안 `{id}`은 이미 `{status}`입니다. 열린(`open`) 제안만 적용합니다")]
    NotOpen { id: ProposalId, status: String },
    #[error(
        "제안 `{id}`에 회귀 확인 경고가 있어 적용하지 않았습니다:\n{}\n결과를 사람이 확인했으면 `--force`로 적용하세요",
        .warnings.iter().map(|w| format!("- {w}")).collect::<Vec<_>>().join("\n")
    )]
    Warned {
        id: ProposalId,
        warnings: Vec<String>,
    },
    #[error("{0}")]
    BadRecord(String),
    #[error(transparent)]
    Write(#[from] WriteError),
    /// 설정 DB 에는 적용했다(변경 기록이 있다). 기록 DB 에 프롬프트 버전·적용 표시를 남기지 못했다.
    #[error(
        "설정은 적용했습니다(변경 기록 `{change}`). 기록 DB에 프롬프트 버전·적용 표시를 남기지 못했습니다: {error}"
    )]
    Unrecorded {
        change: SettingsChangeId,
        error: talkloft_store::Error,
    },
    #[error("기록 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 제안을 적용한다(D-17, config.md 「에이전트 제안」). 열린 제안만, 경고가 있으면 `force` 일 때만.
///
/// 설정 DB: 쓰기 잠금을 잡고 다시 읽은 값에서 제안이 바꾸는 몫들의 해시가 제안 때와 같은지 보고(그사이 바뀌었으면
/// 거부), 같으면 그 값에 변경안을 다시 얹어 검증한 뒤 쓴다. 변경 기록 출처는 `agent_apply` 다. 그 뒤 기록 DB 에 바뀐
/// 프롬프트 버전을 출처 `agent_apply` 로 남기고 제안을 `applied` 로 바꾼다(적용 기록: 변경 기록 ID·프롬프트 버전).
pub fn apply_proposal(
    settings: &mut SettingsStore,
    history: &PlaygroundStore,
    device_id: DeviceId,
    platform: Platform,
    id: ProposalId,
    force: bool,
) -> Result<AppliedProposal, ApplyError> {
    let proposal = history
        .read()
        .get_prompt_proposal(&id)?
        .ok_or(ApplyError::UnknownProposal(id))?;
    if proposal.status != ProposalStatus::Open {
        return Err(ApplyError::NotOpen {
            id,
            status: proposal.status.to_string(),
        });
    }
    let record = PatchRecord::parse(proposal.patch_json.expose()).map_err(ApplyError::BadRecord)?;
    let preview: Value = match &proposal.preview_json {
        Some(text) => serde_json::from_str(text.expose()).map_err(|e| {
            ApplyError::BadRecord(format!("제안의 미리보기를 읽지 못했습니다: {e}"))
        })?,
        None => Value::Null,
    };
    let warnings = preview_warnings(&preview);
    if !warnings.is_empty() && !force {
        return Err(ApplyError::Warned { id, warnings });
    }

    let names = |parts: &[Part]| {
        parts
            .iter()
            .map(|p| p.name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let written = write_agent_apply(settings, device_id, platform, |before| {
        if base_digest(before, &record.parts) != record.base_digest {
            return Err(format!(
                "제안한 뒤 이 제안이 변경하는 항목({})의 설정이 변경되었습니다. 현재 설정으로 다시 `propose`하세요",
                names(&record.parts)
            ));
        }
        let applied = record
            .patch
            .apply(before, record.missing_profiles)
            .map_err(|problems| problems.join("\n"))?;
        // 해시는 제안 때 바뀌던 몫만 본다. 그때 건너뛴 항목의 몫(이미 있던 줄)이나 팩의 없던 프로필이 그사이 달라져
        // 이번에 바뀌게 됐다면, 미리보기·회귀 확인이 본 적 없는 몫을 쓰게 된다 — 거부한다.
        if applied.parts != record.parts {
            return Err(format!(
                "적용하면 변경되는 항목({})이 제안할 때({})와 다릅니다(다른 곳에서 설정을 변경했습니다). 현재 설정으로 다시 `propose`하세요",
                names(&applied.parts),
                names(&record.parts)
            ));
        }
        let values = applied
            .parts
            .iter()
            .map(|&part| applied.after.part(part))
            .collect();
        Ok((Change::ReplaceParts(values), applied.parts))
    })?;
    let change = written
        .change
        .clone()
        .expect("에이전트 적용은 변경 기록을 남긴다");
    tracing::info!(proposal = %id, change = %change.id, "prompt proposal applied");

    let record_history = || -> Result<Vec<String>, talkloft_store::Error> {
        let versions = written
            .before
            .to_config_set(platform)
            .ok()
            .map(|before| {
                changed_prompt_versions(
                    &before.value,
                    &written.loaded.set,
                    PromptVersionSource::AgentApply,
                    device_id,
                )
            })
            .unwrap_or_default();
        let mut ids = Vec::with_capacity(versions.len());
        for version in &versions {
            ids.push(history.save_prompt_version(version)?.id.as_str().to_owned());
        }
        let mut preview = preview;
        preview["applied"] = json!({
            "change_id": change.id.to_string(),
            "prompt_version_ids": ids,
            "applied_at_ms": change.created_at.0,
        });
        history.mark_prompt_proposal_applied(&id, &SensitiveText::new(preview.to_string()))?;
        Ok(ids)
    };
    let prompt_versions = record_history().map_err(|error| ApplyError::Unrecorded {
        change: change.id,
        error,
    })?;
    tracing::info!(
        proposal = %id,
        prompt_versions = prompt_versions.len(),
        "prompt proposal recorded"
    );
    Ok(AppliedProposal {
        proposal: id,
        written,
        prompt_versions,
    })
}

/// 되돌리기 결과.
#[derive(Debug)]
pub struct RolledBack {
    pub preview: UndoPreview,
    pub written: Written,
    /// 되돌려 바뀐 프롬프트 버전(출처 `rollback`).
    pub prompt_versions: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum RollbackError {
    #[error("변경 기록 `{0}`이 없습니다(최근 50개만 남습니다)")]
    UnknownChange(SettingsChangeId),
    #[error(
        "변경 기록 `{id}`은 `{origin}` 기록입니다. `prompt rollback`은 에이전트 적용(`agent_apply`) 기록만 되돌립니다(다른 기록은 `talkloft settings undo`)"
    )]
    NotAgentApply {
        id: SettingsChangeId,
        origin: String,
    },
    #[error(
        "되돌리면 설정 검증에 실패해 되돌리지 않습니다(그 뒤 다른 항목이 변경되었습니다):\n{0}"
    )]
    Invalid(talkloft_config::Diagnostics),
    #[error("{0}")]
    Unreadable(String),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(
        "설정은 되돌렸습니다(변경 기록 `{change}`). 기록 DB에 프롬프트 버전을 남기지 못했습니다: {error}"
    )]
    Unrecorded {
        change: SettingsChangeId,
        error: talkloft_store::Error,
    },
    #[error("설정 DB: {0}")]
    Store(#[from] talkloft_store::Error),
}

/// 되돌리기 미리보기(쓰지 않는다): 대상이 `agent_apply` 기록인지 보고, 되돌린 값과 그 검증 결과. 읽기 전용 연결로도
/// 부를 수 있다.
pub fn rollback_preview(
    settings: &SettingsStore,
    platform: Platform,
    id: SettingsChangeId,
) -> Result<(UndoPreview, LoadedSettings), RollbackError> {
    let record = settings
        .get_change(&id)?
        .ok_or(RollbackError::UnknownChange(id))?;
    if record.source != SettingsChangeSource::AgentApply {
        return Err(RollbackError::NotAgentApply {
            id,
            origin: record.source.to_string(),
        });
    }
    let current = read_checked(settings, platform)
        .map_err(|unreadable| RollbackError::Unreadable(unreadable.to_string()))?;
    let preview = undo_preview(&current.settings, record, platform)?;
    if let Err(errors) = &preview.check {
        return Err(RollbackError::Invalid(errors.clone()));
    }
    Ok((preview, current))
}

/// 에이전트 적용 기록 하나를 되돌린다(`talkloft settings undo` 와 같은 되돌리기, 변경 기록 출처 `undo`). 대상이
/// `agent_apply` 기록이 아니면 거부한다([`rollback_preview`]). 되돌린 뒤 바뀐 프롬프트 버전을 출처 `rollback` 으로
/// 기록 DB 에 남긴다. 버전 비교의 「전」은 쓰기 잠금 안에서 다시 읽은 값([`Written::before`])이다 — 미리보기 뒤에
/// 다른 쓰기가 끼어도 실제로 되돌린 전·후를 견준다.
pub fn rollback(
    settings: &mut SettingsStore,
    history: &PlaygroundStore,
    device_id: DeviceId,
    platform: Platform,
    id: SettingsChangeId,
) -> Result<RolledBack, RollbackError> {
    let (preview, _) = rollback_preview(settings, platform, id)?;
    let written = crate::settings::write(settings, device_id, platform, Edit::Undo(id))?;
    let change = written
        .change
        .clone()
        .expect("되돌리기는 변경 기록을 남긴다");
    tracing::info!(rolled_back = %id, change = %change.id, "prompt change rolled back");
    let versions = written
        .before
        .to_config_set(platform)
        .map(|before| {
            changed_prompt_versions(
                &before.value,
                &written.loaded.set,
                PromptVersionSource::Rollback,
                device_id,
            )
        })
        .unwrap_or_default();
    let mut prompt_versions = Vec::with_capacity(versions.len());
    for version in &versions {
        let saved =
            history
                .save_prompt_version(version)
                .map_err(|error| RollbackError::Unrecorded {
                    change: change.id,
                    error,
                })?;
        prompt_versions.push(saved.id.as_str().to_owned());
    }
    Ok(RolledBack {
        preview,
        written,
        prompt_versions,
    })
}

/// `prompt history` 의 변경 기록 한 줄.
#[derive(Debug, Clone)]
pub struct HistoryChange {
    pub change: SettingsChange,
    /// `agent_apply` 면 그 제안.
    pub proposal: Option<String>,
    /// `agent_apply` 면 그 적용으로 바뀐 프롬프트 버전.
    pub prompt_versions: Vec<String>,
}

/// `prompt history` 의 프롬프트 버전 한 줄.
#[derive(Debug, Clone)]
pub struct HistoryVersion {
    pub id: String,
    pub created_at: talkloft_store::UnixMillis,
    pub source: PromptVersionSource,
    pub base_version: String,
    /// 이 버전을 만든 변경 기록(에이전트 적용으로 남긴 것만 안다).
    pub change: Option<String>,
}

/// 이력: 사용자 층 몫을 바꾼 변경 기록(새것부터)과 프롬프트 버전(새것부터, 최근 `limit`).
pub fn prompt_history(
    settings: &SettingsStore,
    history: &ReadOnlyStore,
    limit: u32,
) -> Result<(Vec<HistoryChange>, Vec<HistoryVersion>), talkloft_store::Error> {
    let user_parts: Vec<&str> = USER_LAYER_PARTS.iter().map(|p| p.name()).collect();
    let mut applied: HashMap<String, (String, Vec<String>)> = HashMap::new();
    for proposal in history.applied_prompt_proposals(talkloft_store::SETTINGS_CHANGE_KEEP)? {
        let Some(preview) = proposal
            .preview_json
            .as_ref()
            .and_then(|t| serde_json::from_str::<Value>(t.expose()).ok())
        else {
            continue;
        };
        let record = &preview["applied"];
        if let Some(change) = record["change_id"].as_str() {
            let versions = record["prompt_version_ids"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            applied.insert(change.to_owned(), (proposal.id.to_string(), versions));
        }
    }
    let changes = settings
        .recent_changes(talkloft_store::SETTINGS_CHANGE_KEEP)?
        .into_iter()
        .filter(|c| c.kinds.iter().any(|k| user_parts.contains(&k.as_str())))
        .map(|change| {
            let (proposal, prompt_versions) = applied
                .get(&change.id.to_string())
                .cloned()
                .map_or((None, Vec::new()), |(p, v)| (Some(p), v));
            HistoryChange {
                change,
                proposal,
                prompt_versions,
            }
        })
        .collect();
    let by_version: HashMap<&str, &str> = applied
        .iter()
        .flat_map(|(change, (_, versions))| {
            versions.iter().map(move |v| (v.as_str(), change.as_str()))
        })
        .collect();
    let versions = history
        .recent_prompt_versions(limit)?
        .into_iter()
        .map(|v| HistoryVersion {
            change: by_version.get(v.id.as_str()).map(|c| (*c).to_owned()),
            id: v.id.as_str().to_owned(),
            created_at: v.created_at,
            source: v.source,
            base_version: v.base_version,
        })
        .collect();
    Ok((changes, versions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_files_are_private_and_never_overwritten() {
        let data = tempfile::tempdir().unwrap();
        let files = RunFiles::in_data_dir(data.path());
        let mut writer = files.open("01JRUN", ExperimentKind::Compare).unwrap();
        writer.line("{\"type\":\"run\"}").unwrap();
        let saved = writer.finish().unwrap();
        let path = data.path().join("playground/runs/01JRUN-compare.jsonl");
        assert_eq!(saved, path.display().to_string());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"type\":\"run\"}\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&path), 0o600);
            assert_eq!(mode(&data.path().join("playground/runs")), 0o700);
            assert_eq!(mode(&data.path().join("playground")), 0o700);
        }
        let again = files.open("01JRUN", ExperimentKind::Compare);
        assert!(again.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"type\":\"run\"}\n");
    }

    // --- 제안 적용·되돌리기·이력 ---

    use serde_json::json;
    use talkloft_config::KeyPath;
    use talkloft_core::playground::{
        CallEstimate, EvalSet, MissingProfile, Patch, ProposalWarning, ReplayFrom, RunReport,
        VariantMetrics,
    };
    use talkloft_store::{NewPromptProposal, Store};

    use talkloft_config::settings::Settings;

    use crate::settings::{SettingsDb, read_stored, write};

    const PLATFORM: Platform = Platform::MacOs;

    struct Dirs {
        _dir: tempfile::TempDir,
        settings: PathBuf,
        history: PathBuf,
        device: DeviceId,
    }

    /// 앱이 만든 것과 같은 데이터 폴더: 처음 값이 든 설정 DB 와 기기 행이 있는 기록 DB.
    fn dirs() -> Dirs {
        let dir = tempfile::tempdir().unwrap();
        let history = dir.path().join("talkloft.db");
        let store = Store::open(&history).unwrap();
        let device = store.register_device("test-host").unwrap().id;
        drop(store);
        let settings = SettingsStore::path_in(dir.path());
        drop(SettingsDb::open(&settings, PLATFORM, device).unwrap());
        Dirs {
            _dir: dir,
            settings,
            history,
            device,
        }
    }

    fn stored(path: &Path) -> Settings {
        let store = SettingsStore::open_read_only(path).unwrap();
        read_stored(&store).unwrap().0
    }

    /// 지금 설정에 대한 제안의 변경안 기록(`propose` 가 제안 행에 넣는 `patch_json`).
    fn record_for(d: &Dirs, patch: serde_json::Value) -> PatchRecord {
        let history = Store::open_read_only(&d.history).unwrap();
        let patch = Patch::from_value(patch).unwrap().resolve(&history).unwrap();
        let before = stored(&d.settings);
        let applied = patch.apply(&before, MissingProfile::Error).unwrap();
        PatchRecord {
            version: 1,
            base_digest: base_digest(&before, &applied.parts),
            parts: applied.parts,
            patch,
            missing_profiles: MissingProfile::Error,
        }
    }

    /// 지금 설정에 대한 제안 행. 회귀 확인은 core 시험이 본다 — 여기서는 미리보기의 경고만 싣는다.
    fn propose(d: &Dirs, patch: serde_json::Value, warnings: &[&str]) -> ProposalId {
        let record = record_for(d, patch);
        let history = Store::open_for_playground(&d.history).unwrap();
        let warnings: Vec<_> = warnings
            .iter()
            .map(|m| json!({ "code": "answers_increased", "message": m }))
            .collect();
        history
            .insert_prompt_proposal(&NewPromptProposal {
                device_id: d.device,
                patch_json: SensitiveText::new(record.to_json().to_string()),
                preview_json: Some(SensitiveText::new(
                    json!({ "warnings": warnings }).to_string(),
                )),
                status: ProposalStatus::Open,
            })
            .unwrap()
            .id
    }

    fn apply(d: &Dirs, id: ProposalId, force: bool) -> Result<AppliedProposal, ApplyError> {
        let mut settings = SettingsStore::open_existing(&d.settings).unwrap();
        let history = Store::open_for_playground(&d.history).unwrap();
        apply_proposal(&mut settings, &history, d.device, PLATFORM, id, force)
    }

    fn changes(d: &Dirs) -> Vec<SettingsChange> {
        SettingsStore::open_read_only(&d.settings)
            .unwrap()
            .recent_changes(50)
            .unwrap()
    }

    #[test]
    fn apply_goes_through_the_write_path_as_agent_apply_and_the_app_notices() {
        let d = dirs();
        // 앱의 연결: 다른 연결(CLI)의 커밋을 2초마다 `poll` 로 알아챈다.
        let mut app = SettingsDb::open(&d.settings, PLATFORM, d.device)
            .unwrap()
            .db;
        let id = propose(&d, json!({ "rules": { "add": ["Keep endings."] } }), &[]);
        let applied = apply(&d, id, false).unwrap();

        let change = applied.written.change.clone().unwrap();
        assert_eq!(change.source, SettingsChangeSource::AgentApply);
        assert_eq!(change.kinds, vec!["prompt_rules".to_owned()]);
        assert_eq!(changes(&d)[0].id, change.id);
        assert_eq!(
            stored(&d.settings).prompt_rules.as_deref(),
            Some("- Keep endings.")
        );
        let reloaded = app.poll().expect("CLI 의 커밋을 알아챈다").unwrap();
        assert_eq!(
            reloaded.set.prompts.rules.as_deref(),
            Some("- Keep endings.")
        );

        // 프롬프트 버전: 바뀐 조립마다 출처 `agent_apply`.
        let history = Store::open_read_only(&d.history).unwrap();
        let versions = history.recent_prompt_versions(50).unwrap();
        assert!(!applied.prompt_versions.is_empty());
        assert_eq!(versions.len(), applied.prompt_versions.len());
        assert!(
            versions
                .iter()
                .all(|v| v.source == PromptVersionSource::AgentApply)
        );
        // 제안은 `applied` 이고 적용 기록을 갖는다.
        let proposal = history.get_prompt_proposal(&id).unwrap().unwrap();
        assert_eq!(proposal.status, ProposalStatus::Applied);
        let preview: Value = serde_json::from_str(proposal.preview_json.unwrap().expose()).unwrap();
        assert_eq!(preview["applied"]["change_id"], change.id.to_string());
        drop(history);

        // 두 번 적용하지 않는다.
        assert!(matches!(
            apply(&d, id, true),
            Err(ApplyError::NotOpen { .. })
        ));
        assert_eq!(changes(&d).len(), 1);
    }

    #[test]
    fn a_warned_proposal_needs_force() {
        let d = dirs();
        let id = propose(
            &d,
            json!({ "rules": { "add": ["Answer questions."] } }),
            &["답변·요약으로 보이는 결과가 늘었습니다(0 → 1)"],
        );
        let before = stored(&d.settings);
        match apply(&d, id, false) {
            Err(ApplyError::Warned { warnings, .. }) => assert_eq!(warnings.len(), 1),
            other => panic!("{other:?}"),
        }
        assert!(changes(&d).is_empty());
        assert!(stored(&d.settings) == before, "설정 그대로");
        let applied = apply(&d, id, true).unwrap();
        assert_eq!(
            applied.written.change.unwrap().source,
            SettingsChangeSource::AgentApply
        );
    }

    #[test]
    fn a_proposal_goes_stale_when_its_parts_change() {
        let d = dirs();
        let id = propose(&d, json!({ "rules": { "add": ["Keep endings."] } }), &[]);
        // 다른 몫(기기 설정)이 바뀐 것은 막지 않는다.
        let mut cli = SettingsStore::open_existing(&d.settings).unwrap();
        write(
            &mut cli,
            d.device,
            PLATFORM,
            Edit::Import(Change::SetKey {
                path: KeyPath::parse("vad.pause_ms"),
                value: json!(320),
            }),
        )
        .unwrap();
        let other = propose(&d, json!({ "rules": { "add": ["Other."] } }), &[]);
        apply(&d, id, false).unwrap();
        // 같은 몫이 그사이 바뀌었다: 잠금 안에서 보고 거부, 아무것도 쓰지 않는다.
        let count = changes(&d).len();
        match apply(&d, other, false) {
            Err(ApplyError::Write(WriteError::Rejected(message))) => {
                assert!(message.contains("prompt_rules"), "{message}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(changes(&d).len(), count);
        assert_eq!(
            stored(&d.settings).prompt_rules.as_deref(),
            Some("- Keep endings.")
        );
        let history = Store::open_read_only(&d.history).unwrap();
        assert_eq!(
            history.get_prompt_proposal(&other).unwrap().unwrap().status,
            ProposalStatus::Open
        );
    }

    #[test]
    fn rollback_takes_only_agent_apply_records() {
        let d = dirs();
        let mut cli = SettingsStore::open_existing(&d.settings).unwrap();
        let import = write(
            &mut cli,
            d.device,
            PLATFORM,
            Edit::Import(Change::SetKey {
                path: KeyPath::parse("vad.pause_ms"),
                value: json!(320),
            }),
        )
        .unwrap()
        .change
        .unwrap();
        drop(cli);
        let history = Store::open_for_playground(&d.history).unwrap();
        let mut settings = SettingsStore::open_existing(&d.settings).unwrap();
        assert!(matches!(
            rollback(&mut settings, &history, d.device, PLATFORM, import.id),
            Err(RollbackError::NotAgentApply { .. })
        ));
        assert_eq!(changes(&d).len(), 1);

        let id = propose(&d, json!({ "rules": { "add": ["Keep endings."] } }), &[]);
        let applied = apply(&d, id, false).unwrap();
        let change = applied.written.change.unwrap();
        // 미리보기는 읽기 전용 연결로도 된다.
        let read_only = SettingsStore::open_read_only(&d.settings).unwrap();
        let (preview, _) = rollback_preview(&read_only, PLATFORM, change.id).unwrap();
        assert!(!preview.preview.parts.is_empty());
        drop(read_only);

        let rolled = rollback(&mut settings, &history, d.device, PLATFORM, change.id).unwrap();
        let undo = rolled.written.change.unwrap();
        assert_eq!(undo.source, SettingsChangeSource::Undo);
        assert_eq!(stored(&d.settings).prompt_rules, None);
        assert!(!rolled.prompt_versions.is_empty());
        let versions = history.read().recent_prompt_versions(50).unwrap();
        assert!(
            versions
                .iter()
                .any(|v| v.source == PromptVersionSource::Rollback)
        );

        // 이력: 사용자 층 몫을 바꾼 기록만, 에이전트 적용은 제안·버전과 함께.
        let settings = SettingsStore::open_read_only(&d.settings).unwrap();
        let (listed, versions) = prompt_history(&settings, history.read(), 50).unwrap();
        let ids: Vec<_> = listed.iter().map(|c| c.change.id).collect();
        assert_eq!(
            ids,
            vec![undo.id, change.id],
            "기기 설정만 바꾼 가져오기는 빠진다"
        );
        assert_eq!(listed[1].proposal, Some(id.to_string()));
        assert_eq!(listed[1].prompt_versions, applied.prompt_versions);
        assert!(
            versions
                .iter()
                .any(|v| v.change == Some(change.id.to_string()))
        );
    }

    /// 리뷰 중요 1: 해시는 제안 때 바뀌던 몫만 본다. 그때 건너뛴 항목의 몫이 그사이 달라져 적용 때 새로 바뀌게
    /// 되면, 미리보기가 본 적 없는 몫을 쓰는 대신 거부한다(사람이 일부러 지운 줄을 되살리지 않는다).
    #[test]
    fn apply_refuses_when_its_parts_differ_from_the_proposal() {
        let d = dirs();
        // ① 공통 지침 한 줄을 적용한다.
        let first = propose(&d, json!({ "rules": { "add": ["X"] } }), &[]);
        let change = apply(&d, first, false).unwrap().written.change.unwrap();
        // ② 같은 줄과 사전 용어를 함께 제안한다 — 줄은 이미 있어 건너뛰고, 바뀌는 몫은 사전뿐이다.
        let second = propose(
            &d,
            json!({ "rules": { "add": ["X"] }, "dictionary": { "vocabulary": { "add": ["Foo"] } } }),
            &[],
        );
        let history = Store::open_for_playground(&d.history).unwrap();
        let row = history
            .read()
            .get_prompt_proposal(&second)
            .unwrap()
            .unwrap();
        let record = PatchRecord::parse(row.patch_json.expose()).unwrap();
        assert_eq!(record.parts, vec![Part::Dictionary]);
        // ③ 사람이 ①을 되돌린다 — 지침 줄이 없다.
        let mut settings = SettingsStore::open_existing(&d.settings).unwrap();
        rollback(&mut settings, &history, d.device, PLATFORM, change.id).unwrap();
        drop(settings);
        assert_eq!(stored(&d.settings).prompt_rules, None);
        let before = stored(&d.settings);
        let count = changes(&d).len();
        // ④ ②를 적용하면 사전 해시는 같지만 지침 몫도 바뀌게 된다 — 거부하고 아무것도 쓰지 않는다.
        match apply(&d, second, false) {
            Err(ApplyError::Write(WriteError::Rejected(message))) => {
                assert!(message.contains("prompt_rules"), "{message}");
                assert!(message.contains("propose"), "{message}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(changes(&d).len(), count);
        assert!(stored(&d.settings) == before, "설정 그대로");
        assert_eq!(
            history
                .read()
                .get_prompt_proposal(&second)
                .unwrap()
                .unwrap()
                .status,
            ProposalStatus::Open
        );
    }

    /// 리뷰 사소 3: `write_agent_apply` 는 사용자 층 밖 몫(`config`)을 쓰지 않는다 — 돌려준 몫이 사용자 층이어도
    /// 바꿀 것이 기기 설정을 건드리면 거부한다.
    #[test]
    fn agent_apply_writes_only_the_user_layer() {
        let d = dirs();
        let before = stored(&d.settings);
        let pause = || Change::SetKey {
            path: KeyPath::parse("vad.pause_ms"),
            value: json!(320),
        };
        let mut settings = SettingsStore::open_existing(&d.settings).unwrap();
        for declared in [vec![Part::Config], vec![Part::PromptRules]] {
            match write_agent_apply(&mut settings, d.device, PLATFORM, |_| {
                Ok((pause(), declared.clone()))
            }) {
                Err(WriteError::Rejected(message)) => {
                    assert!(message.contains("config"), "{message}");
                }
                other => panic!("{declared:?}: {other:?}"),
            }
        }
        assert!(changes(&d).is_empty());
        assert!(stored(&d.settings) == before, "설정 그대로");
        // 사용자 층 몫만이면 쓴다.
        let written = write_agent_apply(&mut settings, d.device, PLATFORM, |before| {
            let mut after = before.clone();
            after.prompt_rules = Some("- Keep endings.".to_owned());
            Ok((
                Change::ReplaceParts(vec![after.part(Part::PromptRules)]),
                vec![Part::PromptRules],
            ))
        })
        .unwrap();
        assert_eq!(
            written.change.unwrap().source,
            SettingsChangeSource::AgentApply
        );
    }

    fn outcome(record: &PatchRecord, warnings: Vec<ProposalWarning>) -> ProposalOutcome {
        ProposalOutcome {
            patch_json: record.to_json(),
            parts: record.parts.clone(),
            notes: Vec::new(),
            config_warnings: Vec::new(),
            eval_set: EvalSet::Skipped("시험".to_owned()),
            before: VariantMetrics::default(),
            after: VariantMetrics::default(),
            warnings,
            report: RunReport {
                id: "01JRUN".to_owned(),
                kind: ExperimentKind::Propose,
                from: ReplayFrom::Replace,
                created_at: talkloft_store::UnixMillis(0),
                variants: Vec::new(),
                trace_ids: Vec::new(),
                eval_items: Vec::new(),
                estimate: CallEstimate::default(),
                warnings: Vec::new(),
                results: Vec::new(),
                saved_to: None,
            },
        }
    }

    /// 리뷰 사소 3: 제안 행은 회귀 확인 결과로만 넣는다. 결과의 경고가 행에 그대로 실려 `--force` 없이 적용되지
    /// 않고, 행은 열린 제안이다.
    #[test]
    fn a_recorded_proposal_carries_the_outcome_and_its_warnings() {
        let d = dirs();
        let history = Store::open_for_playground(&d.history).unwrap();
        let record = record_for(&d, json!({ "rules": { "add": ["Answer questions."] } }));
        let warned = outcome(
            &record,
            vec![ProposalWarning {
                code: "answers_increased",
                message: "답변·요약으로 보이는 결과가 늘었습니다(0 → 1)".to_owned(),
            }],
        );
        let row = record_proposal(&history, d.device, &warned).unwrap();
        assert_eq!(row.status, ProposalStatus::Open);
        assert_eq!(row.device_id, d.device);
        assert_eq!(
            serde_json::from_str::<Value>(row.patch_json.expose()).unwrap(),
            record.to_json()
        );
        let preview: Value = serde_json::from_str(row.preview_json.unwrap().expose()).unwrap();
        assert_eq!(preview, warned.preview_json());
        drop(history);
        match apply(&d, row.id, false) {
            Err(ApplyError::Warned { warnings, .. }) => assert_eq!(warnings.len(), 1),
            other => panic!("{other:?}"),
        }
        assert!(changes(&d).is_empty());

        // 경고 없는 결과면 그대로 적용된다.
        let history = Store::open_for_playground(&d.history).unwrap();
        let clean = record_proposal(&history, d.device, &outcome(&record, Vec::new())).unwrap();
        drop(history);
        assert_eq!(
            apply(&d, clean.id, false)
                .unwrap()
                .written
                .change
                .unwrap()
                .kinds,
            vec!["prompt_rules".to_owned()]
        );
    }
}
