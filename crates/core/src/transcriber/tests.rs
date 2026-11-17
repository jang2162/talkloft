use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::chain::ChainEntry;
use crate::fakes::{FakeAudio, FakeStt, Step};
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
