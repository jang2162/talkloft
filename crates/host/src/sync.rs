//! 동기화 구동(D-71 작업 C 의 OS 를 모르는 몫, D-72 「host 에 들어올 것」). 설계는 docs/guides/design/sync.md
//! 「호스트가 할 일」이 원본이다.
//!
//! - [`SettingsGate`]: 받은 몫을 이 기기의 설정 검증으로 보고, 통과하면 같은 트랜잭션에 변경 기록(출처 `sync`, 바꾸기 전
//!   값)을 남긴다. 통과하지 못하면 그 몫을 보류한다.
//! - [`SyncDriver`]([`Host::sync`](crate::Host::sync)) 의 `sync_now` 등: 보안 저장소에서 동기화 키·기기 토큰을 꺼내 한 번의 동기화를 돌리고, 연결·기기 관리를 한다.
//!
//! 받아쓰기 기록 몫(작업 D, 기본 꺼짐)은 기록 DB 에도 따로 연 연결([`Store::open_for_sync`])로 쓴다. 기록 행은 설정 값이
//! 아니라 [`SettingsGate`] 를 지나지 않고 변경 기록도 남기지 않는다.
//!
//! 언제 돌릴지(타이머)는 부르는 쪽이 정한다 — 데스크톱은 runtime·앱 셸, Android 는 백그라운드 작업 장치. 동기화는 설정
//! DB 에 **따로 연 연결**로 쓴다(네트워크를 기다리는 동안 앱의 쓰기 경로를 막지 않는다). 그래서 받은 값의 커밋은 앱의
//! `data_version` 감시가 다른 연결의 커밋으로 알아보고 실행 중 설정을 바꾼다. 부르는 쪽은 동기화 뒤 바로
//! [`Host::poll_settings`](crate::Host::poll_settings) 를 불러 2초를 기다리지 않아도 된다.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use talkloft_config::settings::Part;
use talkloft_config::{Diagnostic, Diagnostics, Platform};
use talkloft_store::{
    SensitiveText, SettingsChangeSource, SettingsDocument, SettingsProfile, SettingsReplacement,
    SettingsRow, SettingsSnapshot, SettingsStore, SettingsTable, SettingsVocabularyTerm,
    SettingsWrite, Store, UnixMillis,
};
use talkloft_sync::{
    AccountLimit, ApplyGate, ChangedRow, HttpTransport, LinkCode, LinkCodeError, OsRandom,
    RecoveryError, Refusal, ScopeChange, ServerUrlError, SyncClient, SyncError, SyncKey,
    SyncReport, SystemClock, Transport, TransportError, check_server_url, has_pending,
    parse_invite_link, parse_recovery_link, pending_count,
};
use zeroize::Zeroizing;

// 앱·CLI 가 sync 를 따로 의존하지 않고 쓰는 타입.
pub use talkloft_sync::{FirstSync, FirstSyncPreview, HoldReason, Scope};
pub use talkloft_sync::{FirstSyncCounts, LINK_CODE_SCHEME};

use std::path::PathBuf;

use talkloft_llm::RelayCheckError;
use talkloft_llm::relay_proto::RelayInfo;
use talkloft_store::DeviceId;

use crate::host::DB_FILE;
use crate::secrets::Secrets;
use crate::settings::rows::settings_from_rows;
use crate::settings::{LoadedSettings, before_json};

/// 보안 저장소에서 동기화 키를 두는 이름(계정). API 키와 같은 저장소(서비스 `talkloft`)다. 값은 `<키 판>.<base64url>`.
pub const SYNC_KEY_SECRET: &str = "talkloft-sync-key";
/// 보안 저장소에서 기기 토큰을 두는 이름.
pub const SYNC_TOKEN_SECRET: &str = "talkloft-sync-device-token";
/// 키를 바꾼 기기가 옛 키 판의 봉투를 모두 다시 봉할 때까지 들고 있는 옛 키(D-79). 다 봉하면 지운다.
pub const SYNC_PREVIOUS_KEY_SECRET: &str = "talkloft-sync-key-previous";
/// 키를 바꾸는 도중의 새 키. 서버가 키 판 올리기를 받으면 지금 키가 되고 지운다 — 그 전에 끊기면 다음 동기화가 같은
/// 새 키로 이어 한다(서버는 같은 교체를 다시 받아도 된다).
pub const SYNC_NEXT_KEY_SECRET: &str = "talkloft-sync-key-next";
/// 키를 바꾸는 도중의 새 키를 감싼 복구본(JSON). 이어 할 때 사람이 암호문구를 다시 넣지 않게 둔다. 서버에 올라가는
/// 값이라 비밀은 아니지만 새 키와 함께 지운다.
pub const SYNC_NEXT_RECOVERY_SECRET: &str = "talkloft-sync-key-next-recovery";

/// 동기화 키에 딸린 보안 저장소 이름 모두(「연결 끊기」가 지운다).
const KEY_SECRETS: [&str; 4] = [
    SYNC_KEY_SECRET,
    SYNC_PREVIOUS_KEY_SECRET,
    SYNC_NEXT_KEY_SECRET,
    SYNC_NEXT_RECOVERY_SECRET,
];

/// 동기화 오류가 이만큼 이어지면 홈·트레이에 할 일로 보인다(D-71 「데스크톱에서 보이는 것」: 「하루 넘게 서버에 닿지
/// 못함」). 기기 토큰 거절처럼 저절로 풀리지 않는 것은 바로 보인다.
pub const SYNC_TROUBLE_AFTER_MS: i64 = 24 * 60 * 60 * 1000;

/// 받은 값이 이 기기에서 틀릴 때 보류하는 문구의 앞부분: 이 기기가 모르는 키(더 새 판 앱이 쓴 키)를 담은 받은 값.
const NEWER_KEY_MESSAGE: &str = "알 수 없는 키";

// ---- 받은 값의 검증 ----

/// 받은 몫을 이 기기의 검증(설정 쓰기 경로와 같은 `LoadedSettings::check`: 스키마, 없는 STT·LLM 제공자, 단축키 겹침,
/// 프로필 `stt.remote` 등)으로 본다(D-71 「합친 결과가 이 기기에서 틀릴 때」).
///
/// 한 가지를 더 본다: 받은 값에 이 기기가 모르는 키가 새로 생겼으면(경고 「모르는 키다. 무시한다」) 보류한다. 더 새 판
/// 앱이 더한 키를 옛 판이 무시하면 그 키가 정하는 것(예: 프로필 `stt.remote` 의 오디오 보낼 곳)을 사용자가 고른 것과
/// 다르게 할 수 있다 — 앱을 올리면 다음 동기화가 다시 얹는다.
///
/// 통과하고 값이 바뀌었으면 같은 트랜잭션에서 변경 기록(출처 `sync`)에 바꾼 몫의 바꾸기 전 값을 남긴다. 설정 행은 쓰지
/// 않는다(`ApplyGate` 의 약속). 행의 내용을 로그에 남기지 않는다.
#[derive(Debug, Clone, Copy)]
pub struct SettingsGate {
    platform: Platform,
}

impl SettingsGate {
    pub fn new(platform: Platform) -> Self {
        Self { platform }
    }
}

