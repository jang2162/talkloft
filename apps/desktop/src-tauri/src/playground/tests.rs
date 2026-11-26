use serde_json::json;
use talkloft_config::{FileKind, Platform, Sources};
use talkloft_core::playground::{
    CallEstimate, Original, ReplaceHit, ReplaceStep, Replayed, RunResult,
};

use super::*;

const CONFIG: &str = "version: 1
stt:
  remote: remote
  providers:
    local: { type: transcribe_cpp, model: qwen3-asr-1.7b }
    small: { type: transcribe_cpp, model: whisper-large-v3-turbo }
    remote: { type: openai_compatible, base_url: 'http://127.0.0.1:9/v1', model: whisper-1 }
llm:
  chain: [anthropic-fast, local]
  providers:
    anthropic-fast: { type: openai_compatible, base_url: 'http://127.0.0.1:9/v1', model: m1 }
    local: { type: openai_compatible, base_url: 'http://127.0.0.1:9/v1', model: m2 }
";

const PROFILES: &str = "version: 1
default: messenger
profiles:
  - id: messenger
    name: 메신저
    stt: { mode: remote_first, provider: small, language: en }
    llm: { style: casual, instructions: 반말 그대로, chain: [local] }
    output: { mode: preview }
  - id: quiet
    llm: { enabled: false, chain: [anthropic-fast] }
    stt: { language: null }
  - id: custom
    llm: { chain: [local, anthropic-fast] }
  - id: plain
";

fn settings() -> ConfigSet {
    ConfigSet::from_sources(
        &Sources::new("/cfg")
            .with(FileKind::Config, CONFIG)
            .with(FileKind::Profiles, PROFILES)
            .with(
                FileKind::Dictionary,
                "version: 1\nreplacements:\n  - { match: 리액트, to: React }\n",
            )
            .with_rules("- 원래 지침"),
        Platform::MacOs,
    )
    .expect("시험 설정이 검증을 지난다")
    .value
}

/// 화면이 시작값을 그대로 돌려주면 서비스에서도 시작 프로필 그대로다 — 「정리 방식」·언어의 「따름」·「자동 감지」·사용자
/// 지정 체인·「정리 안 함」의 남은 체인까지.
#[test]
fn start_values_round_trip_to_the_same_profile() {
    let set = settings();
    for id in ["messenger", "quiet", "custom", "plain"] {
        let profile = set.profiles.get(id).unwrap();
        let fields = fields_of(profile);
        assert_eq!(
            profile_fields(&fields),
            ProfileFields::of(profile),
            "{id}: {fields:?}"
        );
    }
    let messenger = fields_of(set.profiles.get("messenger").unwrap());
    assert_eq!(messenger.llm_method, Some(ProfileLlmMethod::LocalOnly));
    assert_eq!(messenger.output_mode, "preview");
    assert_eq!(
        messenger.language,
        PlaygroundLanguage {
            follows: false,
            value: Some("en".into())
        }
    );
    let quiet = fields_of(set.profiles.get("quiet").unwrap());
    assert_eq!(quiet.llm_method, Some(ProfileLlmMethod::Off));
    assert_eq!(
        quiet.language,
        PlaygroundLanguage {
            follows: false,
            value: None
        }
    );
    assert_eq!(
        fields_of(set.profiles.get("custom").unwrap()).llm_method,
        None
    );
    assert_eq!(
        fields_of(set.profiles.get("plain").unwrap()).llm_method,
        Some(ProfileLlmMethod::Follow)
    );
}

