use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::chain::ChainEntry;
use crate::fakes::{FakeAudio, FakeStt, Step};
use crate::provider::ProviderError;
use crate::session::RecordingSession;
use crate::stt::SttProvider;

const SENTENCE: &str = "리액트 훅을 정리하고, 테스트 코드를 추가해 줘";

fn chain(stt: &Arc<FakeStt>) -> Arc<SttChain> {
    Arc::new(SttChain::new(vec![ChainEntry::new(
        stt.clone() as Arc<dyn SttProvider>,
        None,
    )]))
}

/// 실제 앱 확인에서 본 조각(30–930 / 930–4920 / 4920–5640ms)을 그대로 흉내 낸다. 셋째 조각이 둘째 문장을 되풀이한다.
async fn observed(third: &str) -> Transcript {
    let audio = FakeAudio::new(&[(930, 30, 930), (3990, 930, 4920), (720, 4920, 5640)]);
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("", 50),
            Step::ok(SENTENCE, 50),
            Step::ok(third, 50),
        ],
    );
    let session = RecordingSession::start(audio, chain(&stt), SttSettings::default());
    tokio::time::sleep(Duration::from_millis(6000)).await;
    session.finish().await.transcript
}

#[tokio::test(start_paused = true)]
async fn a_short_chunk_repeating_its_context_is_dropped() {
    let transcript = observed(SENTENCE).await;
    assert_eq!(transcript.text.expose(), SENTENCE);
    assert_eq!(transcript.context_echo_chunks, 1);
    assert_eq!(
        transcript.chunks.len(),
        3,
        "the chunk stays in the trace, emptied"
    );
    assert_eq!(transcript.chunks[2].text.expose(), "");
}

#[tokio::test(start_paused = true)]
async fn a_short_chunk_with_new_words_is_kept() {
    let transcript = observed("응").await;
    assert_eq!(*transcript.text.expose(), format!("{SENTENCE} 응"));
    assert_eq!(transcript.context_echo_chunks, 0);
}

#[test]
fn both_conditions_are_needed() {
    // 되풀이 + 불가능한 빠르기(19음절을 0.72초).
    assert!(is_context_echo(SENTENCE, SENTENCE, 720));
    // 같은 말을 실제로 다시 했다(소리 길이가 맞음).
    assert!(!is_context_echo(SENTENCE, SENTENCE, 4000));
    // 빠르지만 되풀이가 아니다.
    assert!(!is_context_echo("테스트 코드를 고쳐 줘", SENTENCE, 300));
    // 문맥의 가운데를 되풀이한 것은 끝이 아니다.
    assert!(!is_context_echo("리액트 훅을", SENTENCE, 100));
    // 문맥이 없으면 되풀이가 아니다.
    assert!(!is_context_echo(SENTENCE, "", 10));
    assert!(!is_context_echo("", SENTENCE, 10));
}

#[test]
fn the_comparison_ignores_spacing_punctuation_and_case() {
    assert!(is_context_echo("테스트코드를 추가해줘.", SENTENCE, 300));
    assert!(is_context_echo("use effect", "그 다음 Use Effect", 100));
}

#[test]
fn latin_letters_count_as_a_third_of_a_unit() {
    // "useEffect" 9글자 = 3단위. 0.25초면 초당 12단위로 말할 수 있는 빠르기라 지우지 않는다.
    assert!(!is_context_echo("useEffect", "그리고 useEffect", 250));
    assert!(is_context_echo("useEffect", "그리고 useEffect", 150));
}

