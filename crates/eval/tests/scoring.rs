//! 채점·요약·결과 파일·비교 시험. 단계별 출력이 이미 있는 텍스트로만 돈다(STT·LLM 없음).

use talkloft_eval::{
    CharErrors, EvalError, ItemKey, ItemResult, Manifest, Mic, MicFilter, Ratio, Register, RunInfo,
    RunSummary, SentenceTone, SplitFilter, Summary, ToneClassifier, compare, parse_stage_outputs,
    read_items_jsonl, render_summary_md, score_outputs, write_run,
};

const MANIFEST: &str = "\
version: 1
items:
  - id: msg-001
    category: messenger
    profile: messenger
    split: dev
    audio: { builtin: msg-001.builtin.wav, usb: msg-001.usb.wav }
    verbatim: 서버 React 배포했어
    expected: 서버 React 배포했어요.
    terms: [React]
    keep_korean: [서버]
  - id: short-001
    category: short
    profile: messenger
    split: dev
    audio: { builtin: short-001.builtin.wav }
    verbatim: 좋아
    expected: 좋아.
  - id: hold-001
    category: short
    profile: messenger
    split: holdout
    audio: { builtin: hold-001.builtin.wav }
    verbatim: 응
    expected: 응
";

const OUTPUTS: &str = r#"
{"id":"msg-001","texts":{"stt":"서버 리액트 배포했어","replaced":"서버 React 배포했어","final":"server React 배포했습니다."},"fallback":true,"tail_latency_ms":1500}
{"id":"short-001","mic":"builtin","texts":{"stt":"좋아","replaced":"좋아","final":"좋아"},"tail_latency_ms":900}
{"id":"hold-001","texts":{"stt":"응","replaced":"응","final":"응"}}
"#;

/// 시험용 분류기: 문장부호로 문장을 나누고 마지막 글자를 어미로 본다.
fn fake_classifier(text: &str) -> Vec<SentenceTone> {
    text.split(['.', '?', '!'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let register = if s.ends_with("습니다") {
                Register::Hapsyo
            } else if s.ends_with('요') {
                Register::Haeyo
            } else if s.ends_with('어') || s.ends_with('아') {
                Register::Hae
            } else {
                Register::Unknown
            };
            SentenceTone {
                register,
                ending: s.chars().last().map(String::from),
            }
        })
        .collect()
}

fn score(classifier: Option<&dyn ToneClassifier>) -> talkloft_eval::Scoring {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let outputs = parse_stage_outputs(OUTPUTS).unwrap();
    score_outputs(
        &manifest,
        outputs,
        SplitFilter::Dev,
        MicFilter::Builtin,
        classifier,
    )
    .unwrap()
}

#[test]
fn scores_each_metric_by_hand() {
    let scoring = score(Some(&fake_classifier));
    let item = &scoring.items[0];
    assert_eq!(item.key(), ItemKey::new("msg-001", Mic::Builtin));
    let m = &item.metrics;
    // 정답 "서버react배포했어"(11자) 대 "서버리액트배포했어": react → 리액트 = 치환 3 + 삭제 2.
    assert_eq!(m.stt_cer, Some(CharErrors::new(5, 11)));
    // 정답 "서버react배포했어요"(12자) 대 "serverreact배포했습니다":
    // 서버 → server 치환 2 + 삽입 4, 어요 → 습니다 치환 2 + 삽입 1 = 9.
    assert_eq!(m.final_cer, Some(CharErrors::new(9, 12)));
    assert_eq!(m.term_accuracy.stt, Some(Ratio::new(0, 1)));
    assert_eq!(m.term_accuracy.replaced, Some(Ratio::new(1, 1)));
    assert_eq!(m.term_accuracy.final_text, Some(Ratio::new(1, 1)));
    // "서버" 가 결과에 없다.
    assert_eq!(m.over_restoration, Some(Ratio::new(1, 1)));
    // LLM 입력(치환 후) 해체 → 결과 합쇼체.
    assert_eq!(m.tone_retention, Some(Ratio::new(0, 1)));
    // expected 어미 "요" → 결과 "다".
    assert_eq!(m.ending_retention, Some(Ratio::new(0, 1)));
    // 최종 CER 9/12 = 0.75 > 0.3
    assert!(m.review_candidate);

    let short = &scoring.items[1].metrics;
    assert_eq!(short.stt_cer, Some(CharErrors::new(0, 2)));
    assert_eq!(short.term_accuracy.final_text, Some(Ratio::new(0, 0)));
    assert_eq!(short.tone_retention, Some(Ratio::new(1, 1)));
    assert!(!short.review_candidate);
}