/// 정리 방식은 프로필 화면과 같은 뜻이다: 「따름」은 체인 없음, 넷은 그 체인, 「정리 안 함」은 끄고 체인은 남긴다.
#[test]
fn llm_methods_map_like_the_profiles_screen() {
    let mut fields = fields_of(settings().profiles.get("messenger").unwrap());
    let method = |fields: &mut PlaygroundFields, m| {
        fields.llm_method = m;
        let f = profile_fields(fields);
        (f.llm_enabled, f.llm_chain)
    };
    assert_eq!(
        method(&mut fields, Some(ProfileLlmMethod::Follow)),
        (true, None)
    );
    assert_eq!(
        method(&mut fields, Some(ProfileLlmMethod::ApiOnly)),
        (true, Some(vec!["anthropic-fast".to_owned()]))
    );
    assert_eq!(
        method(&mut fields, Some(ProfileLlmMethod::ApiThenLocal)),
        (
            true,
            Some(vec!["anthropic-fast".to_owned(), "local".to_owned()])
        )
    );
    assert_eq!(
        method(&mut fields, Some(ProfileLlmMethod::Off)),
        (false, Some(vec!["local".to_owned()]))
    );
    // 언어 「기본 따름」은 키 없음, 「자동 감지」는 `null`.
    fields.language = PlaygroundLanguage {
        follows: true,
        value: Some("ko".into()),
    };
    assert_eq!(profile_fields(&fields).stt_language, None);
    fields.language = PlaygroundLanguage {
        follows: false,
        value: None,
    };
    assert_eq!(profile_fields(&fields).stt_language, Some(None));
    // 빈 지시문은 지시문 없음이다.
    fields.instructions = "  ".into();
    assert_eq!(profile_fields(&fields).instructions, None);
}

#[test]
fn start_view_fills_every_field_from_stored_values() {
    let set = settings();
    let start = start_view(&set, Some("messenger")).unwrap();
    assert_eq!(start.profile_id.as_deref(), Some("messenger"));
    assert_eq!(start.fields.style.as_deref(), Some("casual"));
    assert_eq!(start.fields.instructions, "반말 그대로");
    assert_eq!(start.common.rules, "- 원래 지침");
    assert!(start.common.replacements_add.is_empty());
    assert_eq!(start.weak_dbfs, -60.0);
    assert_eq!(start.default_profile.as_deref(), Some("messenger"));
    assert_eq!(start.dictionary_rules, 1);
    // 이 기기 모델 제공자만 고른다(원격은 방식 칸이 고른다).
    let ids: Vec<&str> = start.stt_providers.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["local", "small"]);
    assert_eq!(
        start
            .profiles
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["메신저", "quiet", "custom", "plain"]
    );

    let none = start_view(&set, None).unwrap();
    assert_eq!(none.profile_id, None);
    assert_eq!(none.fields.llm_method, Some(ProfileLlmMethod::Follow));
    assert!(start_view(&set, Some("ghost")).is_none());
}

/// 실험 값은 저장된 설정 값을 바꾸지 않는다 — 얹은 결과는 새 값이다.
#[test]
fn values_lay_on_top_of_the_stored_settings() {
    let set = settings();
    let mut start = start_view(&set, Some("messenger")).unwrap();
    start.fields.style = Some("polished".into());
    start.common.rules = "- 새 지침".into();
    start.common.replacements_add = vec![
        PlaygroundReplacement {
            pattern: "쿼리".into(),
            to: "Query".into(),
        },
        PlaygroundReplacement {
            pattern: " ".into(),
            to: "x".into(),
        },
    ];
    let variant = PlaygroundVariantInput {
        name: "now".into(),
        profile_id: start.profile_id.clone(),
        fields: start.fields.clone(),
        common: start.common.clone(),
        weak_dbfs: None,
    };
    let (applied, profile) = apply_values(&set, &values_of(&variant)).unwrap();
    assert_eq!(profile.llm.style.as_deref(), Some("polished"));
    assert_eq!(applied.prompts.rules.as_deref(), Some("- 새 지침"));
    // 빈 찾을 말은 화면이 다 쓰기 전의 칸이라 빼고 보낸다.
    assert_eq!(applied.dictionary.replacements.len(), 2);
    assert_eq!(set.prompts.rules.as_deref(), Some("- 원래 지침"));
    assert_eq!(set.dictionary.replacements.len(), 1);
    // 조립된 프롬프트에 실험 값이 들어간다.
    let system = assembled_prompt(&set, &variant).unwrap();
    assert!(system.contains("- 새 지침"), "{system}");
}

