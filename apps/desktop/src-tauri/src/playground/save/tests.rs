//! 「프로필로 저장」 시험(D-69, playground.md 「프로필로 저장」). 임시 폴더의 `Runtime` 으로 저장 단추와 같은 길(잠금 안에서
//! 바꿀 것 만들기 → 쓰기 경로, 출처 `playground`)을 지난다. 실제 사용자 설정 DB 는 쓰지 않는다.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use talkloft_config::settings::{Change, Entry, Settings};
use talkloft_config::{KeyPath, Platform};
use talkloft_engine::supervisor::SupervisorOptions;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::settings::Edit;
use talkloft_runtime::{Paths, Runtime, RuntimeOptions, Secrets, SettingsSource};
use talkloft_store::SettingsChangeSource;

use super::*;
use crate::playground::{PlaygroundReplacement, start_of};

fn start(root: &Path) -> Runtime {
    let options = RuntimeOptions {
        paths: Paths::new(root.join("data")),
        platform: Platform::MacOs,
        secrets: Secrets::new(Arc::new(MemorySecretStore::new()), |_| None::<OsString>),
        resource_dir: None,
        engine: SupervisorOptions::default(),
        settings: SettingsSource::Database,
    };
    let runtime = Runtime::start(options).unwrap().0;
    let body = json!({
        "name": "메신저",
        "match": { "macos_bundle": ["com.tinyspeck.slackmacgap"] },
        "hotkey": "ctrl+alt+m",
        "llm": { "style": "casual", "instructions": "반말 그대로" },
        "stt": { "language": "ko" },
        "output": { "press_enter": true }
    });
    let Value::Object(body) = body else {
        unreachable!()
    };
    runtime
        .write_settings(Edit::Screen(Change::AddProfile(Entry {
            key: "chat".into(),
            body,
        })))
        .unwrap();
    runtime
}

fn stored(runtime: &Runtime) -> Settings {
    runtime.stored_settings().unwrap().settings
}

fn body(runtime: &Runtime, id: &str) -> Map<String, Value> {
    stored(runtime)
        .profiles
        .items
        .iter()
        .find(|e| e.key == id)
        .map(|e| e.body.clone())
        .unwrap_or_else(|| panic!("프로필이 없습니다: `{id}`"))
}

/// 시작 프로필을 골랐을 때 화면이 받은 값으로 만든 저장 창 입력(아직 아무 칸도 바꾸지 않음).
fn start_input(
    runtime: &Runtime,
    profile: Option<&str>,
    target: PlaygroundSaveTarget,
) -> PlaygroundSaveInput {
    let start = start_of(&runtime.stored_settings().unwrap(), profile).unwrap();
    PlaygroundSaveInput {
        profile_id: start.profile_id.clone(),
        profile_digest: start.profile_digest.clone(),
        rules_digest: start.rules_digest.clone(),
        start: start.fields.clone(),
        fields: start.fields,
        start_rules: start.common.rules.clone(),
        common: start.common,
        include_common: false,
        target,
    }
}

fn new_target(name: &str, id: &str) -> PlaygroundSaveTarget {
    PlaygroundSaveTarget::New {
        name: name.into(),
        id: id.into(),
    }
}

fn save(runtime: &Runtime, input: &PlaygroundSaveInput) -> PlaygroundSaved {
    save_with(
        |make| runtime.write_settings_playground(make),
        input,
        Platform::MacOs,
    )
    .unwrap()
}

fn refusal(saved: PlaygroundSaved) -> PlaygroundSaveRefusal {
    match saved {
        PlaygroundSaved::Refused { reason, .. } => reason,
        other => panic!("거부해야 한다: {other:?}"),
    }
}

fn changes(runtime: &Runtime) -> Vec<talkloft_store::SettingsChange> {
    runtime.settings_changes(50).unwrap()
}