impl ApplyGate for SettingsGate {
    fn check(&mut self, change: &ScopeChange, write: &SettingsWrite<'_>) -> Result<(), Refusal> {
        // 판만 다르고 값이 같은 행(두 기기가 같은 처음 값을 따로 만든 것 등)은 사람이 볼 변경이 아니다. 검증은 그래도 한다.
        let changed_values = change
            .rows
            .iter()
            .any(|r| !same_value(r.before.as_ref(), &r.after));
        if change.rows.is_empty() {
            return Ok(());
        }
        let after_rows = write.read_all().map_err(|e| e.to_string())?;
        let (after, problems) = settings_from_rows(&after_rows);
        if !problems.is_empty() {
            return Err(Diagnostics(problems).to_string().into());
        }
        let missing = missing_language_packs(&after);
        let loaded =
            LoadedSettings::check(after, self.platform).map_err(|d| refusal(&d, &missing))?;
        let (before, _) = settings_from_rows(&revert(&after_rows, &change.rows));
        // 경고의 키 경로는 항목의 자리(`profiles[3]`)라 받은 항목이 앞에 끼면 밀린다. 자리를 그 항목의 자연 키로 바꿔
        // 견줘야 이 기기에 이미 있던 모르는 키를 「새로 생긴 키」로 잘못 보지 않는다.
        let known_before: Vec<String> = LoadedSettings::check(before.clone(), self.platform)
            .map(|l| {
                l.warnings
                    .iter()
                    .map(|w| warning_identity(w, &before))
                    .collect()
            })
            .unwrap_or_default();
        let after_settings = &loaded.settings;
        let newer: Vec<&Diagnostic> = loaded
            .warnings
            .iter()
            .filter(|w| {
                w.message.starts_with(NEWER_KEY_MESSAGE)
                    && !known_before.contains(&warning_identity(w, after_settings))
            })
            .collect();
        if !newer.is_empty() {
            let paths: Vec<String> = newer.iter().map(|d| d.path.to_string()).collect();
            return Err(format!(
                "다른 기기의 새 버전 앱이 쓴 키({})가 있습니다. 이 기기의 앱을 업데이트하면 적용됩니다",
                paths.join(", ")
            )
            .into());
        }
        if !changed_values {
            return Ok(());
        }
        let parts = parts_of(change);
        let names: Vec<&str> = parts.iter().map(|p| p.name()).collect();
        write
            .record_change(
                SettingsChangeSource::Sync,
                &names,
                &before_json(&before, &parts),
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// 사람이 보기에 같은 값인가(있음·순서·본문). 없던 행과 톰스톤은 같은 「없음」이다.
fn same_value(before: Option<&SettingsRow>, after: &SettingsRow) -> bool {
    let live = |r: &SettingsRow| r.deleted_at.is_none();
    match before {
        None => !live(after),
        Some(b) if !live(b) && !live(after) => true,
        Some(b) => live(b) == live(after) && b.position == after.position && b.body == after.body,
    }
}

/// 경고 하나를 항목 순서와 상관없이 가리키는 값: 파일, 키 경로(맨 앞 `profiles[i]`·`replacements[i]` 의 자리를 그
/// 항목의 자연 키로 바꾼 것), 문구. 자리를 바꿀 항목이 없으면 경로를 그대로 쓴다.
fn warning_identity(
    warning: &Diagnostic,
    settings: &talkloft_config::settings::Settings,
) -> String {
    use talkloft_config::Segment;
    let segments = warning.path.segments();
    let mut path = String::new();
    let mut rest = segments;
    if let [Segment::Key(list), Segment::Index(i), tail @ ..] = segments {
        let items = match list.as_str() {
            "profiles" => Some(&settings.profiles.items),
            "replacements" => Some(&settings.dictionary.replacements),
            _ => None,
        };
        if let Some(entry) = items.and_then(|items| items.get(*i)) {
            path = format!("{list}#{}", entry.key);
            rest = tail;
        }
    }
    for segment in rest {
        match segment {
            Segment::Key(k) => path.push_str(&format!(".{k}")),
            Segment::Index(i) => path.push_str(&format!("[{i}]")),
        }
    }
    format!(
        "{}\u{0}{path}\u{0}{}",
        warning.file.display(),
        warning.message
    )
}

/// 합친 값의 받아쓰기 언어 고르기(사전 몫 `language.primary`, 프로필 `language.primary`) 중 이 기기에 없는 팩 `id`
/// (`id` 순, 겹침 없음). 가져온 팩 본문은 동기화하지 않아(D-76 「동기화」) 다른 기기에서 가져온 팩을 고른 값이 이렇게
/// 온다. 빈 `id` 는 없는 팩이 아니라 틀린 값이라 넣지 않는다(검증 오류로 그대로 보인다).
fn missing_language_packs(settings: &talkloft_config::settings::Settings) -> Vec<String> {
    let primary = |doc: &talkloft_config::settings::Document| {
        doc.get("primary")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    let profile_primary = settings.profiles.items.iter().filter_map(|entry| {
        entry
            .body
            .get("language")
            .and_then(serde_json::Value::as_object)
            .and_then(primary)
    });
    let mut missing: Vec<String> = primary(&settings.dictionary.language)
        .into_iter()
        .chain(profile_primary)
        .filter(|id| {
            !id.trim().is_empty()
                && talkloft_config::packs::find(&settings.language_packs, id).is_none()
        })
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

/// 검증 오류를 보류 사유로 바꾼다. 없는 언어 팩을 고른 줄(`….language.primary` 의 그 팩 `id` 를 든 오류)은
/// `missing_language_packs` 로 옮기고 `message` 에서 뺀다 — 화면이 그 줄을 「이 기기에 없는 언어 팩」 문구로 보인다.
fn refusal(diagnostics: &Diagnostics, missing: &[String]) -> Refusal {
    use talkloft_config::Segment;
    let is_missing_pack = |d: &Diagnostic| {
        let segments = d.path.segments();
        let at_primary = matches!(
            segments,
            [.., Segment::Key(language), Segment::Key(primary)]
                if language == "language" && primary == "primary"
        );
        at_primary
            && missing
                .iter()
                .any(|id| d.message.contains(&format!("`{id}`")))
    };
    let errors = Diagnostics(
        diagnostics
            .0
            .iter()
            .filter(|d| d.severity == talkloft_config::Severity::Error)
            .cloned()
            .collect(),
    );
    let picked: Vec<Diagnostic> = errors
        .0
        .iter()
        .filter(|d| !is_missing_pack(d))
        .cloned()
        .collect();
    let found = picked.len() < errors.0.len();
    Refusal {
        message: if found {
            Diagnostics(picked).to_string()
        } else {
            errors_only(diagnostics)
        },
        missing_language_packs: if found { missing.to_vec() } else { Vec::new() },
    }
}

/// 진단 가운데 오류만 문구로. 경고는 쓰기 경로처럼 쓰고 알릴 뿐 보류 사유가 아니다.
fn errors_only(diagnostics: &Diagnostics) -> String {
    let errors: Vec<Diagnostic> = diagnostics
        .0
        .iter()
        .filter(|d| d.severity == talkloft_config::Severity::Error)
        .cloned()
        .collect();
    if errors.is_empty() {
        diagnostics.to_string()
    } else {
        Diagnostics(errors).to_string()
    }
}

/// 바뀐 몫의 변경 기록 몫 이름. 프롬프트 몫은 실제로 바뀐 문서만이다.
fn parts_of(change: &ScopeChange) -> Vec<Part> {
    let mut parts: Vec<Part> = match change.scope {
        Scope::Profiles => vec![Part::Profiles],
        Scope::Dictionary => vec![Part::Dictionary],
        Scope::Prompts => change
            .rows
            .iter()
            .filter_map(|r| Part::ALL.into_iter().find(|p| p.name() == r.after.key))
            .collect(),
        // 기록 몫은 설정 값이 아니라 gate 를 지나지 않는다.
        Scope::History => Vec::new(),
    };
    parts.sort();
    parts.dedup();
    parts
}

/// 바꾼 뒤의 행에서 바꾼 행을 바꾸기 전으로 되돌린 스냅숏(같은 트랜잭션에서 읽은 바꾸기 전 행으로).
fn revert(after: &SettingsSnapshot, rows: &[ChangedRow]) -> SettingsSnapshot {
    let mut snapshot = after.clone();
    for changed in rows {
        let key = changed.after.key.as_str();
        let live = changed.before.as_ref().filter(|b| b.deleted_at.is_none());
        match changed.after.table {
            SettingsTable::Document => {
                snapshot.documents.retain(|d| d.name != key);
                if let Some(b) = live {
                    snapshot.documents.push(SettingsDocument {
                        name: b.key.clone(),
                        device_id: b.device_id,
                        created_at: b.created_at,
                        updated_at: b.updated_at,
                        updated_by: b.updated_by,
                        deleted_at: None,
                        body: b.body.clone().unwrap_or_else(|| SensitiveText::new("")),
                    });
                }
            }
            SettingsTable::Profile => {
                snapshot.profiles.retain(|p| p.id != key);
                if let Some(b) = live {
                    snapshot.profiles.push(SettingsProfile {
                        id: b.key.clone(),
                        device_id: b.device_id,
                        created_at: b.created_at,
                        updated_at: b.updated_at,
                        updated_by: b.updated_by,
                        deleted_at: None,
                        position: b.position.clone().unwrap_or_default(),
                        body: b.body.clone().unwrap_or_else(|| SensitiveText::new("")),
                    });
                }
            }
            SettingsTable::VocabularyTerm => {
                snapshot.vocabulary_terms.retain(|t| t.term != key);
                if let Some(b) = live {
                    snapshot.vocabulary_terms.push(SettingsVocabularyTerm {
                        term: b.key.clone(),
                        device_id: b.device_id,
                        created_at: b.created_at,
                        updated_at: b.updated_at,
                        updated_by: b.updated_by,
                        deleted_at: None,
                        position: b.position.clone().unwrap_or_default(),
                    });
                }
            }
            SettingsTable::Replacement => {
                snapshot.replacements.retain(|r| r.match_text != key);
                if let Some(b) = live {
                    snapshot.replacements.push(SettingsReplacement {
                        match_text: b.key.clone(),
                        device_id: b.device_id,
                        created_at: b.created_at,
                        updated_at: b.updated_at,
                        updated_by: b.updated_by,
                        deleted_at: None,
                        position: b.position.clone().unwrap_or_default(),
                        body: b.body.clone().unwrap_or_else(|| SensitiveText::new("")),
                    });
                }
            }
        }
    }
    // 읽는 순서는 `(position, 키)` 다(storage.md 「설정 DB」).
    snapshot
        .profiles
        .sort_by(|a, b| (&a.position, &a.id).cmp(&(&b.position, &b.id)));
    snapshot
        .vocabulary_terms
        .sort_by(|a, b| (&a.position, &a.term).cmp(&(&b.position, &b.term)));
    snapshot
        .replacements
        .sort_by(|a, b| (&a.position, &a.match_text).cmp(&(&b.position, &b.match_text)));
    snapshot
}

// ---- 오류와 상태 ----

/// 동기화·연결의 오류. 값(토큰·키·행 내용)은 싣지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SyncProblem {
    #[error("동기화 서버에 연결하지 않았습니다")]
    NotConnected,
    #[error("이미 동기화 서버에 연결했습니다. 먼저 연결을 해제하세요")]
    AlreadyConnected,
    /// 보안 저장소에 동기화 키나 기기 토큰이 없다(키체인을 지웠거나 다른 사용자 계정).
    #[error("보안 저장소에 동기화 키나 기기 토큰이 없습니다. 연결을 해제하고 다시 연결하세요")]
    MissingSecret,
    #[error("보안 저장소: {0}")]
    Secret(String),
    #[error("초대 링크가 올바르지 않습니다(`<서버 주소>/invite/<코드>`)")]
    BadInvite,
    #[error("복구 초대 링크가 올바르지 않습니다(`<서버 주소>/recover/<코드>`)")]
    BadRecoveryLink,
    #[error("연결 코드를 읽지 못했습니다: {0}")]
    BadLinkCode(LinkCodeError),
    #[error("서버 주소: {0}")]
    ServerUrl(ServerUrlError),
    /// 기기 토큰이 거절됐다(이 기기가 해제됐다).
    #[error("서버가 이 기기를 거절했습니다(해제된 기기)")]
    Unauthorized,
    #[error("서버에 연결하지 못했습니다: {0}")]
    Unreachable(String),
    #[error(
        "서버의 프로토콜 버전({server})이 이 앱({client})과 다릅니다. 앱이나 서버를 업데이트하세요"
    )]
    Protocol { server: u32, client: u32 },
    #[error("초대 코드나 연결 코드가 없거나, 이미 사용했거나, 만료되었습니다")]
    InvalidCode,
    /// 계정의 저장 한도를 넘어 올리지 못했다(D-99). 받기와 지우기는 된다.
    #[error(
        "저장 용량 한도를 초과했습니다. 서버 관리자에게 한도를 늘려 달라고 요청하세요. 사전이나 프로필을 삭제해도 저장량은 거의 줄지 않습니다"
    )]
    LimitExceeded,
    /// 계정의 기기 수 한도를 넘어 붙지 못했다. 초대나 연결 코드는 그대로 남는다.
    #[error("기기 수 한도를 초과했습니다. 사용하지 않는 기기를 해제한 뒤 다시 연결하세요")]
    DeviceLimitExceeded,
    /// 계정의 1분 요청 한도를 넘었다.
    #[error("1분 요청 한도를 초과했습니다. 1분 뒤에 다시 시도하세요")]
    RateLimited,
    #[error("서버 오류: {0}")]
    Server(String),
    #[error("복구 암호문구: {0}")]
    Recovery(String),
    /// 복구 암호문구가 서버의 복구본을 열지 못했다(틀린 암호문구). 다시 넣을 수 있다.
    #[error("복구 암호문구가 맞지 않습니다")]
    WrongPassphrase,
    /// 서버에 이 계정의 복구본이 없다(복구 암호문구를 정한 적이 없거나, 키를 바꿀 때 정하지 않았다).
    #[error("서버에 이 계정의 복구본이 없습니다. 다른 기기의 새 연결 코드로 연결하세요")]
    NoRecoveryKey,
    /// 서버의 복구본이 옛 키 판을 감쌌다(키를 바꾼 뒤 복구 암호문구를 다시 정하지 않았다).
    #[error(
        "서버의 복구본이 이전 동기화 키의 것입니다. 키를 변경한 기기에서 복구 암호문구를 다시 설정하거나 새 연결 코드로 연결하세요"
    )]
    RecoveryStale,
    /// 다른 기기가 동기화 키를 바꿔 이 기기의 키가 옛 판이다(D-79).
    #[error(
        "다른 기기가 동기화 키를 변경했습니다. 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 복구하세요"
    )]
    StaleKey,
    /// 키를 바꾸려 했는데 다른 기기가 먼저 바꿨다. 이 기기의 키도 옛 판이 됐다.
    #[error(
        "다른 기기가 먼저 동기화 키를 변경했습니다. 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를 복구하세요"
    )]
    KeyConflict,
    /// 지난 키 교체의 다시 봉하기가 아직 끝나지 않았다. 동기화가 끝나면 다시 바꿀 수 있다.
    #[error("지난 키 교체가 아직 끝나지 않았습니다. 지금 동기화를 한 번 마친 뒤 다시 시도하세요")]
    RotationInProgress,
    #[error("설정 DB: {0}")]
    Store(String),
    /// 기록 몫을 켰는데 기록 DB 를 열지 못했다(없거나 판이 다름).
    #[error(
        "기록 동기화를 켰지만 기록 DB를 열지 못했습니다. 앱을 한 번 열거나 기록 동기화를 끄세요"
    )]
    HistoryUnavailable,
}