#[test]
fn requests_parse_ids_and_sources() {
    let variant = |name: &str, weak_dbfs| PlaygroundVariantInput {
        name: name.into(),
        profile_id: None,
        fields: fields_of(&no_profile()),
        common: PlaygroundCommon {
            rules: String::new(),
            replacements_add: Vec::new(),
        },
        weak_dbfs,
    };
    let input = |source| PlaygroundRunInput {
        variants: vec![variant("start", None), variant("now", Some(-40.0))],
        source,
    };
    assert_eq!(
        request_of(&input(PlaygroundSourceInput::Trace {
            id: "nope".into(),
            from: PlaygroundFrom::Stt,
            context: true,
        }))
        .err(),
        Some(CommandError::HistoryNotFound)
    );
    let id = UtteranceId::new();
    let request = request_of(&input(PlaygroundSourceInput::Text {
        text: "안녕".into(),
        from: PlaygroundFrom::Llm,
        context: Some(id.to_string()),
    }))
    .unwrap();
    assert_eq!(request.variants.len(), 2);
    // 약한 조각 문턱은 변형마다 따로다(「시작 프로필 그대로」는 내장값).
    assert_eq!(request.variants[0].1.weak_min_dbfs, None);
    assert_eq!(request.variants[1].1.weak_min_dbfs, Some(-40.0));
    match request.source {
        PlaygroundSource::Text { from, context, .. } => {
            assert_eq!(from, ReplayFrom::Llm);
            assert_eq!(context, Some(id));
        }
        other => panic!("{other:?}"),
    }
    let stt = input(PlaygroundSourceInput::Trace {
        id: id.to_string(),
        from: PlaygroundFrom::Stt,
        context: true,
    });
    assert!(uses_stt(&stt));
    // ① 맥락을 끈 지난 발화는 그대로 서비스에 실린다.
    let off = request_of(&input(PlaygroundSourceInput::Trace {
        id: id.to_string(),
        from: PlaygroundFrom::Replace,
        context: false,
    }))
    .unwrap();
    assert!(matches!(
        off.source,
        PlaygroundSource::Trace { context: false, .. }
    ));
    assert!(!uses_stt(&input(PlaygroundSourceInput::Trace {
        id: id.to_string(),
        from: PlaygroundFrom::Replace,
        context: true,
    })));
    // 받아쓴 글·지시문은 `Debug` 에 싣지 않는다.
    let text = input(PlaygroundSourceInput::Text {
        text: "비밀 내용".into(),
        from: PlaygroundFrom::Replace,
        context: None,
    });
    assert!(!format!("{text:?}").contains("비밀"));
}

#[test]
fn estimates_and_errors_reach_the_screen_as_numbers_and_codes() {
    let e = estimate_view(
        CallEstimate {
            runs: 2,
            estimated_calls: 101,
            max_calls: 202,
        },
        2,
    );
    assert_eq!(
        e,
        PlaygroundEstimate {
            llm_calls: 101,
            max_llm_calls: 202,
            stt_runs: 2,
            limit: 100,
            needs_confirmation: true
        }
    );
    assert_eq!(
        serde_json::to_value(error_of(PlaygroundError::TooManyCalls {
            estimated: 120,
            limit: 100
        }))
        .unwrap(),
        json!({"kind": "playground_too_many_calls", "estimated": 120, "limit": 100})
    );
    assert_eq!(
        error_of(PlaygroundError::UnknownProfile("x".into())),
        CommandError::PlaygroundValues
    );
    assert_eq!(
        error_of(PlaygroundError::UnknownTrace("x".into())),
        CommandError::HistoryNotFound
    );
}

