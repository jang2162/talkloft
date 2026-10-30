//! 녹음 길이로 `duration_ms` 채우기 시험(`talkloft eval durations`). 녹음은 임시 폴더의 합성 WAV다.

use std::path::Path;

use talkloft_eval::{DurationChange, EvalError, Manifest, plan_durations, set_durations};

/// 주석·따옴표 ID·값 뒤 주석·`audio` 아래 같은 이름 키 등 원문을 그대로 둬야 하는 것을 섞는다.
const MANIFEST: &str = "\
# 머리 주석
version: 1
items:
  - id: a
    category: c
    profile: p
    split: dev
    audio:
      builtin: a.builtin.wav
    duration_ms: null   # 녹음 후 채움
    verbatim: 카나리아-a 정답 문장
    expected: null
    # 항목 안 주석
  - id: \"b\"
    category: c
    profile: p
    split: holdout
    audio: { builtin: b.builtin.wav }
    duration_ms: 999
    terms: [React]
  - id: c
    category: c
    profile: p
    split: dev
    audio: { builtin: c.builtin.wav }
    duration_ms: 1500
  - id: d
    category: c
    profile: p
    split: dev
    audio: { builtin: d.builtin.wav }
    duration_ms: null
";

fn change(id: &str, from: Option<u64>, to: u64) -> DurationChange {
    DurationChange {
        id: id.to_owned(),
        from,
        to,
    }
}

fn write_wav(path: &Path, samples: usize, sample_rate: u32) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec).unwrap();
    for n in 0..samples {
        writer.write_sample(((n % 64) as i16 - 32) * 100).unwrap();
    }
    writer.finalize().unwrap();
}

#[test]
fn plan_reads_builtin_recordings_and_skips_absent_ones() {
    let dir = tempfile::tempdir().unwrap();
    // a: 2.5초, b: 0.25초(지금 999 → 바뀜), c: 1.5초(그대로), d: 파일 없음.
    write_wav(&dir.path().join("a.builtin.wav"), 40_000, 16_000);
    write_wav(&dir.path().join("b.builtin.wav"), 4_000, 16_000);
    write_wav(&dir.path().join("c.builtin.wav"), 24_000, 16_000);
    // USB 녹음은 보지 않는다.
    write_wav(&dir.path().join("d.usb.wav"), 16_000, 16_000);

    let manifest = Manifest::parse(MANIFEST).unwrap();
    let plan = plan_durations(&manifest, dir.path()).unwrap();
    assert_eq!(
        plan.changes,
        [change("a", None, 2_500), change("b", Some(999), 250)]
    );
    assert_eq!(plan.unchanged, 1);
    assert_eq!(plan.absent, ["d"]);
}

#[test]
fn plan_stops_on_a_recording_in_the_wrong_format() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("a.builtin.wav"), 44_100, 44_100);
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let err = plan_durations(&manifest, dir.path()).unwrap_err();
    assert!(matches!(err, EvalError::Audio { .. }), "{err}");

    let err = plan_durations(&manifest, &dir.path().join("nope")).unwrap_err();
    assert!(err.to_string().contains("nope"), "{err}");
}

#[test]
fn only_the_duration_lines_change() {
    let out = set_durations(
        MANIFEST,
        &[change("a", None, 2_500), change("b", Some(999), 250)],
    )
    .unwrap();

    let before: Vec<&str> = MANIFEST.lines().collect();
    let after: Vec<&str> = out.lines().collect();
    assert_eq!(before.len(), after.len());
    let diff: Vec<(&str, &str)> = before
        .iter()
        .zip(&after)
        .filter(|(b, a)| b != a)
        .map(|(b, a)| (*b, *a))
        .collect();
    assert_eq!(
        diff,
        [
            (
                "    duration_ms: null   # 녹음 후 채움",
                "    duration_ms: 2500   # 녹음 후 채움"
            ),
            ("    duration_ms: 999", "    duration_ms: 250"),
        ]
    );
    let manifest = Manifest::parse(&out).unwrap();
    assert_eq!(manifest.get("a").unwrap().duration_ms, Some(2_500));
    assert_eq!(manifest.get("b").unwrap().duration_ms, Some(250));
    assert_eq!(manifest.get("c").unwrap().duration_ms, Some(1_500));
    assert_eq!(manifest.get("d").unwrap().duration_ms, None);
}

#[test]
fn windows_line_endings_stay() {
    let crlf = MANIFEST.replace('\n', "\r\n");
    let out = set_durations(&crlf, &[change("d", None, 700)]).unwrap();
    assert_eq!(
        out,
        crlf.replacen(
            "    duration_ms: null\r\n",
            "    duration_ms: 700\r\n",
            // d 의 줄은 마지막 `duration_ms: null` 이다. 앞의 a 줄은 주석이 붙어 이 꼴과 다르다.
            1
        )
    );
}

#[test]
fn an_item_without_a_duration_line_is_an_error_and_nothing_changes() {
    let text = MANIFEST.replace("    duration_ms: 1500\n", "");
    let err = set_durations(&text, &[change("a", None, 1), change("c", None, 2)]).unwrap_err();
    let message = err.to_string();
    assert!(message.contains("발화: c."), "{message}");
    assert!(!message.contains("카나리아"), "{message}");

    // 항목 안에서 들여쓰기가 다른 줄은 고치지 않는다. 여러 줄 메모 안의 `duration_ms:` 글자는 메모 내용이다.
    let memo = MANIFEST.replace(
        "    audio: { builtin: c.builtin.wav }\n    duration_ms: 1500\n",
        "    audio: { builtin: c.builtin.wav }\n    note: |\n      duration_ms: 1 이라고 적은 메모\n    duration_ms: 1500\n",
    );
    let out = set_durations(&memo, &[change("c", Some(1_500), 5)]).unwrap();
    assert_eq!(
        out,
        memo.replace("    duration_ms: 1500\n", "    duration_ms: 5\n")
    );
}