impl SyncProblem {
    /// 기계용 이름(`--json`, 화면 바인딩).
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotConnected => "not_connected",
            Self::AlreadyConnected => "already_connected",
            Self::MissingSecret => "missing_secret",
            Self::Secret(_) => "secret",
            Self::BadInvite => "bad_invite",
            Self::BadRecoveryLink => "bad_recovery_link",
            Self::BadLinkCode(_) => "bad_link_code",
            Self::ServerUrl(ServerUrlError::InsecureHttp) => "insecure_http",
            Self::ServerUrl(_) => "bad_server_url",
            Self::Unauthorized => "unauthorized",
            Self::Unreachable(_) => "unreachable",
            Self::Protocol { .. } => "protocol",
            Self::InvalidCode => "invalid_code",
            Self::LimitExceeded => "limit_exceeded",
            Self::DeviceLimitExceeded => "device_limit_exceeded",
            Self::RateLimited => "rate_limited",
            Self::Server(_) => "server",
            Self::Recovery(_) => "recovery",
            Self::WrongPassphrase => "wrong_passphrase",
            Self::NoRecoveryKey => "no_recovery_key",
            Self::RecoveryStale => "recovery_stale",
            Self::StaleKey => "stale_key",
            Self::KeyConflict => "key_conflict",
            Self::RotationInProgress => "rotation_in_progress",
            Self::Store(_) => "store",
            Self::HistoryUnavailable => "history_unavailable",
        }
    }

    /// 저절로 풀리지 않아 바로 할 일로 보일 오류(해제된 기기, 판이 다름, 키가 없음, 다른 기기가 키를 바꿈, 저장 한도를 넘음).
    pub fn needs_attention_now(&self) -> bool {
        matches!(
            self,
            Self::Unauthorized
                | Self::Protocol { .. }
                | Self::MissingSecret
                | Self::StaleKey
                | Self::KeyConflict
                | Self::LimitExceeded
        )
    }
}

impl From<TransportError> for SyncProblem {
    fn from(error: TransportError) -> Self {
        match error {
            TransportError::Unreachable(reason) => Self::Unreachable(reason),
            TransportError::Unauthorized => Self::Unauthorized,
            TransportError::ProtocolMismatch { server, client } => {
                Self::Protocol { server, client }
            }
            TransportError::InvalidCode => Self::InvalidCode,
            TransportError::StaleKey => Self::StaleKey,
            TransportError::KeyConflict => Self::KeyConflict,
            TransportError::NoRecoveryKey => Self::NoRecoveryKey,
            TransportError::LimitExceeded(AccountLimit::Storage) => Self::LimitExceeded,
            TransportError::LimitExceeded(AccountLimit::Devices) => Self::DeviceLimitExceeded,
            TransportError::RateLimited => Self::RateLimited,
            TransportError::Server(reason) => Self::Server(reason),
        }
    }
}

impl From<SyncError> for SyncProblem {
    fn from(error: SyncError) -> Self {
        match error {
            SyncError::NotConnected => Self::NotConnected,
            SyncError::Store(e) => Self::Store(e.to_string()),
            SyncError::Transport(e) => e.into(),
            SyncError::Random(e) => Self::Secret(e.to_string()),
            SyncError::HistoryUnavailable => Self::HistoryUnavailable,
        }
    }
}

impl From<talkloft_store::Error> for SyncProblem {
    fn from(error: talkloft_store::Error) -> Self {
        Self::Store(error.to_string())
    }
}

impl From<talkloft_store::SettingsOpenError> for SyncProblem {
    fn from(error: talkloft_store::SettingsOpenError) -> Self {
        Self::Store(error.to_string())
    }
}

/// 「동기화」 화면·`talkloft sync status` 가 보이는 상태. 설정 DB 의 상태 표와 이번 실행에서 기억한 것을 합친다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncStatus {
    /// 연결하지 않았으면 `None`.
    pub connection: Option<SyncConnectionInfo>,
    /// 마지막으로 서버에서 받은 때(유닉스 밀리초).
    pub last_synced_at: Option<i64>,
    /// 올리지 못한 변경 수(켜져 있고 보류가 아닌 몫). 서버에 없는 행을 지운 것은 세지 않는다. 기록 몫을 켰으면 올리지 못한 기록 행도 든다.
    pub pending: usize,
    pub scopes: Vec<SyncScopeInfo>,
    /// 이번 실행의 마지막 동기화가 실패했으면 그 오류.
    pub last_error: Option<SyncErrorInfo>,
    /// 이번 실행에서 이 기기의 올리지 못한 변경이 다른 기기의 더 나중 값에 진 수(몫 이름 → 수).
    pub overwritten: BTreeMap<String, usize>,
    /// 지금 동기화하는 중이다.
    pub running: bool,
    /// 홈·트레이에 할 일로 보일 오류가 있다([`SyncProblem::needs_attention_now`], 또는 하루 넘게 실패, 또는 키가
    /// 바뀌어 보류됐거나 키가 없음).
    pub needs_attention: bool,
    /// 이 기기가 가진 동기화 키 판. 키가 없거나 이번 실행에서 아직 키를 보지 않았으면 `None`.
    pub key_version: Option<u32>,
    /// 연결했는데 동기화 키가 없다(복구 초대로 붙은 뒤 암호문구를 아직 맞히지 못함). 복구 암호문구를 넣어야 한다.
    /// `None` 은 이번 실행에서 아직 키를 보지 않았다는 뜻이다 — 상태는 보안 저장소를 읽지 않고, 동기화·교체·복구·연결이
    /// 키를 다룬 뒤에야 안다. CLI `talkloft sync status` 는 실행마다 새 프로세스라 늘 `None` 이다.
    pub needs_key: Option<bool>,
    /// 이 기기가 바꾼 키의 교체가 아직 끝나지 않았다(서버에 알리기나 옛 봉투 다시 봉하기가 남음). 다음 동기화가 이어 한다.
    /// `None` 은 [`needs_key`](Self::needs_key) 와 같은 뜻이다.
    pub rotating: Option<bool>,
}

