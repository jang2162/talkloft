//! 데스크톱에서 동기화를 언제 돌릴지(D-71 「언제 도는가」): 이 기기에서 설정이 바뀌면 5초 뒤 한 번(그사이 또 바뀌면
//! 다시 5초), 앱 시작 때, 설정 창을 열 때, 「지금 동기화」를 누를 때, 그리고 연결한 동안 15분마다. 이 밖의 때에는 서버에
//! 묻지 않는다(구현 안내 규칙 11).
//!
//! 시각을 받아 답만 하는 상태 기계다. 타이머 루프와 실제 동기화([`talkloft_host::Host::sync_now`])는 앱 셸이 돌린다.
//! 연결했는지·올릴 것이 있는지는 부르는 쪽이 설정 DB 로 본다 — 이것은 네트워크를 모른다.

use std::time::{Duration, Instant};

/// 설정이 바뀐 뒤 기다리는 시간. 그사이 또 바뀌면 다시 센다.
pub const SYNC_DEBOUNCE: Duration = Duration::from_secs(5);
/// 연결한 동안 이 간격마다 한 번(다른 기기의 변경은 늦어도 이만큼 뒤에 온다).
pub const SYNC_PERIOD: Duration = Duration::from_secs(15 * 60);

/// 왜 지금 도는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTrigger {
    /// 앱 시작, 설정 창 열기, 「지금 동기화」. 바로 돈다.
    Now,
    /// 이 기기에서 설정이 바뀐 뒤 5초. 올릴 것이 없으면 부르는 쪽이 건너뛴다.
    Changed,
    /// 15분마다.
    Periodic,
}

#[derive(Debug, Clone)]
pub struct SyncSchedule {
    now_requested: bool,
    changed_until: Option<Instant>,
    next_periodic: Instant,
}

impl SyncSchedule {
    /// 앱 시작 때 한 번 돌도록 만든다.
    pub fn start(now: Instant) -> Self {
        Self {
            now_requested: true,
            changed_until: None,
            next_periodic: now + SYNC_PERIOD,
        }
    }

    /// 설정 창을 열었다, 「지금 동기화」를 눌렀다.
    pub fn request_now(&mut self) {
        self.now_requested = true;
    }

    /// 이 기기에서 설정이 바뀌었다(쓰기 경로·다른 프로세스가 쓴 변경). 5초를 다시 센다.
    pub fn changed(&mut self, now: Instant) {
        self.changed_until = Some(now + SYNC_DEBOUNCE);
    }

    /// 지금 돌 때인가. 돌 때면 그 까닭을 돌려주고 그 때를 지운다 — 같은 때에 두 번 돌지 않는다. 바로 도는 것이 먼저다.
    pub fn due(&mut self, now: Instant) -> Option<SyncTrigger> {
        if std::mem::take(&mut self.now_requested) {
            self.ran(now);
            return Some(SyncTrigger::Now);
        }
        if self.changed_until.is_some_and(|at| now >= at) {
            self.changed_until = None;
            return Some(SyncTrigger::Changed);
        }
        if now >= self.next_periodic {
            self.next_periodic = now + SYNC_PERIOD;
            return Some(SyncTrigger::Periodic);
        }
        None
    }

    /// 한 번 돌았다. 바로 돈 것은 기다리던 5초와 15분을 다시 센다(방금 받고 올렸다).
    fn ran(&mut self, now: Instant) {
        self.changed_until = None;
        self.next_periodic = now + SYNC_PERIOD;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_once_at_start_then_waits_for_a_reason() {
        let t0 = Instant::now();
        let mut s = SyncSchedule::start(t0);
        assert_eq!(s.due(t0), Some(SyncTrigger::Now));
        assert_eq!(s.due(t0), None);
        assert_eq!(s.due(t0 + Duration::from_secs(60)), None);
    }

    #[test]
    fn a_change_waits_five_seconds_and_another_change_restarts_the_wait() {
        let t0 = Instant::now();
        let mut s = SyncSchedule::start(t0);
        s.due(t0);
        s.changed(t0);
        assert_eq!(s.due(t0 + Duration::from_secs(4)), None);
        s.changed(t0 + Duration::from_secs(4));
        assert_eq!(s.due(t0 + Duration::from_secs(8)), None);
        assert_eq!(
            s.due(t0 + Duration::from_secs(9)),
            Some(SyncTrigger::Changed)
        );
        assert_eq!(s.due(t0 + Duration::from_secs(10)), None);
    }

    #[test]
    fn every_fifteen_minutes_and_a_manual_run_resets_the_clock() {
        let t0 = Instant::now();
        let mut s = SyncSchedule::start(t0);
        s.due(t0);
        let fifteen = SYNC_PERIOD;
        assert_eq!(s.due(t0 + fifteen - Duration::from_secs(1)), None);
        assert_eq!(s.due(t0 + fifteen), Some(SyncTrigger::Periodic));
        assert_eq!(s.due(t0 + fifteen + Duration::from_secs(1)), None);

        // 설정 창을 열면 바로 돌고, 기다리던 변경과 15분을 다시 센다.
        let t1 = t0 + fifteen + Duration::from_secs(60);
        s.changed(t1);
        s.request_now();
        assert_eq!(s.due(t1), Some(SyncTrigger::Now));
        assert_eq!(s.due(t1 + SYNC_DEBOUNCE), None);
        assert_eq!(s.due(t1 + fifteen - Duration::from_secs(1)), None);
        assert_eq!(s.due(t1 + fifteen), Some(SyncTrigger::Periodic));
    }
}
