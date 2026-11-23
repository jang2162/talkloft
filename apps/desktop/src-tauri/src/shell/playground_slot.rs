//! 플레이그라운드 STT 와 받아쓰기가 겹칠 때 받아쓰기가 이기게 하는 자리(D-69 「입력」).
//!
//! 엔진 워커는 하나다. 플레이그라운드 STT 가 도는 중에 녹음이 시작되면 녹음 시작(`SttSource::chain`)이
//! [`PlaygroundSlot::dictation_started`] 로 지금 실행의 토큰을 울린다. 울린 실행은 남은 조각을 보내지 않고
//! (`cancelled`), 보내던 조각은 엔진 취소로 멈춘다 — 받아쓰기의 조각이 그 뒤에 줄을 서지 않는다.

use std::sync::{Mutex, PoisonError};

use talkloft_core::CancelToken;

#[derive(Default)]
pub struct PlaygroundSlot {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next: u64,
    running: Option<(u64, CancelToken)>,
}

/// 시작한 실행 하나. [`PlaygroundSlot::finish`] 로 돌려준다.
pub struct PlaygroundTurn {
    id: u64,
    token: CancelToken,
}

impl PlaygroundTurn {
    pub fn token(&self) -> CancelToken {
        self.token.clone()
    }
}

impl PlaygroundSlot {
    /// 실행 하나를 시작한다. 앞 실행이 남아 있으면 그것을 멈춘다(화면은 한 번에 하나만 돌린다).
    pub fn begin(&self) -> PlaygroundTurn {
        let mut state = self.lock();
        if let Some((_, previous)) = state.running.take() {
            previous.cancel();
        }
        state.next += 1;
        let turn = PlaygroundTurn {
            id: state.next,
            token: CancelToken::new(),
        };
        state.running = Some((turn.id, turn.token.clone()));
        turn
    }

    /// 실행이 끝났다. 그 사이 다른 실행이 시작했으면 그것은 두고 간다.
    pub fn finish(&self, turn: &PlaygroundTurn) {
        let mut state = self.lock();
        if state.running.as_ref().is_some_and(|(id, _)| *id == turn.id) {
            state.running = None;
        }
    }

    /// 녹음이 시작됐다. 도는 플레이그라운드 실행이 있으면 멈추고 `true`.
    pub fn dictation_started(&self) -> bool {
        match self.lock().running.take() {
            Some((_, token)) => {
                token.cancel();
                true
            }
            None => false,
        }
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
        assert!(!slot.dictation_started());
        let turn = slot.begin();
        assert!(!turn.token().is_cancelled());
        assert!(slot.dictation_started());
        assert!(turn.token().is_cancelled());
        // 한 번 멈춘 실행은 다시 세지 않는다.
        assert!(!slot.dictation_started());
    }

    #[test]
    fn a_finished_run_is_not_cancelled_by_later_dictation() {
        let slot = PlaygroundSlot::default();
        let turn = slot.begin();
        slot.finish(&turn);
        assert!(!slot.dictation_started());
        assert!(!turn.token().is_cancelled());
    }

    #[test]
    fn a_new_run_stops_the_previous_one_and_survives_its_finish() {
        let slot = PlaygroundSlot::default();
        let first = slot.begin();
        let second = slot.begin();
        assert!(first.token().is_cancelled());
        slot.finish(&first);
        assert!(slot.dictation_started());
        assert!(second.token().is_cancelled());
    }
}