#[test]
fn split_filter_and_missing_outputs() {
    let scoring = score(None);
    // holdout 줄은 dev 실행에서 건너뛴다.
    let ids: Vec<_> = scoring.items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, ["msg-001", "short-001"]);
    assert_eq!(scoring.skipped, 1);
    assert!(scoring.missing.is_empty());

    // usb 를 채점하면 usb 녹음이 있는 발화만 출력이 빠진 것으로 센다.
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let scoring = score_outputs(
        &manifest,
        parse_stage_outputs(OUTPUTS).unwrap(),
        SplitFilter::Dev,
        MicFilter::All,
        None,
    )
    .unwrap();
    assert_eq!(scoring.missing, [ItemKey::new("msg-001", Mic::Usb)]);
}

#[test]
fn missing_texts_leave_metrics_unmeasured() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let outputs = parse_stage_outputs(r#"{"id":"msg-001","texts":{"stt":"서버"}}"#).unwrap();
    let scoring = score_outputs(
        &manifest,
        outputs,
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(&fake_classifier),
    )
    .unwrap();
    let m = &scoring.items[0].metrics;
    assert!(m.stt_cer.is_some());
    assert_eq!(m.final_cer, None);
    assert_eq!(m.term_accuracy.replaced, None);
    assert_eq!(m.term_accuracy.final_text, None);
    assert_eq!(m.over_restoration, None);
    assert_eq!(m.tone_retention, None);
    assert!(!m.review_candidate);
    assert_eq!(scoring.missing, [ItemKey::new("short-001", Mic::Builtin)]);
}

#[test]
fn no_classifier_leaves_tone_unmeasured() {
    let m = &score(None).items[0].metrics;
    assert_eq!(m.tone_retention, None);
    assert_eq!(m.ending_retention, None);
}

#[test]
fn rejects_unknown_and_duplicate_outputs() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let run = |text: &str| {
        score_outputs(
            &manifest,
            parse_stage_outputs(text).unwrap(),
            SplitFilter::All,
            MicFilter::All,
            None,
        )
    };
    let err = run(r#"{"id":"nope-001","texts":{}}"#).unwrap_err();
    assert!(
        matches!(err, EvalError::UnknownItem(ref id) if id == "nope-001"),
        "{err}"
    );
    let err =
        run("{\"id\":\"short-001\"}\n{\"id\":\"short-001\",\"mic\":\"builtin\"}").unwrap_err();
    assert!(matches!(err, EvalError::DuplicateOutput(_)), "{err}");
}