fn result(outcome: ReplayOutcome, reason: Option<&str>, text: Option<&str>) -> RunResult {
    RunResult {
        trace_id: None,
        eval_item: None,
        variant: "now".into(),
        profile_id: None,
        profile_missing: false,
        input: Some(Sensitive::new("시작 글".to_owned())),
        dictionary_hits: Some(1),
        replace: Some(ReplaceStep {
            hits: vec![ReplaceHit {
                rule: "리액트".into(),
                to: "React".into(),
            }],
            elapsed_us: 1500,
        }),
        original: Original {
            final_text: None,
            raw_text: None,
            replaced_text: None,
            llm_provider: None,
            llm_model: None,
            llm_skipped_reason: None,
            prompt_version_id: None,
            tone_shift: None,
            ending_changes: None,
        },
        replay: Replayed {
            outcome,
            text: text.map(|t| Sensitive::new(t.to_owned())),
            provider: None,
            model: None,
            reason: reason.map(str::to_owned),
            prompt_version_id: "sha256:x".into(),
            raw_output: None,
            attempts: json!([]),
            params: json!([]),
            guard: json!([{"provider": "local", "passed": false, "failure": "length_ratio",
                "length_ratio": 2.5, "terms_total": 2, "terms_missing": 1}]),
            tone_shift: None,
            ending_changes: Some(0),
            llm_ms: Some(900),
            input_tokens: None,
            output_tokens: None,
        },
        context: None,
        stt: None,
    }
}

/// ⑤ 최종 결과: 앱이었다면 입력했을 글. 정리 안 함·짧은 발화는 시작 글 그대로, 입력 없음·취소는 없다.
#[test]
fn the_final_text_is_what_the_app_would_have_typed() {
    let view = |r| variant_view(&r).final_text;
    assert_eq!(
        view(result(ReplayOutcome::Llm, None, Some("정리한 글"))).as_deref(),
        Some("정리한 글")
    );
    assert_eq!(
        view(result(
            ReplayOutcome::Raw,
            Some("fallback_unavailable"),
            Some("시작 글")
        ))
        .as_deref(),
        Some("시작 글")
    );
    assert_eq!(
        view(result(ReplayOutcome::Skipped, Some("disabled"), None)).as_deref(),
        Some("시작 글")
    );
    assert_eq!(
        view(result(ReplayOutcome::Skipped, Some("no_input"), None)),
        None
    );
    assert_eq!(view(result(ReplayOutcome::Cancelled, None, None)), None);

    let v = variant_view(&result(ReplayOutcome::Llm, None, Some("정리한 글")));
    let replace = v.replace.unwrap();
    assert_eq!(replace.text, "시작 글");
    assert_eq!(replace.elapsed_ms, 1.5);
    assert_eq!(
        replace.hits,
        [PlaygroundHit {
            rule: "리액트".into(),
            to: "React".into()
        }]
    );
    assert_eq!(
        v.llm.guard,
        [PlaygroundGuard {
            provider: "local".into(),
            passed: false,
            failure: Some("length_ratio".into()),
            length_ratio: Some(2.5),
            terms_total: 2,
            terms_missing: 1,
        }]
    );
    assert_eq!(v.llm.elapsed_ms, Some(900.0));
}