/// 새로 만들기: 시작 프로필을 복사하고 바꾼 칸을 얹는다. 대상 앱(`match`)·전용 단축키(`hotkey`)는 비운다. 시작 프로필은
/// 그대로이고 변경 기록 한 줄(출처 `playground`)이 남는다.
#[test]
fn a_new_profile_copies_the_start_profile_without_its_apps_or_hotkey() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let messenger = body(&runtime, "chat");
    let mut input = start_input(
        &runtime,
        Some("chat"),
        new_target("메신저 대화체", "mesinjeo_daehwache"),
    );
    input.fields.instructions = "반말 그대로. 종결 어미는 말한 그대로 둔다.".into();
    let PlaygroundSaved::Saved {
        profile_id,
        change_id,
        ..
    } = save(&runtime, &input)
    else {
        panic!("저장해야 한다");
    };
    assert_eq!(profile_id, "mesinjeo_daehwache");
    let created = body(&runtime, "mesinjeo_daehwache");
    assert_eq!(created["name"], "메신저 대화체");
    assert_eq!(
        created["llm"]["style"], "casual",
        "시작 프로필의 값을 복사한다"
    );
    assert_eq!(
        created["llm"]["instructions"],
        "반말 그대로. 종결 어미는 말한 그대로 둔다."
    );
    assert_eq!(created["output"]["press_enter"], true);
    assert!(!created.contains_key("match"), "대상 앱은 비운다");
    assert!(!created.contains_key("hotkey"), "전용 단축키는 비운다");
    assert_eq!(body(&runtime, "chat"), messenger, "시작 프로필은 그대로");
    let records = changes(&runtime);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].source, SettingsChangeSource::Playground);
    assert_eq!(records[0].kinds, ["profiles"]);
    assert_eq!(
        change_id.as_deref(),
        Some(records[0].id.to_string().as_str())
    );
}

/// 덮어쓰기: 바꾼 프로필 칸만 쓴다. 뜻은 프로필 화면과 같다(「기본 따름」은 키를 지운다).
#[test]
fn an_overwrite_writes_only_the_changed_profile_fields() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut input = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    input.fields.style = Some("polished".into());
    input.fields.language.follows = true;
    assert_eq!(
        changed_profile_fields(&input.start, &input.fields),
        vec![ProfileField::Language, ProfileField::Style]
    );
    assert!(
        matches!(save(&runtime, &input), PlaygroundSaved::Saved { profile_id, .. } if profile_id == "chat")
    );
    let saved = body(&runtime, "chat");
    assert_eq!(saved["llm"]["style"], "polished");
    assert!(
        saved.get("stt").and_then(|s| s.get("language")).is_none(),
        "기본 따름은 키를 지운다"
    );
    assert_eq!(
        saved["llm"]["instructions"], "반말 그대로",
        "바꾸지 않은 칸은 그대로"
    );
    assert_eq!(saved["hotkey"], "ctrl+alt+m");
    assert_eq!(
        saved["match"]["macos_bundle"][0],
        "com.tinyspeck.slackmacgap"
    );
}

/// 덮어쓰기는 실험을 시작할 때 읽은 프로필 해시를 묶는다. 그사이 설정 화면(이나 에이전트)이 바꿨으면 쓰지 않는다.
#[test]
fn an_overwrite_is_refused_when_the_profile_changed_since_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut input = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    input.fields.style = Some("polished".into());
    runtime
        .write_settings(Edit::Screen(Change::SetProfileKey {
            id: "chat".into(),
            path: KeyPath::parse("name"),
            value: json!("메신저 2"),
        }))
        .unwrap();
    let before = stored(&runtime);
    assert_eq!(
        refusal(save(&runtime, &input)),
        PlaygroundSaveRefusal::ProfileChanged
    );
    assert!(stored(&runtime) == before, "아무것도 쓰지 않는다");
    assert!(changes(&runtime).is_empty());
    // 다른 프로필이 바뀐 것은 상관없다.
    let fresh = {
        let mut i = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
        i.fields.style = Some("polished".into());
        i
    };
    runtime
        .write_settings(Edit::Screen(Change::AddProfile(Entry {
            key: "other".into(),
            body: Map::new(),
        })))
        .unwrap();
    assert!(matches!(
        save(&runtime, &fresh),
        PlaygroundSaved::Saved { .. }
    ));
}