/// 복구 암호문구로 키를 되찾은 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RecoveredKey {
    /// 되찾기 전에 이 기기에 동기화 키가 아예 없었다(복구 초대로 붙은 새 기기). 그러면 부르는 쪽은 연결 코드로 붙을 때처럼
    /// 몫 고르기와 첫 동기화(④)로 간다 — 새 기기의 처음 값이 지금 시각이라 서버의 옛 톰스톤을 이길 수 있어 「바꾸기」를 고를
    /// 자리가 필요하다. 옛 키만 있던 기기(다른 기기가 키를 바꿈)는 `false` 이고 평소처럼 합친다.
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncConnectionInfo {
    pub server_url: String,
    pub account_id: String,
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncScopeInfo {
    /// 몫 이름(`profiles`, `dictionary`, `prompts`, `history`).
    pub scope: String,
    pub enabled: bool,
    /// 보류 사유. 보류가 아니면 `None`.
    pub held: Option<HoldReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncErrorInfo {
    pub kind: String,
    pub message: String,
    /// 이 오류가 처음 난 때(이어지는 동안 그대로).
    pub since: i64,
}

/// 한 번의 동기화 결과 요약.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncOutcome {
    pub received: usize,
    /// 몫 이름 → 받은 판으로 바꾼 행 수.
    pub applied: BTreeMap<String, usize>,
    pub overwritten: BTreeMap<String, usize>,
    /// 이번에 보류한 몫 이름 → 사유.
    pub held: BTreeMap<String, HoldReason>,
    pub sent: usize,
    pub accepted: usize,
    pub gave_up: bool,
    /// 되감긴 서버를 알아보고 처음부터 다시 받았다.
    pub rewound: bool,
}

impl SyncOutcome {
    fn from_report(report: &SyncReport) -> Self {
        let mut out = Self {
            gave_up: report.gave_up,
            rewound: report.rewound(),
            ..Self::default()
        };
        for pull in &report.pulls {
            out.received += pull.received;
            for (scope, n) in &pull.applied {
                *out.applied.entry(scope.name().to_owned()).or_default() += n;
            }
            for (scope, n) in &pull.overwritten {
                *out.overwritten.entry(scope.name().to_owned()).or_default() += n;
            }
            for (scope, reason) in &pull.held {
                out.held.insert(scope.name().to_owned(), reason.clone());
            }
        }
        for push in &report.pushes {
            out.sent += push.sent;
            out.accepted += push.accepted;
        }
        out
    }

    /// 설정 값이 바뀌었다(실행 중 설정을 다시 읽을 때). 받은 기록 행은 설정이 아니라 세지 않는다.
    pub fn changed_settings(&self) -> bool {
        self.applied
            .iter()
            .any(|(scope, n)| *n > 0 && scope != Scope::History.name())
    }

    /// 다른 기기의 기록을 받았다(기록·통계 화면을 다시 읽을 때).
    pub fn changed_history(&self) -> bool {
        self.applied
            .get(Scope::History.name())
            .is_some_and(|n| *n > 0)
    }
}

/// 동기화 서버의 릴레이를 함께 쓰자는 제안(D-91 「앱의 연결」).
#[derive(Clone, PartialEq, Eq)]
pub struct RelayOffer {
    /// 동기화 서버 주소(릴레이 주소이기도 하다). 화면에만 보인다 — 로그에 남기지 않는다.
    pub server_url: String,
    pub info: RelayInfo,
    /// 「이 서버의 릴레이도 쓰기」의 처음 값: 쓰는 릴레이가 없으면 참.
    pub preselected: bool,
    /// 지금 쓰는 릴레이가 이미 이 서버의 것이다(같은 origin, 같은 기기 토큰).
    pub already_used: bool,
}

// 서버 주소는 로그에 남기지 않으므로 찍지 않는다.
impl std::fmt::Debug for RelayOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayOffer")
            .field("upstreams", &self.info.upstreams.len())
            .field("preselected", &self.preselected)
            .field("already_used", &self.already_used)
            .finish_non_exhaustive()
    }
}

/// 제안하지 못한 까닭.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RelayOfferFailure {
    #[error("동기화 서버에 연결하지 않았습니다")]
    NotConnected,
    /// 릴레이가 없는 옛 서버(404), 이 기기에 릴레이를 열지 않은 계정(401), 추론 서버가 하나도 없는 서버.
    #[error("이 서버에는 사용할 릴레이가 없습니다")]
    NoRelay,
    #[error("{0}")]
    Check(RelayCheckError),
    #[error("{0}")]
    Problem(SyncProblem),
}

impl RelayOfferFailure {
    /// 화면·ffi 가 쓰는 분류 이름.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConnected => "not_connected",
            Self::NoRelay => "no_relay",
            Self::Check(error) => error.code(),
            Self::Problem(problem) => problem.kind(),
        }
    }
}

impl From<SyncProblem> for RelayOfferFailure {
    fn from(problem: SyncProblem) -> Self {
        match problem {
            SyncProblem::NotConnected => Self::NotConnected,
            other => Self::Problem(other),
        }
    }
}

/// 새 기기에 건넬 연결 코드(QR 과 같은 글자). 동기화 키가 들어 있어 지워지는 버퍼다.
pub struct LinkCodeText {
    pub text: Zeroizing<String>,
    /// 이 시각(유닉스 밀리초)이 지나면 쓰지 못한다.
    pub expires_at: i64,
}

impl std::fmt::Debug for LinkCodeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkCodeText")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// 「동기화」 화면의 기기 목록.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SyncDeviceList {
    pub devices: Vec<SyncDevice>,
    /// 마지막 키 교체 뒤 해제한 기기 수. 0 보다 크면 키 교체를 권한다 — 해제한 기기는 지금 동기화 키를 아직 안다
    /// (D-71 「대가」, D-79).
    pub revoked_since_key_change: u32,
}

/// 키 교체 결과.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RotateOutcome {
    /// 새 키 판.
    pub key_version: u32,
    /// 새 키를 감싼 복구본을 서버에 두었다. 아니면 서버의 옛 복구본이 지워졌다.
    pub recovery_set: bool,
    /// 교체 뒤 한 번의 동기화 결과. 실패했으면 그 오류(교체 자체는 끝났고 다음 동기화가 이어 한다).
    pub sync: Result<SyncOutcome, SyncErrorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncDevice {
    pub device_id: String,
    pub name: String,
    pub connected_at: i64,
    pub last_seen_at: i64,
    pub this_device: bool,
}

/// 이번 실행에서 기억하는 것. 설정 DB 에 두지 않는다(동기화 상태 표는 연결·순번·몫만).
#[derive(Debug, Default)]
pub(crate) struct SyncMemory {
    last_error: Option<(SyncProblem, i64)>,
    overwritten: BTreeMap<String, usize>,
    keys: KeyMemory,
    /// 저장 한도를 넘은 계정에서 지운 행의 내용을 뺀 순번([`SyncClient::with_swept`]). 잃어도 다시 훑을 뿐이다.
    swept: u64,
}

/// 마지막으로 보안 저장소의 키를 본 때의 것(상태가 키체인을 읽지 않게).
#[derive(Debug, Default, Clone, Copy)]
struct KeyMemory {
    observed: bool,
    version: Option<u32>,
    needs_key: bool,
    rotating: bool,
}

/// 동기화 진입점. [`Host`](crate::Host) 가 하나를 들고([`Host::sync`](crate::Host::sync)), CLI 처럼 받아쓰기 구성 없이 동기화만 하는 쪽은
/// [`SyncDriver::new`] 로 직접 만든다(API 키를 읽거나 설정 DB 를 만들지 않는다).
#[derive(Debug)]
pub struct SyncDriver {
    data_dir: PathBuf,
    platform: Platform,
    secrets: Secrets,
    device_id: DeviceId,
    device_name: String,
    /// 한 번의 동기화·연결 바꾸기를 하나씩 한다.
    run: tokio::sync::Mutex<()>,
    running: std::sync::atomic::AtomicBool,
    memory: Mutex<SyncMemory>,
    /// 복구본을 감쌀 때의 Argon2id 매개변수. 늘 권장값이고, 시험만 작은 값으로 바꾼다(열 때는 복구본에 실린 값을 쓴다).
    recovery_params: Mutex<talkloft_sync::RecoveryParams>,
}

/// 하나씩 돌리는 잠금과 「도는 중」 표시를 함께 쥔다.
struct Running<'a> {
    _guard: tokio::sync::MutexGuard<'a, ()>,
    flag: &'a std::sync::atomic::AtomicBool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.flag.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

// ---- 진입점 ----