/// 플레이그라운드는 기록 DB 를 읽기 전용 연결로만 연다: 발화 목록·계획 뒤에도 파일(`-wal` 포함)이 그대로다.
#[test]
fn listing_and_planning_leave_the_history_db_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("talkloft.db");
    let store = talkloft_store::Store::open(&path).unwrap();
    let device = store.register_device("test-host").unwrap();
    let mut fields =
        talkloft_store::UtteranceFields::new(talkloft_store::UtteranceStatus::Inserted);
    fields.raw_text = Some(talkloft_store::SensitiveText::new(
        "음 그 리액트에서 의존성 배열 빼먹으면 어떻게 돼요",
    ));
    fields.replaced_text = Some(talkloft_store::SensitiveText::new(
        "음 그 React에서 의존성 배열 빼먹으면 어떻게 돼요",
    ));
    fields.audio_path = Some("audio/recent/a.wav".into());
    fields.audio_ms = Some(4200);
    let id = UtteranceId::new();
    store
        .insert_utterance(&talkloft_store::NewUtterance {
            id,
            device_id: device.id,
            fields,
        })
        .unwrap();
    drop(store);
    let bytes = || {
        let mut all = std::fs::read(&path).unwrap();
        if let Ok(w) = std::fs::read(dir.path().join("talkloft.db-wal")) {
            all.extend(w);
        }
        all
    };
    let before = bytes();

    let history = open_history(&path).unwrap();
    let rows = utterances(history.recent_utterances(10).unwrap(), &|_| true);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].has_audio && rows[0].has_transcript);
    assert_eq!(rows[0].audio_ms, Some(4200.0));
    assert_eq!(
        rows[0].text.as_deref(),
        Some("음 그 React에서 의존성 배열 빼먹으면 어떻게 돼요")
    );

    let set = settings();
    let start = start_view(&set, Some("messenger")).unwrap();
    let variant = PlaygroundVariantInput {
        name: "now".into(),
        profile_id: start.profile_id,
        fields: start.fields,
        common: start.common,
        weak_dbfs: None,
    };
    let experiment = plan(
        &history,
        &set,
        &PlaygroundRunInput {
            variants: vec![variant],
            source: PlaygroundSourceInput::Trace {
                id: id.to_string(),
                from: PlaygroundFrom::Replace,
                context: true,
            },
        },
        &crate::playground::no_recordings,
    )
    .unwrap();
    assert_eq!(experiment.estimate().estimated_calls, 1);
    // 보관 파일이 없으면 목록에서 「보관한 오디오 없음」이고, STT 부터 달라는 실행은 사전 치환부터 돈다(F1).
    let gone = utterances(history.recent_utterances(10).unwrap(), &|_| false);
    assert!(!gone[0].has_audio, "기록에 경로만 남은 발화");
    assert!(gone[0].has_transcript);
    let stt = PlaygroundRunInput {
        variants: Vec::new(),
        source: PlaygroundSourceInput::Trace {
            id: id.to_string(),
            from: PlaygroundFrom::Stt,
            context: true,
        },
    };
    let moved = kept_source(&history, &stt, &|_| false).unwrap();
    assert!(matches!(
        moved.source,
        PlaygroundSourceInput::Trace {
            from: PlaygroundFrom::Replace,
            context: true,
            ..
        }
    ));
    assert!(!uses_stt(&moved));
    let asked = std::cell::RefCell::new(Vec::new());
    let kept = kept_source(&history, &stt, &|p| {
        asked.borrow_mut().push(p.to_owned());
        true
    })
    .unwrap();
    assert_eq!(kept, stt, "파일이 있으면 그대로");
    assert_eq!(*asked.borrow(), ["audio/recent/a.wav"]);
    drop(history);
    assert_eq!(bytes(), before);
}

/// 시작 프로필 목록은 기본 이름 그대로인 프로필을 알린다(D-70 「기본 프로필 이름」). 이름이 없는 프로필은 `id` 를 보이고
/// 기본 이름이 아니다.
#[test]
fn start_view_marks_profiles_that_keep_their_default_name() {
    let start = start_view(&settings(), Some("messenger")).unwrap();
    let option = |id: &str| start.profiles.iter().find(|p| p.id == id).unwrap().clone();
    assert!(option("messenger").name_is_default, "메신저");
    assert!(!option("quiet").name_is_default);
    assert_eq!(option("plain").name, "plain");
    assert!(!option("plain").name_is_default);
}