/// 공통 칸은 「모든 프로필에 적용되는 것」을 켰을 때만 쓴다. 켜면 프로필과 한 기록에 들고 되돌리기 한 번이 함께 되돌린다.
#[test]
fn common_fields_are_written_only_when_turned_on_and_undo_together() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let original = stored(&runtime);
    let mut input = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    input.fields.style = Some("polished".into());
    input.common.rules = "- 「어」「그」 같은 군소리는 지운다.".into();
    input.common.replacements_add = vec![PlaygroundReplacement {
        pattern: "타우리".into(),
        to: "Tauri".into(),
    }];
    assert!(matches!(
        save(&runtime, &input),
        PlaygroundSaved::Saved { .. }
    ));
    let off = stored(&runtime);
    assert_eq!(
        off.prompt_rules, original.prompt_rules,
        "꺼져 있으면 공통 지침을 쓰지 않는다"
    );
    assert_eq!(
        off.dictionary, original.dictionary,
        "꺼져 있으면 치환을 쓰지 않는다"
    );
    assert_eq!(changes(&runtime)[0].kinds, ["profiles"]);

    let mut on = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    on.fields.instructions = "짧게".into();
    on.common = input.common.clone();
    on.include_common = true;
    let before_on = stored(&runtime);
    assert!(matches!(save(&runtime, &on), PlaygroundSaved::Saved { .. }));
    let saved = stored(&runtime);
    assert_eq!(
        saved.prompt_rules.as_deref(),
        Some("- 「어」「그」 같은 군소리는 지운다.")
    );
    assert!(
        saved
            .dictionary
            .replacements
            .iter()
            .any(|e| e.key == "타우리" && e.body["to"] == "Tauri")
    );
    let record = changes(&runtime)[0].clone();
    assert_eq!(record.source, SettingsChangeSource::Playground);
    assert_eq!(record.kinds, ["profiles", "dictionary", "prompt_rules"]);
    runtime.write_settings(Edit::Undo(record.id)).unwrap();
    assert!(
        stored(&runtime) == before_on,
        "프로필·공통 지침·사전이 함께 돌아간다"
    );
}

/// 공통 지침을 함께 쓸 때는 시작 때 읽은 공통 지침 해시도 묶는다. 거부 까닭은 프로필과 구별된다.
#[test]
fn saving_the_rules_is_refused_when_they_changed_since_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut input = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    input.include_common = true;
    input.common.rules = "- 새 지침".into();
    let mut changed = stored(&runtime);
    changed.prompt_rules = Some("- 다른 곳에서 고친 지침".into());
    runtime
        .write_settings(Edit::Screen(Change::ReplaceParts(vec![
            changed.part(talkloft_config::settings::Part::PromptRules),
        ])))
        .unwrap();
    assert_eq!(
        refusal(save(&runtime, &input)),
        PlaygroundSaveRefusal::RulesChanged
    );
    // 공통 지침을 바꾸지 않았으면(치환만) 공통 지침 해시는 보지 않는다.
    input.common.rules = input.start_rules.clone();
    input.common.replacements_add = vec![PlaygroundReplacement {
        pattern: "타우리".into(),
        to: "Tauri".into(),
    }];
    assert!(matches!(
        save(&runtime, &input),
        PlaygroundSaved::Saved { .. }
    ));
}

/// 「프로필 없음」으로 시작하면 덮어쓸 프로필이 없다. 새로 만들기는 빈 본문에 이름과 바꾼 칸이다.
#[test]
fn starting_without_a_profile_can_only_make_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let mut over = start_input(&runtime, None, PlaygroundSaveTarget::Overwrite);
    over.fields.style = Some("casual".into());
    assert_eq!(
        refusal(save(&runtime, &over)),
        PlaygroundSaveRefusal::NoProfile
    );
    let mut new = start_input(&runtime, None, new_target("회의록", "hoeuirok"));
    new.fields.style = Some("casual".into());
    assert!(matches!(
        save(&runtime, &new),
        PlaygroundSaved::Saved { .. }
    ));
    assert_eq!(
        body(&runtime, "hoeuirok"),
        json!({ "name": "회의록", "llm": { "style": "casual" } })
            .as_object()
            .unwrap()
            .clone()
    );
}

