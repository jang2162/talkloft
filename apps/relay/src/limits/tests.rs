use super::*;

fn who(account: &str, device: &str) -> Caller {
    Caller {
        account: account.into(),
        device: device.into(),
    }
}

fn budget(used: u64, limit: u64) -> Option<Budget> {
    Some(Budget { used, limit })
}

fn audio(used: u64, limit: u64) -> Allowance {
    Allowance {
        audio_ms: budget(used, limit),
        ..Allowance::default()
    }
}

fn tokens(used: u64, limit: u64) -> Allowance {
    Allowance {
        tokens: budget(used, limit),
        ..Allowance::default()
    }
}

#[test]
fn nothing_is_refused_without_a_limit() {
    let gate = Gate::default();
    let me = who("A", "D");
    let none = Allowance::default();
    let held: Vec<Slot> = (0..100)
        .flat_map(|_| {
            [
                gate.session(&me, &none, true).unwrap(),
                gate.gateway(&me, &none, Wants::Audio).unwrap(),
                gate.gateway(&me, &none, Wants::Tokens(u64::MAX)).unwrap(),
            ]
        })
        .collect();
    drop(held);
    assert!(lock(&gate.busy).is_empty());
}

#[test]
fn a_session_opens_until_the_month_is_used_up() {
    let gate = Gate::default();
    let me = who("A", "D");
    assert!(gate.session(&me, &audio(99, 100), true).is_ok());
    assert!(gate.session(&me, &audio(100, 100), true).is_err());
    assert!(gate.session(&me, &audio(0, 0), true).is_err());
    assert!(gate.session(&me, &tokens(100, 100), true).is_err());
    // 정리하지 않는 발화는 토큰을 쓰지 않는다.
    assert!(gate.session(&me, &tokens(100, 100), false).is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_gateway_utterance_goes_on_past_the_limit_for_a_while() {
    let gate = Gate::default();
    let me = who("A", "D");
    let try_audio = |who: &Caller, used| gate.gateway(who, &audio(used, 100), Wants::Audio);
    assert!(try_audio(&me, 100).is_err());
    assert!(try_audio(&me, 99).is_ok());
    assert!(try_audio(&me, 100).is_ok());
    // 다른 기기의 발화가 아니다.
    assert!(try_audio(&who("A", "E"), 100).is_err());
    assert!(try_audio(&me, 99 + MAX_OVER_AUDIO_MS).is_ok());
    assert!(try_audio(&me, 100 + MAX_OVER_AUDIO_MS).is_err());
    tokio::time::advance(SAME_UTTERANCE).await;
    assert!(try_audio(&me, 100).is_err());
}

/// 요청 하나나 겹친 요청들이 한도를 크게 넘기지 못한다.
#[tokio::test]
async fn cleanup_requests_are_bounded_by_what_they_ask_for() {
    let gate = Gate::default();
    let me = who("A", "D");
    let ask = |used, n| gate.gateway(&me, &tokens(used, 1_000), Wants::Tokens(n));
    assert!(ask(0, 1_000 + MAX_OVER_TOKENS + 1).is_err());
    let held = ask(0, MAX_OVER_TOKENS).unwrap();
    // 답을 기다리는 요청의 몫도 센다.
    assert!(ask(0, 1_001).is_err());
    drop(held);
    assert!(ask(0, 1_001).is_ok());
}

#[test]
fn concurrent_work_is_counted_by_account() {
    let gate = Gate::default();
    let two = Allowance {
        concurrent: Some(2),
        ..Allowance::default()
    };
    let first = gate.session(&who("A", "D"), &two, true).unwrap();
    let _second = gate.gateway(&who("A", "E"), &two, Wants::Audio).unwrap();
    assert!(gate.session(&who("A", "F"), &two, true).is_err());
    assert!(gate.session(&who("B", "D"), &two, true).is_ok());
    drop(first);
    assert!(gate.session(&who("A", "F"), &two, true).is_ok());
}