/// D-65: 맥락 용어의 수는 이은 목록에 남은 맥락 용어 수다. 맥락 용어끼리 겹친 것은 세지 않고, 맥락 용어와 겹친 사전
/// 용어는 사전 쪽에서 빠진다.
#[test]
fn the_context_term_count_is_what_leads_the_joined_list() {
    let terms = ContextTerms::default();
    let dictionary = ["React".to_owned(), "Tauri".to_owned()];
    assert_eq!(terms.ahead_of(&dictionary), (dictionary.to_vec(), 0));

    terms.set(["Kim", "kim", "react", "PR"].map(String::from).to_vec());
    let (joined, count) = terms.ahead_of(&dictionary);
    assert_eq!(joined, ["Kim", "react", "PR", "Tauri"]);
    assert_eq!(count, 3);
}

fn chunk(start_ms: u64, end_ms: u64, weak: Option<WeakChunk>) -> AudioChunk {
    AudioChunk {
        pcm: vec![0.0_f32; ((end_ms - start_ms) * 16) as usize].into(),
        start_ms,
        end_ms,
        weak,
    }
}

/// 진단 기록의 가짜 첫 조각(0–810 ms, 가장 큰 RMS -90.5 dB, 최대 확률 0.42).
fn stream_start_transient() -> WeakChunk {
    WeakChunk {
        peak_rms_dbfs: -90.5,
    }
}

async fn transcribe(stt: &Arc<FakeStt>, chunks: Vec<AudioChunk>) -> Transcript {
    let transcriber =
        StreamingTranscriber::start(chain(stt), SttSettings::default(), CancelToken::new());
    for c in chunks {
        transcriber.push(c);
    }
    transcriber.finish().await
}

#[tokio::test]
async fn a_weak_chunk_is_not_sent_to_stt_and_is_counted() {
    let stt = FakeStt::new("local", vec![Step::ok(SENTENCE, 0)]);
    let transcript = transcribe(
        &stt,
        vec![
            chunk(0, 810, Some(stream_start_transient())),
            chunk(1200, 4000, None),
        ],
    )
    .await;

    assert_eq!(stt.calls(), 1, "only the speech chunk reaches stt");
    assert_eq!(transcript.text.expose(), SENTENCE);
    // 받아쓴 조각만 `chunks` 에 있고, 첫 조각의 문맥은 비어 있다(약한 조각은 문맥을 만들지 않는다).
    assert_eq!(transcript.chunks.len(), 1);
    assert_eq!(transcript.chunks[0].start_ms, 1200);
    assert!(transcript.chunks[0].context_prompt.is_none());
    assert_eq!(
        transcript.weak_chunks,
        vec![WeakChunkTrace {
            start_ms: 0,
            end_ms: 810,
            weak: stream_start_transient(),
        }]
    );
}

#[tokio::test]
async fn a_recording_of_only_weak_chunks_ends_empty_like_silence() {
    let stt = FakeStt::new("local", vec![Step::ok(SENTENCE, 0)]);
    let transcript = transcribe(&stt, vec![chunk(0, 810, Some(stream_start_transient()))]).await;

    assert_eq!(stt.calls(), 0);
    assert_eq!(transcript.status, TranscriptStatus::Complete);
    assert_eq!(transcript.text.expose(), "");
    assert!(transcript.chunks.is_empty());
    assert_eq!(transcript.weak_chunks.len(), 1);
}

#[tokio::test]
async fn failed_attempt_chunk_numbers_skip_weak_chunks() {
    let stt = FakeStt::new(
        "local",
        vec![
            Step::ok("앞", 0),
            Step::err(ProviderError::unavailable("down"), 0),
        ],
    );
    let transcript = transcribe(
        &stt,
        vec![
            chunk(0, 810, Some(stream_start_transient())),
            chunk(1000, 2000, None),
            chunk(2000, 2600, Some(stream_start_transient())),
            chunk(3000, 4000, None),
        ],
    )
    .await;

    // 번호는 `chunks_json` 의 순서(받아쓴 조각)다: 둘째로 STT 에 간 조각이 1번이다.
    assert_eq!(transcript.failed_attempts.len(), 1);
    assert_eq!(transcript.failed_attempts[0].chunk, 1);
    assert_eq!(transcript.weak_chunks.len(), 2);
}