impl SyncDriver {
    /// 데이터 폴더의 설정 DB(앱이 이미 만든 것)와 보안 저장소로 동기화한다. 설정 DB 를 만들거나 판을 올리지 않는다 —
    /// 없거나 판이 다르면 동기화가 [`SyncProblem::Store`] 로 끝난다.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        platform: Platform,
        secrets: Secrets,
        device_id: DeviceId,
        device_name: impl Into<String>,
    ) -> Self {
        Self {
            data_dir: data_dir.into(),
            platform,
            secrets,
            device_id,
            device_name: device_name.into(),
            run: tokio::sync::Mutex::new(()),
            running: std::sync::atomic::AtomicBool::new(false),
            memory: Mutex::new(SyncMemory::default()),
            recovery_params: Mutex::new(talkloft_sync::RecoveryParams::RECOMMENDED),
        }
    }

    fn platform(&self) -> Platform {
        self.platform
    }

    fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    fn device_id(&self) -> DeviceId {
        self.device_id
    }

    fn device_name(&self) -> &str {
        &self.device_name
    }

    async fn sync_lock(&self) -> Running<'_> {
        let guard = self.run.lock().await;
        self.running
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Running {
            _guard: guard,
            flag: &self.running,
        }
    }

    #[cfg(test)]
    pub(crate) fn use_fast_recovery_params(&self) {
        *self
            .recovery_params
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = talkloft_sync::RecoveryParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        };
    }

    fn wrap(
        &self,
        key: &SyncKey,
        passphrase: &SecretString,
        account_id: &str,
    ) -> Result<talkloft_sync::proto::WrappedKey, SyncProblem> {
        let params = *self
            .recovery_params
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        talkloft_sync::wrap_key_with(
            key,
            passphrase.expose_secret(),
            account_id,
            params,
            &mut OsRandom,
        )
        .map_err(|e| SyncProblem::Recovery(e.to_string()))
    }

    fn sync_memory(&self) -> std::sync::MutexGuard<'_, SyncMemory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 동기화가 쓰는 설정 DB 연결. 앱의 쓰기 경로와 다른 연결이다(맨 위 설명).
    fn sync_store(&self) -> Result<SettingsStore, SyncProblem> {
        Ok(SettingsStore::open_existing(SettingsStore::path_in(
            &self.data_dir,
        ))?)
    }

    /// 동기화가 쓰는 기록 DB 연결(기록 몫, 작업 D). 앱의 받아쓰기 기록 연결과 다른 연결이고, 파일을 만들거나 판을 올리지
    /// 않는다. 열지 못하면 `None` — 기록 몫이 켜져 있으면 동기화가 [`SyncProblem::HistoryUnavailable`] 로 끝난다.
    fn history_store(&self) -> Option<Store> {
        match Store::open_for_sync(self.data_dir.join(DB_FILE)) {
            Ok(store) => Some(store),
            Err(error) => {
                tracing::debug!(%error, "history database not opened for sync");
                None
            }
        }
    }

    fn read_secret(&self, name: &str) -> Result<Option<SecretString>, SyncProblem> {
        self.secrets()
            .store()
            .get(name)
            .map_err(|e| SyncProblem::Secret(e.to_string()))
    }

    fn sync_secrets(&self) -> Result<(SyncKey, SecretString), SyncProblem> {
        let key = self
            .read_secret(SYNC_KEY_SECRET)?
            .ok_or(SyncProblem::MissingSecret)?;
        let token = self
            .read_secret(SYNC_TOKEN_SECRET)?
            .ok_or(SyncProblem::MissingSecret)?;
        let key = decode_key(key.expose_secret()).ok_or(SyncProblem::MissingSecret)?;
        Ok((key, token))
    }

    fn read_key(&self, name: &str) -> Result<Option<SyncKey>, SyncProblem> {
        Ok(self
            .read_secret(name)?
            .and_then(|text| decode_key(text.expose_secret())))
    }

    fn write_secret(&self, name: &str, value: SecretString) -> Result<(), SyncProblem> {
        self.secrets()
            .store()
            .set(name, &value)
            .map_err(|e| SyncProblem::Secret(e.to_string()))
    }

    fn delete_secret(&self, name: &str) -> Result<(), SyncProblem> {
        self.secrets()
            .store()
            .delete(name)
            .map_err(|e| SyncProblem::Secret(e.to_string()))
            .map(|_| ())
    }

    fn write_key(&self, name: &str, key: &SyncKey) -> Result<(), SyncProblem> {
        self.write_secret(name, SecretString::from(encode_key(key).to_string()))
    }

    fn save_sync_secrets(&self, key: &SyncKey, token: &str) -> Result<(), SyncProblem> {
        let store = self.secrets().store();
        let set = |name: &str, value: SecretString| {
            store
                .set(name, &value)
                .map_err(|e| SyncProblem::Secret(e.to_string()))
        };
        set(
            SYNC_KEY_SECRET,
            SecretString::from(encode_key(key).to_string()),
        )?;
        set(SYNC_TOKEN_SECRET, SecretString::from(token.to_owned()))
    }

    fn connected_transport(
        &self,
        store: &SettingsStore,
    ) -> Result<(HttpTransport, SyncKey, talkloft_store::SyncConnection), SyncProblem> {
        let connection = store.sync_connection()?.ok_or(SyncProblem::NotConnected)?;
        let (key, token) = self.sync_secrets()?;
        let transport = HttpTransport::new(&connection.server_url)?
            .with_device_token(token.expose_secret().to_owned());
        Ok((transport, key, connection))
    }

    /// `(동기화 서버 주소, 기기 토큰)`. 이 서버의 릴레이를 함께 쓸 때 [`crate::relay::connect_token`] 에 넘긴다.
    pub fn relay_credentials(&self) -> Result<(String, SecretString), SyncProblem> {
        let connection = self
            .sync_store()?
            .sync_connection()?
            .ok_or(SyncProblem::NotConnected)?;
        let token = self
            .read_secret(SYNC_TOKEN_SECRET)?
            .ok_or(SyncProblem::MissingSecret)?;
        // 동기화 주소 검사는 `HTTPS://` 를 받지만 릴레이 주소 검사는 소문자 스킴만 받는다.
        let server_url = match connection.server_url.split_once("://") {
            Some((scheme, rest)) => format!("{}://{rest}", scheme.to_ascii_lowercase()),
            None => connection.server_url,
        };
        Ok((server_url, token))
    }

    /// 이 서버의 릴레이를 지금 쓰는 중인가([`crate::relay::sync_relay_in_use`]). 네트워크를 쓰지 않는다. 동기화에 연결하지
    /// 않았거나 읽지 못하면 거짓이다.
    pub fn relay_in_use(&self) -> bool {
        let Ok((server_url, token)) = self.relay_credentials() else {
            return false;
        };
        let Ok(store) = self.sync_store() else {
            return false;
        };
        crate::settings::read_checked(&store, self.platform()).is_ok_and(|loaded| {
            crate::relay::sync_relay_in_use(self.secrets(), &loaded.set, &server_url, &token)
        })
    }

    /// 동기화 서버에 릴레이가 있는지 기기 토큰으로 `/v1/info` 를 한 번 묻는다. 사람이 누르거나 연결하는 흐름에서만
    /// 부른다(규칙 11).
    pub async fn relay_offer(&self) -> Result<RelayOffer, RelayOfferFailure> {
        let (server_url, token) = self.relay_credentials()?;
        let info = match talkloft_llm::relay_info(&server_url, Some(&token)).await {
            Ok(info) => info,
            Err(RelayCheckError::Unauthorized | RelayCheckError::Status(404)) => {
                return Err(RelayOfferFailure::NoRelay);
            }
            Err(error) => return Err(RelayOfferFailure::Check(error)),
        };
        if info.upstreams.is_empty() {
            return Err(RelayOfferFailure::NoRelay);
        }
        let set = crate::settings::read_checked(&self.sync_store()?, self.platform())
            .map_err(|e| SyncProblem::Store(e.to_string()))?
            .set;
        let already_used =
            crate::relay::sync_relay_in_use(self.secrets(), &set, &server_url, &token);
        Ok(RelayOffer {
            preselected: set.config.pipeline.relay.is_none(),
            already_used,
            server_url,
            info,
        })
    }

    /// 기기 토큰만 실은 전송(키가 없어도 된다 — 복구 암호문구로 키를 되찾을 때).
    fn token_transport(&self, store: &SettingsStore) -> Result<HttpTransport, SyncProblem> {
        let connection = store.sync_connection()?.ok_or(SyncProblem::NotConnected)?;
        let token = self
            .read_secret(SYNC_TOKEN_SECRET)?
            .ok_or(SyncProblem::MissingSecret)?;
        Ok(HttpTransport::new(&connection.server_url)?
            .with_device_token(token.expose_secret().to_owned()))
    }

    fn client(&self, key: &SyncKey) -> SyncClient<OsRandom, SystemClock> {
        SyncClient::new(key.derive(), self.device_id(), OsRandom, SystemClock)
    }

    /// 보안 저장소의 키 상태를 이번 실행의 기억에 남긴다(동기화·교체·복구·연결 뒤). 연결하지 않았으면 비운다.
    fn note_keys(&self) {
        let connected = self.connected();
        let version = self
            .read_key(SYNC_KEY_SECRET)
            .ok()
            .flatten()
            .map(|k| k.version());
        let next = self
            .read_secret(SYNC_NEXT_KEY_SECRET)
            .ok()
            .flatten()
            .is_some();
        let previous = self
            .read_key(SYNC_PREVIOUS_KEY_SECRET)
            .ok()
            .flatten()
            .map(|k| k.version());
        self.sync_memory().keys = if connected {
            KeyMemory {
                observed: true,
                version,
                needs_key: version.is_none(),
                rotating: next || previous.zip(version).is_some_and(|(p, v)| p < v),
            }
        } else {
            KeyMemory::default()
        };
    }

    /// 결과를 이번 실행의 기억에 남긴다. 성공하면 오류가 풀리고, 실패가 이어지면 처음 난 때를 그대로 둔다.
    fn remember<T>(&self, result: &Result<T, SyncProblem>) {
        let mut memory = self.sync_memory();
        match result {
            Ok(_) => {
                memory.last_error = None;
                failing::clear(&self.data_dir);
            }
            Err(problem) => {
                let since = match &memory.last_error {
                    Some((_, since)) => *since,
                    None => failing::since(&self.data_dir, UnixMillis::now().0),
                };
                memory.last_error = Some((problem.clone(), since));
            }
        }
    }

    /// 한 번의 동기화(D-71 「언제 도는가」의 때마다 부르는 쪽이 부른다). 연결하지 않았으면 [`SyncProblem::NotConnected`]
    /// 이고 서버에 아무것도 보내지 않는다. 받은 값으로 설정이 바뀌었으면([`SyncOutcome::changed_settings`]) 부르는 쪽이
    /// [`Host::poll_settings`](crate::Host::poll_settings) 로 실행 중 설정을 바꾼다.
    pub async fn sync_now(&self) -> Result<SyncOutcome, SyncProblem> {
        let transport = self
            .sync_store()
            .and_then(|store| self.connected_transport(&store).map(|(t, _, _)| t));
        match transport {
            Ok(mut transport) => self.sync_now_with(&mut transport).await,
            Err(problem) => {
                let result = Err(problem);
                if self.connected() {
                    self.remember(&result);
                }
                result
            }
        }
    }

    /// [`sync_now`](Self::sync_now) 의 몸통. 전송을 받는다 — 시험은 메모리 서버의 전송을 넣는다.
    pub(crate) async fn sync_now_with<T: Transport>(
        &self,
        transport: &mut T,
    ) -> Result<SyncOutcome, SyncProblem> {
        let _running = self.sync_lock().await;
        let result = match self.sync_store().and_then(|store| {
            let (key, _) = self.sync_secrets()?;
            Ok((store, key))
        }) {
            Ok((mut store, key)) => match self.resume_rotation(&mut store, transport, key).await {
                Ok(key) => self.sync_once_with(store, transport, &key, None).await,
                Err(problem) => Err(problem),
            },
            Err(problem) => Err(problem),
        };
        self.remember(&result);
        match &result {
            Ok(outcome) => {
                let mut memory = self.sync_memory();
                for (scope, n) in &outcome.overwritten {
                    *memory.overwritten.entry(scope.clone()).or_default() += n;
                }
                tracing::info!(
                    received = outcome.received,
                    sent = outcome.sent,
                    held = outcome.held.len(),
                    gave_up = outcome.gave_up,
                    rewound = outcome.rewound,
                    "sync finished"
                );
            }
            Err(problem) => tracing::warn!(kind = problem.kind(), "sync failed"),
        }
        self.note_keys();
        result
    }

    async fn sync_once(&self, first: Option<FirstSync>) -> Result<SyncOutcome, SyncProblem> {
        let mut store = self.sync_store()?;
        let (mut transport, key, _) = self.connected_transport(&store)?;
        let key = self
            .resume_rotation(&mut store, &mut transport, key)
            .await?;
        self.sync_once_with(store, &mut transport, &key, first)
            .await
    }

    /// 전송을 받아 한 번 돈다. 시험은 메모리 서버의 전송을 넣는다.
    pub(crate) async fn sync_once_with<T: Transport>(
        &self,
        mut store: SettingsStore,
        transport: &mut T,
        key: &SyncKey,
        first: Option<FirstSync>,
    ) -> Result<SyncOutcome, SyncProblem> {
        let mut client = self.client(key).with_swept(self.sync_memory().swept);
        let previous = self
            .read_key(SYNC_PREVIOUS_KEY_SECRET)?
            .filter(|p| p.version() < key.version());
        if let Some(previous) = &previous {
            client = client.with_previous(previous.derive());
        }
        let mut gate = SettingsGate::new(self.platform());
        let mode = first.unwrap_or_default();
        let result = match self.history_store() {
            Some(mut history) => {
                client
                    .sync_first_with_history(&mut store, &mut history, transport, &mut gate, mode)
                    .await
            }
            // 기록 몫이 꺼져 있으면 설정만 돈다. 켜져 있으면 `HistoryUnavailable` 로 끝난다.
            None => {
                client
                    .sync_first(&mut store, transport, &mut gate, mode)
                    .await
            }
        };
        self.sync_memory().swept = client.swept();
        let report = result?;
        if report.resealed.is_some_and(|r| r.left == 0) {
            // 옛 키 판의 봉투를 모두 새 키로 다시 봉했다. 옛 키는 더 필요 없다.
            self.delete_secret(SYNC_PREVIOUS_KEY_SECRET)?;
            tracing::info!("sync key rotation finished");
        }
        Ok(SyncOutcome::from_report(&report))
    }

    /// 끊긴 키 교체를 이어 한다: 새 키가 남아 있으면 서버에 같은 교체를 다시 알리고(서버는 이미 받았으면 그대로 답한다)
    /// 새 키를 지금 키로 삼는다. 돌려주는 키가 이번 동기화의 지금 키다.
    async fn resume_rotation<T: Transport>(
        &self,
        store: &mut SettingsStore,
        transport: &mut T,
        key: SyncKey,
    ) -> Result<SyncKey, SyncProblem> {
        let Some(next) = self.read_key(SYNC_NEXT_KEY_SECRET)? else {
            return Ok(key);
        };
        if next.version() != key.version() + 1 {
            // 이미 지금 키가 된 새 키(지우기 전에 끊김)이거나 쓸모없는 값이다.
            self.delete_secret(SYNC_NEXT_KEY_SECRET)?;
            self.delete_secret(SYNC_NEXT_RECOVERY_SECRET)?;
            if next.version() == key.version() {
                // 지금 키를 쓴 뒤 진행을 비우기 전에 끊겼을 수 있다. 다시 비운다 — 이미 비웠으면 처음부터 한 번 더 받을 뿐이다.
                talkloft_sync::reset_for_new_key(store, self.device_id(), UnixMillis::now())?;
            }
            return Ok(key);
        }
        let recovery = self
            .read_secret(SYNC_NEXT_RECOVERY_SECRET)?
            .and_then(|json| serde_json::from_str(json.expose_secret()).ok());
        self.finish_rotation(store, transport, &key, &next, recovery)
            .await?;
        Ok(next)
    }

    /// 서버에 키 판 올리기를 알리고, 받으면 보안 저장소에서 옛 키를 「옛 키」로, 새 키를 지금 키로 옮긴 뒤 이 기기의
    /// 동기화 진행을 비운다. 다른 기기가 먼저 바꿨으면 새 키를 버리고 [`SyncProblem::KeyConflict`].
    async fn finish_rotation<T: Transport>(
        &self,
        store: &mut SettingsStore,
        transport: &mut T,
        key: &SyncKey,
        next: &SyncKey,
        recovery: Option<talkloft_sync::proto::WrappedKey>,
    ) -> Result<(), SyncProblem> {
        match self
            .client(key)
            .announce_rotation(transport, &next.derive(), recovery)
            .await
        {
            Ok(()) => {}
            Err(SyncError::Transport(TransportError::KeyConflict)) => {
                self.delete_secret(SYNC_NEXT_KEY_SECRET)?;
                self.delete_secret(SYNC_NEXT_RECOVERY_SECRET)?;
                return Err(SyncProblem::KeyConflict);
            }
            Err(error) => return Err(error.into()),
        }
        // 이 차례로 쓴다: 옛 키 → 지금 키 → 새 키 지우기. 사이에 끊겨도 다음 동기화가 남은 새 키로 이어 하거나(지금
        // 키가 아직 옛 것), 이미 지금 키가 된 새 키를 지운다.
        self.write_key(SYNC_PREVIOUS_KEY_SECRET, key)?;
        self.write_key(SYNC_KEY_SECRET, next)?;
        self.delete_secret(SYNC_NEXT_KEY_SECRET)?;
        self.delete_secret(SYNC_NEXT_RECOVERY_SECRET)?;
        talkloft_sync::reset_for_new_key(store, self.device_id(), UnixMillis::now())?;
        tracing::info!(key_version = next.version(), "sync key changed");
        Ok(())
    }

    /// 동기화 키를 바꾼다(D-79, 기기 해제 뒤 권하는 할 일). 새 무작위 키(판 + 1)를 만들어 서버의 키 판을 올리고, 옛 키
    /// 판의 봉투를 모두 새 키로 다시 봉해 올린다. 다른 기기는 새 연결 코드로 다시 연결하거나 복구 암호문구로 새 키를
    /// 되찾는다 — 그 전까지 그 기기들은 받지도 올리지도 않고 보류한다.
    ///
    /// `passphrase` 를 주면 새 키를 감싼 복구본을 함께 둔다. 주지 않으면 서버의 옛 복구본이 지워진다(옛 키를 감싼
    /// 사본으로는 새 키를 되찾지 못한다). 서버에 알린 뒤 끊기면 다음 동기화가 같은 새 키로 이어 한다.
    pub async fn rotate_key(
        &self,
        passphrase: Option<&SecretString>,
    ) -> Result<RotateOutcome, SyncProblem> {
        let store = self.sync_store()?;
        let mut transport = self.connected_transport(&store)?.0;
        drop(store);
        self.rotate_key_with(&mut transport, passphrase).await
    }

    pub(crate) async fn rotate_key_with<T: Transport>(
        &self,
        transport: &mut T,
        passphrase: Option<&SecretString>,
    ) -> Result<RotateOutcome, SyncProblem> {
        let _running = self.sync_lock().await;
        let mut store = self.sync_store()?;
        let connection = store.sync_connection()?.ok_or(SyncProblem::NotConnected)?;
        let (key, _) = self.sync_secrets()?;
        if self
            .read_key(SYNC_PREVIOUS_KEY_SECRET)?
            .is_some_and(|p| p.version() < key.version())
        {
            // 지난 교체의 옛 봉투가 남았다. 옛 키를 덮으면 그 봉투는 아무도 열지 못한다.
            return Err(SyncProblem::RotationInProgress);
        }
        let next = match self.read_key(SYNC_NEXT_KEY_SECRET)? {
            Some(next) if next.version() == key.version() + 1 => next,
            _ => key
                .next(&mut OsRandom)
                .map_err(|e| SyncProblem::Secret(e.to_string()))?,
        };
        let recovery = match passphrase {
            Some(passphrase) => Some(self.wrap(&next, passphrase, &connection.account_id)?),
            None => None,
        };
        // 서버에 알리기 전에 새 키를 둔다. 알린 뒤 끊겨도 이 키로 이어 한다(잃으면 아무도 새 키를 갖지 못한다).
        self.write_key(SYNC_NEXT_KEY_SECRET, &next)?;
        match &recovery {
            Some(wrapped) => self.write_secret(
                SYNC_NEXT_RECOVERY_SECRET,
                SecretString::from(serde_json::to_string(wrapped).expect("wrapped key serializes")),
            )?,
            None => self.delete_secret(SYNC_NEXT_RECOVERY_SECRET)?,
        }
        let recovery_set = recovery.is_some();
        let result = self
            .finish_rotation(&mut store, transport, &key, &next, recovery)
            .await;
        self.remember(&result);
        if let Err(problem) = result {
            self.note_keys();
            return Err(problem);
        }
        let sync = self.sync_once_with(store, transport, &next, None).await;
        self.remember(&sync);
        self.note_keys();
        Ok(RotateOutcome {
            key_version: next.version(),
            recovery_set,
            sync: sync.map_err(|p| SyncErrorInfo {
                kind: p.kind().to_owned(),
                message: p.to_string(),
                since: UnixMillis::now().0,
            }),
        })
    }

    /// 복구 암호문구로 서버의 복구본을 열어 동기화 키를 되찾는다(D-79). 복구 초대로 붙은 새 기기, 다른 기기가 키를
    /// 바꿔 보류된 기기가 쓴다. 되찾으면 이 기기의 동기화 진행을 비우고 보류를 푼다 — 다음 동기화가 처음부터 받아 합친다.
    pub async fn recover_key(
        &self,
        passphrase: &SecretString,
    ) -> Result<RecoveredKey, SyncProblem> {
        let store = self.sync_store()?;
        let mut transport = self.token_transport(&store)?;
        drop(store);
        self.recover_key_with(&mut transport, passphrase).await
    }

    pub(crate) async fn recover_key_with<T: Transport>(
        &self,
        transport: &mut T,
        passphrase: &SecretString,
    ) -> Result<RecoveredKey, SyncProblem> {
        let _running = self.sync_lock().await;
        let mut store = self.sync_store()?;
        let connection = store.sync_connection()?.ok_or(SyncProblem::NotConnected)?;
        let fresh = self.read_key(SYNC_KEY_SECRET)?.is_none();
        let result = self
            .recover_into(&mut store, &connection, transport, passphrase)
            .await;
        self.note_keys();
        result.map(|()| RecoveredKey { fresh })
    }

    async fn recover_into<T: Transport>(
        &self,
        store: &mut SettingsStore,
        connection: &talkloft_store::SyncConnection,
        transport: &mut T,
        passphrase: &SecretString,
    ) -> Result<(), SyncProblem> {
        let response = transport.recovery_key().await?;
        let wrapped = response.wrapped.ok_or(SyncProblem::NoRecoveryKey)?;
        if wrapped.key_version < response.key_version {
            return Err(SyncProblem::RecoveryStale);
        }
        let key =
            talkloft_sync::unwrap_key(&wrapped, passphrase.expose_secret(), &connection.account_id)
                .map_err(|e| match e {
                    RecoveryError::WrongPassphrase => SyncProblem::WrongPassphrase,
                    other => SyncProblem::Recovery(other.to_string()),
                })?;
        self.write_key(SYNC_KEY_SECRET, &key)?;
        for name in [
            SYNC_PREVIOUS_KEY_SECRET,
            SYNC_NEXT_KEY_SECRET,
            SYNC_NEXT_RECOVERY_SECRET,
        ] {
            self.delete_secret(name)?;
        }
        talkloft_sync::reset_for_new_key(store, self.device_id(), UnixMillis::now())?;
        self.sync_memory().last_error = None;
        failing::clear(&self.data_dir);
        tracing::info!(key_version = key.version(), "sync key recovered");
        Ok(())
    }

    /// 지금 상태. 설정 DB 를 읽기만 하고 서버에 묻지 않는다.
    pub fn status(&self) -> Result<SyncStatus, SyncProblem> {
        let store = self.sync_store()?;
        let connection = store.sync_connection()?;
        let memory = self.sync_memory();
        let mut status = SyncStatus {
            running: self.running.load(std::sync::atomic::Ordering::SeqCst),
            overwritten: memory.overwritten.clone(),
            last_error: memory.last_error.as_ref().map(|(p, since)| SyncErrorInfo {
                kind: p.kind().to_owned(),
                message: p.to_string(),
                since: *since,
            }),
            ..SyncStatus::default()
        };
        let Some(connection) = connection else {
            status.last_error = None;
            return Ok(status);
        };
        status.last_synced_at = store.sync_synced_at()?.map(|t| t.0);
        status.connection = Some(SyncConnectionInfo {
            server_url: connection.server_url,
            account_id: connection.account_id,
            device_id: connection.device_id.to_string(),
        });
        status.pending = pending_count(&store, self.history_store().as_ref())?;
        let stored = store.sync_scopes()?;
        for scope in Scope::ALL {
            let row = stored.iter().find(|s| s.scope == scope.name());
            status.scopes.push(SyncScopeInfo {
                scope: scope.name().to_owned(),
                enabled: row.map_or(scope.enabled_by_default(), |s| s.enabled),
                held: row
                    .and_then(|s| s.held_reason.as_deref())
                    .and_then(|r| serde_json::from_str(r).ok()),
            });
        }
        // 오류가 이어지는 동안 마지막으로 받은 때(받은 적이 없으면 처음 실패한 때)부터 하루가 지났는가.
        // 보안 저장소는 읽지 않는다(상태는 설정 DB 와 이번 실행의 기억만). 키 판·교체 중은 마지막으로 키를 다룬 때의 것이다.
        let keys = memory.keys;
        status.key_version = keys.version;
        status.needs_key = keys.observed.then_some(keys.needs_key);
        status.rotating = keys.observed.then_some(keys.rotating);
        let key_changed = status
            .scopes
            .iter()
            .any(|s| matches!(s.held, Some(HoldReason::KeyVersion { .. })));
        status.needs_attention = status.needs_key == Some(true)
            || key_changed
            || memory.last_error.as_ref().is_some_and(|(problem, since)| {
                // 받기는 되고 올리기만 실패하면 마지막으로 받은 때는 계속 새로워진다. 실패가 시작한 때보다 뒤로 보지 않는다.
                let reference = status.last_synced_at.unwrap_or(*since).min(*since);
                problem.needs_attention_now()
                    || UnixMillis::now().0 - reference >= SYNC_TROUBLE_AFTER_MS
            });
        Ok(status)
    }

    /// 올리지 못한 변경이 있는가(설정 DB 만 읽는다). 변경 5초 뒤의 동기화가 바뀐 것이 없으면 서버에 묻지 않게 쓴다.
    pub fn has_pending(&self) -> bool {
        self.sync_store()
            .ok()
            .and_then(|store| {
                store.sync_connection().ok().flatten()?;
                has_pending(&store, self.history_store().as_ref()).ok()
            })
            .unwrap_or(false)
    }

    /// 동기화 서버에 연결했는가(설정 DB 만 읽는다). 타이머가 서버에 묻기 전에 본다.
    pub fn connected(&self) -> bool {
        self.sync_store()
            .ok()
            .and_then(|store| store.sync_connection().ok().flatten())
            .is_some()
    }

    /// 초대 링크로 이 기기를 새 계정의 첫 기기로 붙인다(연결 흐름 ①). 동기화 키를 새로 만들고 키·토큰을 보안 저장소에
    /// 둔다. 첫 동기화는 부르지 않는다 — 화면이 몫을 고른 뒤 [`SyncDriver::first_sync`] 를 부른다.
    pub async fn connect_invite(&self, link: &str) -> Result<SyncConnectionInfo, SyncProblem> {
        let _running = self.sync_lock().await;
        let (server, code) = parse_invite_link(link).ok_or(SyncProblem::BadInvite)?;
        let server = check_server_url(&server).map_err(SyncProblem::ServerUrl)?;
        let key =
            SyncKey::generate(&mut OsRandom).map_err(|e| SyncProblem::Secret(e.to_string()))?;
        self.connect_with(
            &server,
            Some(&key),
            |transport, device_id, name| async move {
                transport.connect_invite(&code, &device_id, &name).await
            },
        )
        .await
    }

    /// 관리자가 만든 복구 초대(`<서버 주소>/recover/<코드>`)로 이 기기를 기존 계정에 붙이고 복구 암호문구로 동기화 키를
    /// 되찾는다(모든 기기를 잃었을 때, D-71 「복구본」). 붙은 뒤 암호문구가 틀리면 [`SyncProblem::WrongPassphrase`] 이고
    /// 이 기기는 키 없이 연결된 채로 남는다 — [`recover_key`](Self::recover_key) 로 다시 넣는다(초대는 이미 썼다).
    /// 그 계정에 복구본이 없으면 서버가 초대를 쓰지 않고 거절한다([`SyncProblem::NoRecoveryKey`]).
    pub async fn connect_recovery(
        &self,
        link: &str,
        passphrase: &SecretString,
    ) -> Result<SyncConnectionInfo, SyncProblem> {
        let info = {
            let _running = self.sync_lock().await;
            let (server, code) = parse_recovery_link(link).ok_or(SyncProblem::BadRecoveryLink)?;
            let server = check_server_url(&server).map_err(SyncProblem::ServerUrl)?;
            self.connect_with(&server, None, |transport, device_id, name| async move {
                transport.connect_recover(&code, &device_id, &name).await
            })
            .await?
        };
        self.recover_key(passphrase).await?;
        Ok(info)
    }

    /// 다른 기기의 연결 코드(QR 과 같은 글자)로 이 기기를 그 계정에 붙인다. 동기화 키는 연결 코드의 것이다.
    pub async fn connect_code(&self, code: &str) -> Result<SyncConnectionInfo, SyncProblem> {
        let _running = self.sync_lock().await;
        let link = LinkCode::parse(code).map_err(SyncProblem::BadLinkCode)?;
        let server = check_server_url(&link.server_url).map_err(SyncProblem::ServerUrl)?;
        let token = link.link_token.clone();
        self.connect_with(
            &server,
            Some(&link.key),
            |transport, device_id, name| async move {
                transport.connect_link(&token, &device_id, &name).await
            },
        )
        .await
    }

    async fn connect_with<F, Fut>(
        &self,
        server: &str,
        key: Option<&SyncKey>,
        connect: F,
    ) -> Result<SyncConnectionInfo, SyncProblem>
    where
        F: FnOnce(HttpTransport, String, String) -> Fut,
        Fut: std::future::Future<
                Output = Result<talkloft_sync::proto::ConnectResponse, TransportError>,
            >,
    {
        let mut store = self.sync_store()?;
        if store.sync_connection()?.is_some() {
            return Err(SyncProblem::AlreadyConnected);
        }
        let transport = HttpTransport::new(server)?;
        let response = connect(
            transport,
            self.device_id().to_string(),
            self.device_name().to_owned(),
        )
        .await?;
        match key {
            Some(key) => self.save_sync_secrets(key, &response.device_token)?,
            // 복구 초대: 키는 붙은 뒤 복구본에서 되찾는다. 지난 연결의 키가 남지 않게 지운다.
            None => {
                for name in KEY_SECRETS {
                    self.delete_secret(name)?;
                }
                self.write_secret(
                    SYNC_TOKEN_SECRET,
                    SecretString::from(response.device_token.clone()),
                )?;
            }
        }
        if let Err(error) = talkloft_sync::connect(
            &mut store,
            server,
            &response.account_id,
            self.device_id(),
            UnixMillis::now(),
        ) {
            // 연결을 적지 못했으면 방금 둔 키·토큰을 남기지 않는다(다음 연결이 덮기 전까지 보안 저장소에 고아로 남는다).
            let secrets = self.secrets().store();
            for name in KEY_SECRETS.into_iter().chain([SYNC_TOKEN_SECRET]) {
                let _ = secrets.delete(name);
            }
            return Err(error.into());
        }
        self.sync_memory().last_error = None;
        failing::clear(&self.data_dir);
        self.note_keys();
        tracing::info!("sync connected");
        Ok(SyncConnectionInfo {
            server_url: server.to_owned(),
            account_id: response.account_id,
            device_id: self.device_id().to_string(),
        })
    }

    /// 첫 동기화 전에 두 방식이 바꿀 수를 센다(연결 흐름 ④ 앞). 서버의 행을 받기만 하고 쓰지 않는다.
    pub async fn preview_first(&self) -> Result<FirstSyncPreview, SyncProblem> {
        let _running = self.sync_lock().await;
        let mut store = self.sync_store()?;
        let (mut transport, key, _) = self.connected_transport(&store)?;
        Ok(self
            .client(&key)
            .preview_first(&mut store, &mut transport)
            .await?)
    }

    /// 첫 동기화(연결 흐름 ④): 합치기 또는 서버 값으로 바꾸기.
    pub async fn first_sync(&self, mode: FirstSync) -> Result<SyncOutcome, SyncProblem> {
        let _running = self.sync_lock().await;
        let result = self.sync_once(Some(mode)).await;
        self.remember(&result);
        result
    }

    /// 몫 하나를 켜거나 끈다(설정 DB 만 쓴다). 꺼진 몫을 켜면 다음 동기화가 그 몫의 서버 행을 처음부터 받는다.
    pub fn set_scope(&self, scope: Scope, enabled: bool) -> Result<(), SyncProblem> {
        let mut store = self.sync_store()?;
        store.sync_connection()?.ok_or(SyncProblem::NotConnected)?;
        Ok(talkloft_sync::set_scope_enabled(
            &mut store,
            self.device_id(),
            scope,
            enabled,
            UnixMillis::now(),
        )?)
    }

    /// 「새 기기 연결」: 연결 토큰(10분, 한 번)을 받아 연결 코드를 만든다.
    pub async fn link_code(&self) -> Result<LinkCodeText, SyncProblem> {
        let store = self.sync_store()?;
        let (transport, key, connection) = self.connected_transport(&store)?;
        let result = transport
            .create_link_token()
            .await
            .map_err(SyncProblem::from);
        self.remember(&result);
        let token = result?;
        let code = LinkCode {
            server_url: connection.server_url,
            link_token: token.link_token,
            key,
        };
        Ok(LinkCodeText {
            text: code.to_text(),
            expires_at: token.expires_at,
        })
    }

    pub async fn devices(&self) -> Result<SyncDeviceList, SyncProblem> {
        let store = self.sync_store()?;
        let transport = self.token_transport(&store)?;
        let result = transport.devices().await.map_err(SyncProblem::from);
        self.remember(&result);
        let list = result?;
        Ok(SyncDeviceList {
            devices: list
                .devices
                .into_iter()
                .map(|d| SyncDevice {
                    device_id: d.device_id,
                    name: d.name,
                    connected_at: d.connected_at,
                    last_seen_at: d.last_seen_at,
                    this_device: d.this_device,
                })
                .collect(),
            revoked_since_key_change: list.revoked_since_key_change,
        })
    }

    /// 기기 하나를 해제한다(그 기기의 토큰이 무효가 된다). 해제는 서버 접근만 끊는다 — 그 기기가 가진 동기화 키와 로컬
    /// 값은 남는다(D-71 「대가」). 그래서 기기 목록이 「해제 뒤 키 교체」를 권한다([`rotate_key`](Self::rotate_key), D-79).
    pub async fn revoke(&self, device_id: &str) -> Result<(), SyncProblem> {
        let store = self.sync_store()?;
        let (transport, _, _) = self.connected_transport(&store)?;
        Ok(transport.revoke_device(device_id).await?)
    }

    /// 복구 암호문구로 동기화 키를 감싼 사본을 서버에 둔다(연결 흐름 ③, 바꿀 때도 같다).
    pub async fn set_recovery(&self, passphrase: &SecretString) -> Result<(), SyncProblem> {
        let store = self.sync_store()?;
        let (transport, key, connection) = self.connected_transport(&store)?;
        let wrapped = self.wrap(&key, passphrase, &connection.account_id)?;
        Ok(transport.put_recovery_key(&wrapped).await?)
    }

    /// 「연결 끊기」: 서버에 이 기기의 해제를 한 번 청하고(닿지 않아도 이어 간다), 이 기기의 동기화 상태 표와 보안
    /// 저장소의 키·토큰을 지운다. 로컬 값은 남는다. 서버에서 해제됐으면 `true`.
    pub async fn disconnect(&self) -> Result<bool, SyncProblem> {
        let _running = self.sync_lock().await;
        let mut store = self.sync_store()?;
        let revoked = match self.token_transport(&store) {
            Ok(transport) => transport
                .revoke_device(&self.device_id().to_string())
                .await
                .is_ok(),
            Err(_) => false,
        };
        talkloft_sync::disconnect(&mut store, self.device_id())?;
        for name in KEY_SECRETS.into_iter().chain([SYNC_TOKEN_SECRET]) {
            self.delete_secret(name)?;
        }
        *self.sync_memory() = SyncMemory::default();
        failing::clear(&self.data_dir);
        tracing::info!(revoked, "sync disconnected");
        Ok(revoked)
    }
}