/// 새로 만들기는 저장 창이 보인 `id` 가 그사이 생겼으면(대소문자 무시) 쓰지 않는다. 빈 이름도 쓰지 않는다.
#[test]
fn a_new_profile_is_refused_when_its_id_was_taken_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let new = start_input(
        &runtime,
        Some("chat"),
        new_target("메신저 대화체", "Messenger"),
    );
    let before = stored(&runtime);
    assert_eq!(
        refusal(save(&runtime, &new)),
        PlaygroundSaveRefusal::IdTaken
    );
    let blank = start_input(&runtime, Some("chat"), new_target("  ", "x"));
    assert_eq!(
        refusal(save(&runtime, &blank)),
        PlaygroundSaveRefusal::NameEmpty
    );
    assert!(stored(&runtime) == before);
    assert!(changes(&runtime).is_empty());
}

/// 바꾼 것이 없는 덮어쓰기는 쓰지 않는다(빈 변경 기록을 남기지 않는다).
#[test]
fn an_overwrite_without_changes_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let input = start_input(&runtime, Some("chat"), PlaygroundSaveTarget::Overwrite);
    assert_eq!(
        refusal(save(&runtime, &input)),
        PlaygroundSaveRefusal::Nothing
    );
    assert!(changes(&runtime).is_empty());
}

