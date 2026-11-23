//! 플레이그라운드 STT 와 받아쓰기가 겹칠 때 받아쓰기가 이기게 하는 자리(D-69 「입력」).
//!
//! 엔진 워커는 하나다. 플레이그라운드 STT 가 도는 중에 녹음이 시작되면 녹음 시작(`SttSource::chain`)이
//! [`PlaygroundSlot::dictation_started`] 로 지금 실행의 토큰을 울린다. 울린 실행은 남은 조각을 보내지 않고
//! (`cancelled`), 보내던 조각은 엔진 취소로 멈춘다 — 받아쓰기의 조각이 그 뒤에 줄을 서지 않는다.
//!
//! 「받아쓰기 중인가」와 「실행 등록」은 이 자리의 잠금 하나 아래에서 맞춘다. 녹음 시작은 토큰을 울리면서 같은 잠금 안에서
//! [`DictationHold`] 를 잡고, 녹음이 이 기기 STT 를 쥔 동안(체인의 이 기기 칸이 살아 있는 동안) 놓지 않는다.
//! [`PlaygroundSlot::begin`] 은 같은 잠금 안에서 보유가 있으면 등록하지 않는다. 그래서 어느 순서로 겹쳐도 둘 중 하나다:
//! 등록이 먼저면 녹음 시작이 토큰을 울리고, 녹음 시작이 먼저면 등록이 거부된다.

use std::sync::{Arc, Mutex, PoisonError};

use talkloft_core::CancelToken;

#[derive(Default)]
pub struct PlaygroundSlot {
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    next: u64,
    running: Option<(u64, CancelToken)>,
    /// 이 기기 STT 를 쥔 녹음 수.
    dictations: usize,
}

/// 시작한 실행 하나. [`PlaygroundSlot::finish`] 로 돌려준다.
pub struct PlaygroundTurn {
    /// 엔진을 쓰지 않는 실행(텍스트, 사전 치환부터)은 등록하지 않는다 — 받아쓰기가 멈추지 않는다.
    id: Option<u64>,
    token: CancelToken,
}

impl PlaygroundTurn {
    pub fn token(&self) -> CancelToken {
        self.token.clone()
    }
}

/// 녹음 하나가 이 기기 STT 를 쥐고 있다. 버리면 놓는다.
pub struct DictationHold(Arc<Mutex<State>>);

impl Drop for DictationHold {
    fn drop(&mut self) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.dictations = state.dictations.saturating_sub(1);
    }
}

impl PlaygroundSlot {
    /// 실행 하나를 시작한다. `engine` 이면(STT 부터) 녹음이 이 기기 STT 를 쥐고 있을 때 `None` 이고, 등록한 뒤에 시작한
    /// 녹음이 토큰을 울린다. 앞 실행이 남아 있으면 그것을 멈춘다(화면은 한 번에 하나만 돌린다).
    pub fn begin(&self, engine: bool) -> Option<PlaygroundTurn> {
        let token = CancelToken::new();
        if !engine {
            return Some(PlaygroundTurn { id: None, token });
        }
        let mut state = self.lock();
        if state.dictations > 0 {
            return None;
        }
        if let Some((_, previous)) = state.running.take() {
            previous.cancel();
        }
        state.next += 1;
        let id = state.next;
        state.running = Some((id, token.clone()));
        Some(PlaygroundTurn {
            id: Some(id),
            token,
        })
    }

    /// 실행이 끝났다. 그 사이 다른 실행이 시작했으면 그것은 두고 간다.
    pub fn finish(&self, turn: &PlaygroundTurn) {
        let mut state = self.lock();
        if turn.id.is_some() && state.running.as_ref().map(|(id, _)| *id) == turn.id {
            state.running = None;
        }
    }

    /// 녹음이 시작됐다. 도는 플레이그라운드 실행이 있으면 멈추고, 녹음이 이 기기 STT 를 쥔 동안 들고 있을 보유를 준다.
    /// 둘은 한 잠금 안에서 한다.
    pub fn dictation_started(&self) -> (DictationHold, bool) {
        let mut state = self.lock();
        state.dictations += 1;
        let cancelled = match state.running.take() {
            Some((_, token)) => {
                token.cancel();
                true
            }
            None => false,
        };
        (DictationHold(Arc::clone(&self.state)), cancelled)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictation_cancels_the_running_playground_run() {
        let slot = PlaygroundSlot::default();
        assert!(!slot.dictation_started().1);
        let turn = slot.begin(true).unwrap();
        assert!(!turn.token().is_cancelled());
        let (_hold, cancelled) = slot.dictation_started();
        assert!(cancelled);
        assert!(turn.token().is_cancelled());
        // 한 번 멈춘 실행은 다시 세지 않는다.
        assert!(!slot.dictation_started().1);
    }

    #[test]
    fn a_finished_run_is_not_cancelled_by_later_dictation() {
        let slot = PlaygroundSlot::default();
        let turn = slot.begin(true).unwrap();
        slot.finish(&turn);
        assert!(!slot.dictation_started().1);
        assert!(!turn.token().is_cancelled());
    }

    #[test]
    fn a_new_run_stops_the_previous_one_and_survives_its_finish() {
        let slot = PlaygroundSlot::default();
        let first = slot.begin(true).unwrap();
        let second = slot.begin(true).unwrap();
        assert!(first.token().is_cancelled());
        slot.finish(&first);
        assert!(slot.dictation_started().1);
        assert!(second.token().is_cancelled());
    }

    /// 녹음 시작이 먼저면(보유를 잡은 뒤, 체인을 다 만들기 전이라도) 플레이그라운드는 등록하지 못한다. 보유를 놓으면
    /// 다시 된다(F1 「녹음 시작이 먼저」 순서).
    #[test]
    fn a_run_is_refused_while_dictation_holds_the_engine() {
        let slot = PlaygroundSlot::default();
        let (hold, _) = slot.dictation_started();
        assert!(slot.begin(true).is_none());
        let (second, _) = slot.dictation_started();
        drop(hold);
        assert!(slot.begin(true).is_none(), "아직 녹음 하나가 쥐고 있다");
        drop(second);
        assert!(slot.begin(true).is_some());
    }

    /// 엔진을 쓰지 않는 실행은 받아쓰기와 부딪히지 않는다: 녹음 중에도 돌고, 녹음 시작이 멈추지 않는다.
    #[test]
    fn a_run_without_the_engine_ignores_dictation() {
        let slot = PlaygroundSlot::default();
        let (_hold, _) = slot.dictation_started();
        let turn = slot.begin(false).expect("텍스트 실행은 돈다");
        let (_again, cancelled) = slot.dictation_started();
        assert!(!cancelled);
        assert!(!turn.token().is_cancelled());
        slot.finish(&turn);
    }
}