/// 이어지는 동기화 실패가 언제 시작했는지. 앱을 다시 켜도 하루를 세도록 데이터 폴더에 둔다. 실패하는 동안에만 있는 파일이고
/// 시각 하나뿐이다. 읽거나 쓰지 못하면 이번 실행의 기억만으로 센다.
mod failing {
    use std::path::Path;

    pub(super) const FILE: &str = "sync_failing_since";

    /// 적어 둔 시작 시각. 없거나 읽을 수 없거나 미래(시계가 뒤로 감)면 `now` 를 적고 돌려준다.
    pub(super) fn since(data_dir: &Path, now: i64) -> i64 {
        let path = data_dir.join(FILE);
        let stored = (std::fs::read_to_string(&path).ok())
            .and_then(|text| text.trim().parse::<i64>().ok())
            .filter(|at| *at <= now);
        stored.unwrap_or_else(|| {
            if let Err(error) = std::fs::write(&path, now.to_string()) {
                tracing::debug!(%error, "sync failure start not written");
            }
            now
        })
    }

    pub(super) fn clear(data_dir: &Path) {
        let _ = std::fs::remove_file(data_dir.join(FILE));
    }
}

/// 보안 저장소에 두는 동기화 키 글자: `<키 판>.<base64url 32바이트>`(연결 코드의 `key` 칸과 같다).
fn encode_key(key: &SyncKey) -> Zeroizing<String> {
    use base64::Engine;
    let encoded =
        Zeroizing::new(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key.expose_bytes()));
    Zeroizing::new(format!("{}.{}", key.version(), encoded.as_str()))
}

fn decode_key(text: &str) -> Option<SyncKey> {
    use base64::Engine;
    let (version, encoded) = text.split_once('.')?;
    let version: u32 = version.parse().ok().filter(|v| *v >= 1)?;
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(encoded)
            .ok()?,
    );
    let bytes: &[u8; talkloft_sync::key::KEY_LEN] = bytes.as_slice().try_into().ok()?;
    Some(SyncKey::from_bytes(version, bytes))
}

#[cfg(test)]
mod tests;