/// 저장 전 확인: 변경 전은 시작 프로필 그대로, 변경 후는 저장할 값. 공통 칸은 켰을 때만 얹고 기기 칸은 늘 내장값이다.
#[test]
fn the_save_check_compares_the_stored_start_with_what_would_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let start = start_of(&runtime.stored_settings().unwrap(), Some("chat")).unwrap();
    let mut fields = start.fields.clone();
    fields.style = Some("polished".into());
    let mut common = start.common.clone();
    common.rules = "- 새 지침".into();
    common.replacements_add = vec![PlaygroundReplacement {
        pattern: "타우리".into(),
        to: "Tauri".into(),
    }];
    let mut check = PlaygroundSaveCheckInput {
        profile_id: Some("chat".into()),
        fields,
        common,
        include_common: false,
    };
    let (before, after) = check_values(&check);
    assert_eq!(
        before,
        PlaygroundValues {
            profile_id: Some("chat".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        after.profile.as_ref().unwrap().style.as_deref(),
        Some("polished")
    );
    assert_eq!(after.rules, None);
    assert!(after.replacements_add.is_empty());
    assert_eq!(after.weak_min_dbfs, None);
    check.include_common = true;
    let (_, after) = check_values(&check);
    assert_eq!(after.rules.as_deref(), Some("- 새 지침"));
    assert_eq!(after.replacements_add.len(), 1);
    assert_eq!(
        after.weak_min_dbfs, None,
        "기기 칸은 저장 전 확인에도 쓰지 않는다"
    );
}

/// 플레이그라운드에서 설정 DB 에 쓰는 길은 저장 창의 저장 단추(`playground_save`) 하나다. 다른 명령(시작값·발화 목록·예상
/// 호출 수·실행·조립된 프롬프트·저장 전 확인)은 쓰기 경로를 부르지 않는다.
///
/// 이 시험은 두 파일의 글자만 본다 — 다른 모듈의 함수를 거친 쓰기, `playground/` 아래 새 파일은 보지 않는다. 그 몫은
/// 명령 본문을 실제로 돌리는 `the_commands_before_saving_leave_the_settings_db_untouched` 다.
#[test]
fn only_the_save_button_writes_the_settings_db() {
    let source = include_str!("../../playground.rs")
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let writes: Vec<&str> = source.matches("write_settings").collect();
    assert_eq!(writes.len(), 1, "쓰기 경로를 부르는 곳은 하나다");
    let at = source.find("write_settings").unwrap();
    let command = source[..at].rfind("pub async fn ").unwrap();
    assert!(source[command..].starts_with("pub async fn playground_save("));
    let edits = [
        "Edit::Screen",
        "Edit::Import",
        "Edit::Onboarding",
        "Edit::ContentDebug",
        "Edit::Undo",
        "Edit::AgentApply",
    ];
    assert!(
        !edits.iter().any(|e| source.contains(e)),
        "다른 쓰기 경로를 쓰지 않는다"
    );
    assert!(
        !source.contains("Store::open("),
        "기록 DB 는 읽기 전용으로만 연다"
    );
    // 주석(문서)은 이름을 가리킬 뿐이라 뺀다.
    let code = |text: &str| -> String {
        text.lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let save = code(include_str!("../save.rs"));
    assert!(!edits.iter().any(|e| save.contains(e)));
    assert!(
        !save.contains("write_settings"),
        "쓰는 것은 명령이 넘긴 `write` 뿐이다"
    );
}

/// 저장 단추 말고 플레이그라운드 명령들이 부르는 본문(시작값·발화 목록·예상 호출 수·조립된 프롬프트·실행·저장 전 확인의
/// 계획과 실행)을 임시 `Runtime` 위에서 돌린다. 뒤에도 변경 기록이 비어 있고 저장된 설정이 그대로다.
#[tokio::test]
async fn the_commands_before_saving_leave_the_settings_db_untouched() {
    use talkloft_core::CancelToken;
    use talkloft_runtime::playground::{AssemblyChains, RunFiles};

    use crate::playground::{
        PlaygroundFrom, PlaygroundRunInput, PlaygroundSourceInput, PlaygroundVariantInput,
        check_plan_in, estimate_in, plan_check, plan_in, start_in, stored as stored_set,
        utterances_in,
    };
    use crate::settings_screen::profiles::ProfileLlmMethod;

    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let settings = stored(&runtime);
    assert!(changes(&runtime).is_empty());

    let start = start_in(&runtime, Some("chat")).unwrap();
    assert!(start_in(&runtime, None).is_ok());
    assert!(utterances_in(&runtime, 20).unwrap().is_empty());
    let mut fields = start.fields.clone();
    // 정리를 끄면 LLM 을 부르지 않고 실행이 끝난다(네트워크 없음).
    fields.llm_method = Some(ProfileLlmMethod::Off);
    fields.instructions = "실험 지시문".into();
    let variant = PlaygroundVariantInput {
        name: "now".into(),
        profile_id: start.profile_id.clone(),
        fields: fields.clone(),
        common: start.common.clone(),
        weak_dbfs: Some(-30.0),
    };
    let input = PlaygroundRunInput {
        variants: vec![variant.clone()],
        source: PlaygroundSourceInput::Text {
            text: "리액트 훅 얘기".into(),
            from: PlaygroundFrom::Replace,
            context: None,
        },
    };
    estimate_in(&runtime, &input, &crate::playground::no_recordings).unwrap();
    crate::playground::assembled_prompt(&stored_set(&runtime).unwrap(), &variant).unwrap();
    let chains = AssemblyChains::new(runtime.secrets().clone());
    let sink = RunFiles::in_data_dir(&runtime.paths().data_dir);
    plan_in(&runtime, &input, &crate::playground::no_recordings)
        .unwrap()
        .0
        .run_cancellable(false, &chains, None, &sink, CancelToken::new())
        .await
        .unwrap();

    let check = PlaygroundSaveCheckInput {
        profile_id: start.profile_id.clone(),
        fields,
        common: start.common.clone(),
        include_common: true,
    };
    check_plan_in(&runtime, &check).unwrap();
    plan_check(&runtime, &check)
        .unwrap()
        .run(false, &chains, &sink, &talkloft_eval::EvalScorer)
        .await
        .unwrap();

    assert!(changes(&runtime).is_empty(), "변경 기록이 비어 있다");
    assert_eq!(stored(&runtime), settings, "저장된 설정이 그대로다");
}

// --- 녹음 입력 (D-69) ---

/// 받아쓴 글을 바로 주는 가짜 이 기기 STT. 받은 오디오 길이를 센다.
struct RecordedStt(std::sync::Mutex<Vec<usize>>);

#[talkloft_core::async_trait]
impl talkloft_core::SttProvider for RecordedStt {
    fn id(&self) -> &str {
        "fake"
    }

    fn capabilities(&self) -> talkloft_core::SttCapabilities {
        talkloft_core::SttCapabilities::default()
    }

    async fn transcribe(
        &self,
        req: talkloft_core::SttRequest,
        _cancel: talkloft_core::CancelToken,
    ) -> Result<talkloft_core::SttResult, talkloft_core::ProviderError> {
        self.0.lock().unwrap().push(req.pcm.len());
        Ok(talkloft_core::SttResult {
            text: talkloft_core::Sensitive::new("리액트 훅 얘기".to_owned()),
            language: Some("ko".into()),
            elapsed: std::time::Duration::from_millis(5),
            model: "fake".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

/// 데이터 폴더의 파일 목록(경로, 크기). 기록 DB 의 WAL 처럼 열기만 해도 바뀌는 파일은 크기를 보지 않는다.
fn files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// 녹음 입력을 명령과 같은 길(메모리 녹음 → 요청 → 계획 → 이 기기 STT·정리 → 결과 파일)로 돌린다. 오디오 파일이 어디에도
/// 생기지 않고(최근 오디오 보관 폴더 포함) 기록 DB 에 발화가 남지 않으며, 생기는 것은 `playground/runs/` 의 결과 파일
/// 하나뿐이다. 버린 녹음으로는 돌지 않는다.
#[tokio::test]
async fn a_recording_run_writes_no_audio_and_leaves_no_utterance() {
    use talkloft_core::CancelToken;
    use talkloft_runtime::playground::{AssemblyChains, RunFiles};
    use talkloft_runtime::replay_stt::AssemblySttReplay;

    use crate::playground::{
        PlaygroundRunInput, PlaygroundSourceInput, PlaygroundVariantInput, plan_in, start_in,
        utterances_in,
    };
    use crate::settings_screen::profiles::ProfileLlmMethod;
    use crate::shell::playground_mic::{LIMIT, PlaygroundMic};

    let dir = tempfile::tempdir().unwrap();
    let runtime = start(dir.path());
    let data = runtime.paths().data_dir.clone();
    let before = files(&data);
    assert!(utterances_in(&runtime, 20).unwrap().is_empty());

    // 마이크 대신 메모리 녹음 하나(2초).
    let mic = PlaygroundMic::new(LIMIT, |_, _| {});
    let pcm: Arc<[f32]> = vec![0.1; 32_000].into();
    let id = mic
        .start(|| Ok(Arc::new(MemoryRecording(std::sync::Mutex::new(Some(pcm)))) as _))
        .unwrap();
    let recorded = mic.stop(id).unwrap();
    assert_eq!(recorded.audio_ms(), 2000);

    let start = start_in(&runtime, None).unwrap();
    let mut fields = start.fields.clone();
    fields.llm_method = Some(ProfileLlmMethod::Off);
    let input = PlaygroundRunInput {
        variants: vec![PlaygroundVariantInput {
            name: "now".into(),
            profile_id: None,
            fields,
            common: start.common.clone(),
            weak_dbfs: None,
        }],
        source: PlaygroundSourceInput::Recording {
            id: id.to_string(),
            context: None,
        },
    };
    let stt = Arc::new(RecordedStt(std::sync::Mutex::default()));
    let local = Arc::clone(&stt);
    // VAD 는 모델 파일이 없어도 되는 earshot 이 아니라 기본값(silero)이라, 자르기를 지나지 않게 이 기기 칸과 자르기만
    // 가짜로 바꾼 replay 를 쓴다 — 아래 `MemoryReplay`.
    let replay = MemoryReplay {
        inner: AssemblySttReplay::new(
            &data,
            runtime.secrets().clone(),
            runtime.engine().clone(),
            runtime.vad_resources().clone(),
        )
        .with_local(Arc::new(move |_: &str| {
            Ok(Arc::clone(&local) as Arc<dyn talkloft_core::SttProvider>)
        })),
    };
    let chains = AssemblyChains::new(runtime.secrets().clone());
    let sink = RunFiles::in_data_dir(&data);
    let report = plan_in(&runtime, &input, &|id| mic.audio(id))
        .unwrap()
        .0
        .run_cancellable(false, &chains, Some(&replay), &sink, CancelToken::new())
        .await
        .unwrap();
    assert_eq!(*stt.0.lock().unwrap(), [32_000], "메모리 녹음을 받아썼다");
    assert_eq!(report.results[0].stt.as_ref().unwrap().status(), "complete");

    assert!(
        utterances_in(&runtime, 20).unwrap().is_empty(),
        "기록 DB 에 발화가 없다"
    );
    let after = files(&data);
    let added: Vec<&String> = after.iter().filter(|f| !before.contains(f)).collect();
    assert_eq!(added.len(), 1, "{added:?}");
    assert!(added[0].starts_with("playground/runs/") && added[0].ends_with("-replay.jsonl"));
    assert!(
        !after.iter().any(|f| f.contains("audio")),
        "오디오 파일이 없다: {after:?}"
    );

    // 화면을 떠나면 버린다 — 같은 녹음으로 다시 돌 수 없다.
    mic.discard();
    assert!(matches!(
        plan_in(&runtime, &input, &|id| mic.audio(id)),
        Err(CommandError::PlaygroundRecordingGone)
    ));
}

/// 멈추면 미리 넣은 PCM 을 주는 녹음.
struct MemoryRecording(std::sync::Mutex<Option<Arc<[f32]>>>);

#[talkloft_core::async_trait]
impl talkloft_core::AudioSource for MemoryRecording {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(
        &self,
    ) -> Result<Option<talkloft_core::AudioChunk>, talkloft_core::AudioError> {
        Ok(None)
    }

    fn stop(&self) {}
}

impl crate::dictation::Recording for MemoryRecording {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        self.0.lock().unwrap().take()
    }
}

/// 실제 replay 의 STT 체인을 쓰되 자르기만 녹음 전체 한 조각으로 바꾼다(silero 모델 파일 없이 돈다).
struct MemoryReplay {
    inner: talkloft_runtime::replay_stt::AssemblySttReplay,
}

impl talkloft_core::playground::SttReplay for MemoryReplay {
    fn prepare(
        &self,
        settings: Arc<talkloft_config::ConfigSet>,
        weak_min_dbfs: Option<f32>,
    ) -> Result<Arc<dyn talkloft_core::playground::VariantStt>, String> {
        Ok(Arc::new(WholeChunk(
            self.inner.prepare(settings, weak_min_dbfs)?,
        )))
    }
}

struct WholeChunk(Arc<dyn talkloft_core::playground::VariantStt>);

impl talkloft_core::playground::VariantStt for WholeChunk {
    fn stt(
        &self,
        profile: Option<&talkloft_config::Profile>,
    ) -> Result<(Arc<talkloft_core::SttChain>, talkloft_core::SttSettings), String> {
        self.0.stt(profile)
    }

    fn chunks(&self, audio_path: &str) -> Result<Option<Vec<talkloft_core::AudioChunk>>, String> {
        self.0.chunks(audio_path)
    }

    fn segment(&self, pcm: &[f32]) -> Result<Vec<talkloft_core::AudioChunk>, String> {
        Ok(vec![talkloft_core::AudioChunk {
            pcm: pcm.into(),
            start_ms: 0,
            end_ms: pcm.len() as u64 / 16,
            weak: None,
        }])
    }
}