#[test]
fn stage_output_errors_have_line_numbers() {
    let err = parse_stage_outputs("{\"id\":\"a\"}\n\n{\"id\": 3}\n").unwrap_err();
    let message = err.to_string();
    assert!(message.contains("3번째 줄"), "{message}");
    // 오류 메시지에 줄 내용(받아쓴 텍스트일 수 있다)을 싣지 않는다.
    let err = parse_stage_outputs(r#"{"id":"a","texts":{"stt":"비밀-카나리아"}"#).unwrap_err();
    assert!(!err.to_string().contains("카나리아"), "{err}");
    // serde 는 틀린 타입의 값을 메시지에 싣는다. 그 값을 지운다.
    let err = parse_stage_outputs(r#"{"id":"a","texts":"비밀-카나리아"}"#).unwrap_err();
    assert!(!err.to_string().contains("카나리아"), "{err}");
    assert!(err.to_string().contains("invalid type: string"), "{err}");
    // 값 안에 ", expected" 가 들어 있어도 값이 남지 않는다.
    let err = parse_stage_outputs(r#"{"id":"a","texts":"비밀문장, expected 카나리아-1 끝"}"#)
        .unwrap_err();
    assert!(!err.to_string().contains("카나리아"), "{err}");
    assert!(
        err.to_string().contains("expected struct StageTexts"),
        "{err}"
    );
    // 열거형의 모르는 값도 메시지에서 지운다.
    let err = parse_stage_outputs(r#"{"id":"a","mic":"카나리아-2 받아쓴 문장"}"#).unwrap_err();
    assert!(!err.to_string().contains("카나리아"), "{err}");
    assert!(err.to_string().contains("unknown variant"), "{err}");
}

#[test]
fn summary_aggregates_by_summing() {
    let scoring = score(Some(&fake_classifier));
    let summary = Summary::from_items(&scoring.items);
    let m = &summary.metrics;
    assert_eq!(m.items, 2);
    // (5 + 0) / (11 + 2), (9 + 0) / (12 + 2)
    assert_eq!(m.stt_cer.value, CharErrors::new(5, 13));
    assert_eq!(m.stt_cer.items, 2);
    assert_eq!(m.final_cer.value, CharErrors::new(9, 14));
    assert_eq!(m.term_accuracy.stt.value, Ratio::new(0, 1));
    assert_eq!(m.term_accuracy.final_text.value, Ratio::new(1, 1));
    assert_eq!(m.over_restoration.value, Ratio::new(1, 1));
    assert_eq!(m.tone_retention.value, Ratio::new(1, 2));
    assert_eq!(m.ending_retention.value, Ratio::new(1, 2));
    // fallback 은 값이 있는 발화만 센다.
    assert_eq!(m.fallback.value, Ratio::new(1, 1));
    assert_eq!(m.fallback.items, 1);
    let latency = m.tail_latency_ms.as_ref().unwrap();
    assert_eq!((latency.p50, latency.p90, latency.items), (900, 1500, 2));

    assert_eq!(summary.by_category.len(), 2);
    assert_eq!(summary.by_category["messenger"].items, 1);
    assert_eq!(
        summary.by_category["short"].final_cer.value,
        CharErrors::new(0, 2)
    );
    assert_eq!(
        summary.review_candidates,
        [ItemKey::new("msg-001", Mic::Builtin)]
    );
    let worst: Vec<_> = summary
        .worst_final_cer
        .iter()
        .map(|w| w.id.as_str())
        .collect();
    assert_eq!(worst, ["msg-001", "short-001"]);
}

fn run_info(missing: Vec<ItemKey>) -> RunInfo {
    RunInfo {
        run_id: "test-run".to_owned(),
        mode: "score".to_owned(),
        manifest: "eval/manifest.yaml".into(),
        input: Some("outputs.jsonl".into()),
        split: SplitFilter::Dev,
        mic: MicFilter::Builtin,
        tone_classifier: true,
        skipped: 1,
        missing,
    }
}

#[test]
fn summary_md_format() {
    let scoring = score(Some(&fake_classifier));
    let summary = RunSummary::from_items(&scoring.items, MicFilter::Builtin);
    let md = render_summary_md(&run_info(vec![ItemKey::new("x-001", Mic::Usb)]), &summary);

    for line in [
        "# 평가 결과 test-run",
        "## 내장 마이크 (builtin, 기준)",
        "### 지표",
        "| 지표 | 값 | 발화 수 | 목표 |",
        "| STT CER | 38.5% | 2 | - |",
        "| 최종 CER | 64.3% | 2 | - |",
        "| 영어 용어 정확도 (STT) | 0.0% | 2 | - |",
        "| 영어 용어 정확도 (치환 후) | 100.0% | 2 | - |",
        "| 영어 용어 정확도 (최종) | 100.0% | 2 | 95% 이상 |",
        "| 과잉 복원율 | 100.0% | 2 | 0% |",
        "| 말투 등급 유지율 | 50.0% | 2 | 98% 이상 |",
        "| 종결 어미 유지율 | 50.0% | 2 | 기록 |",
        "| 폴백 비율 | 100.0% | 1 | 기록 |",
        "| 꼬리 지연 p50 | 900 ms | 2 | - |",
        "| 꼬리 지연 p90 | 1500 ms | 2 | 정상 경로 2초 이하 |",
        "### 범주별",
        "| messenger | 1 | 45.5% | 75.0% | 100.0% | 100.0% | 0.0% |",
        "| short | 1 | 0.0% | 0.0% | - | - | 100.0% |",
        "### 최종 CER이 높은 발화",
        "| msg-001 | builtin | messenger | 75.0% |",
        "### 답변·요약 확인 후보",
        "- msg-001 (builtin)",
        "- 출력 없음: x-001 (usb)",
    ] {
        assert!(
            md.lines().any(|l| l == line),
            "missing line {line:?} in:\n{md}"
        );
    }
    // summary.md 는 eval/reports/ 에 커밋될 수 있어 발화 내용을 싣지 않는다.
    for text in ["서버", "React", "배포", "좋아", "server"] {
        assert!(!md.contains(text), "summary.md contains {text:?}:\n{md}");
    }
}

#[test]
fn summary_md_marks_unmeasured_tone() {
    let scoring = score(None);
    let mut info = run_info(vec![]);
    info.tone_classifier = false;
    let md = render_summary_md(
        &info,
        &RunSummary::from_items(&scoring.items, MicFilter::Builtin),
    );
    assert!(
        md.contains("| 말투 등급 유지율 | - | 0 | 98% 이상 |"),
        "{md}"
    );
    assert!(md.contains("말투 분류기"), "{md}");
}

#[test]
fn items_jsonl_round_trips_and_rescores() {
    let scoring = score(Some(&fake_classifier));
    let dir = tempfile::tempdir().unwrap();
    let run_dir = dir.path().join("results/test-run");
    let summary = RunSummary::from_items(&scoring.items, MicFilter::Builtin);
    write_run(&run_dir, &run_info(vec![]), &scoring.items, &summary).unwrap();

    let jsonl = std::fs::read_to_string(run_dir.join("items.jsonl")).unwrap();
    let lines: Vec<serde_json::Value> = jsonl
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    let first = &lines[0];
    assert_eq!(first["id"], "msg-001");
    assert_eq!(first["mic"], "builtin");
    assert_eq!(first["category"], "messenger");
    assert_eq!(first["split"], "dev");
    assert_eq!(first["texts"]["final"], "server React 배포했습니다.");
    assert_eq!(first["metrics"]["final_cer"]["edits"], 9);
    assert_eq!(first["metrics"]["final_cer"]["rate"], 0.75);
    assert_eq!(first["metrics"]["term_accuracy"]["final"]["hits"], 1);
    assert_eq!(first["fallback"], true);
    assert_eq!(first["tail_latency_ms"], 1500);
    assert!(run_dir.join("summary.md").is_file());

    let read: Vec<ItemResult> = read_items_jsonl(&run_dir.join("items.jsonl")).unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].metrics, scoring.items[0].metrics);
    assert_eq!(
        read[0].texts.final_text.as_ref().unwrap().expose(),
        "server React 배포했습니다."
    );

    // 이전 실행의 items.jsonl 을 그대로 다시 채점할 수 있다.
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let rescored = score_outputs(
        &manifest,
        parse_stage_outputs(&jsonl).unwrap(),
        SplitFilter::Dev,
        MicFilter::Builtin,
        Some(&fake_classifier),
    )
    .unwrap();
    assert_eq!(rescored.items[0].metrics, scoring.items[0].metrics);
    assert_eq!(rescored.items[0].fallback, Some(true));

    // 같은 실행 폴더를 덮어쓰지 않는다.
    let err = write_run(&run_dir, &run_info(vec![]), &scoring.items, &summary).unwrap_err();
    assert!(matches!(err, EvalError::RunExists(_)), "{err}");
}

#[test]
fn compare_shows_metric_deltas_and_changed_items() {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let run = |outputs: &str| {
        score_outputs(
            &manifest,
            parse_stage_outputs(outputs).unwrap(),
            SplitFilter::All,
            MicFilter::Builtin,
            Some(&fake_classifier),
        )
        .unwrap()
        .items
    };
    let a = run(OUTPUTS);
    // msg-001 의 최종 결과만 고치고 hold-001 은 빼고 돌린다.
    let b = run(&OUTPUTS
        .replace("server React 배포했습니다.", "서버 React 배포했어요.")
        .lines()
        .filter(|l| !l.contains("hold-001"))
        .collect::<Vec<_>>()
        .join("\n"));

    let cmp = compare(&a, &b);
    let final_cer = cmp.metrics[&Mic::Builtin]
        .iter()
        .find(|m| m.key == "final_cer")
        .unwrap();
    // a: (9 + 0 + 0) / (12 + 2 + 1), b: 0 / (12 + 2)
    assert_eq!(final_cer.a, Some(9.0 / 15.0));
    assert_eq!(final_cer.b, Some(0.0));
    assert_eq!(cmp.changed.len(), 1);
    assert_eq!(cmp.changed[0].key, ItemKey::new("msg-001", Mic::Builtin));
    assert_eq!(cmp.changed[0].stages, ["final"]);
    assert_eq!(cmp.only_in_a, [ItemKey::new("hold-001", Mic::Builtin)]);
    assert!(cmp.only_in_b.is_empty());

    let text = cmp.render();
    assert!(
        text.contains("| 최종 CER | 60.0% | 0.0% | -60.0%p |"),
        "{text}"
    );
    assert!(text.contains("server React 배포했습니다."), "{text}");
    assert!(text.contains("서버 React 배포했어요."), "{text}");
    assert!(text.contains("hold-001 (builtin)"), "{text}");
}

const USB_OUTPUTS: &str = r#"{"id":"msg-001","mic":"usb","texts":{"stt":"서버 React 배포했어","replaced":"서버 React 배포했어","final":"서버 React 배포했어요."}}"#;

fn score_all_mics(usb: &str) -> Vec<ItemResult> {
    let manifest = Manifest::parse(MANIFEST).unwrap();
    score_outputs(
        &manifest,
        parse_stage_outputs(&format!("{OUTPUTS}\n{usb}")).unwrap(),
        SplitFilter::Dev,
        MicFilter::All,
        Some(&fake_classifier),
    )
    .unwrap()
    .items
}

/// evaluation.md 「마이크 비교」: 목표는 내장 마이크로 판단하고 USB 는 같은 지표를 참고로 따로 낸다.
#[test]
fn summary_splits_by_mic() {
    let items = score_all_mics(USB_OUTPUTS);
    let run = RunSummary::from_items(&items, MicFilter::All);
    let builtin = &run.mics[&Mic::Builtin];
    let usb = &run.mics[&Mic::Usb];
    // 내장 마이크 값은 USB 줄이 더해져도 그대로다: (9 + 0) / (12 + 2).
    assert_eq!(builtin.metrics.items, 2);
    assert_eq!(builtin.metrics.final_cer.value, CharErrors::new(9, 14));
    // USB 는 msg-001 하나, 결과가 정답과 같다.
    assert_eq!(usb.metrics.items, 1);
    assert_eq!(usb.metrics.stt_cer.value, CharErrors::new(0, 11));
    assert_eq!(usb.metrics.final_cer.value, CharErrors::new(0, 12));
    assert!(usb.review_candidates.is_empty());
    assert_eq!(run.items(), 3);

    let only = RunSummary::from_items(&items, MicFilter::Builtin);
    assert_eq!(only.mics.keys().collect::<Vec<_>>(), [&Mic::Builtin]);

    let mut info = run_info(vec![]);
    info.mic = MicFilter::All;
    let md = render_summary_md(&info, &run);
    let (builtin_md, usb_md) = md.split_at(md.find("## USB 마이크 (usb, 참고)").unwrap());
    assert!(
        builtin_md.contains("## 내장 마이크 (builtin, 기준)"),
        "{md}"
    );
    assert!(
        builtin_md
            .lines()
            .any(|l| l == "| 최종 CER | 64.3% | 2 | - |"),
        "{md}"
    );
    assert!(builtin_md.contains("95% 이상"), "{md}");
    // USB 표에는 목표 칸이 없다.
    assert!(
        usb_md.lines().any(|l| l == "| 지표 | 값 | 발화 수 |"),
        "{md}"
    );
    assert!(
        usb_md.lines().any(|l| l == "| 최종 CER | 0.0% | 1 |"),
        "{md}"
    );
    assert!(!usb_md.contains("95% 이상"), "{md}");
}

#[test]
fn compare_splits_metrics_by_mic() {
    let a = score_all_mics(USB_OUTPUTS);
    let b = score_all_mics(
        &USB_OUTPUTS.replace("서버 React 배포했어요.", "server React 배포했습니다."),
    );
    let cmp = compare(&a, &b);
    let final_cer = |mic: Mic| {
        cmp.metrics[&mic]
            .iter()
            .find(|m| m.key == "final_cer")
            .unwrap()
            .clone()
    };
    assert_eq!(final_cer(Mic::Builtin).delta, Some(0.0));
    let usb = final_cer(Mic::Usb);
    assert_eq!((usb.a, usb.b), (Some(0.0), Some(0.75)));
    assert_eq!(cmp.changed.len(), 1);
    assert_eq!(cmp.changed[0].key, ItemKey::new("msg-001", Mic::Usb));

    let text = cmp.render();
    let (builtin_txt, usb_txt) = text.split_at(text.find("## 지표 — usb (참고)").unwrap());
    assert!(builtin_txt.contains("## 지표 — builtin (기준)"), "{text}");
    assert!(
        builtin_txt.contains("| 최종 CER | 64.3% | 64.3% | +0.0%p |"),
        "{text}"
    );
    assert!(
        usb_txt.contains("| 최종 CER | 0.0% | 75.0% | +75.0%p |"),
        "{text}"
    );
}
