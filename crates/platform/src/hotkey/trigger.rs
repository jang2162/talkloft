//! 녹음 단축키 동작 방식 네 가지의 상태 기계(hotkeys-profiles.md 「녹음 단축키 동작 방식」).
//!
//! 시각은 부르는 쪽이 넘긴다. OS 이벤트 없이 누름·뗌 순서와 시각 경계를 시험하기 위해서다.

use std::time::{Duration, Instant};

use talkloft_config::HotkeyMode;

/// 같은 단축키가 이 안에 다시 눌리면 무시한다(키 떨림 방지, `double_tap` 제외).
pub const DEBOUNCE: Duration = Duration::from_millis(500);
/// `hybrid`에서 이만큼 이상 누르고 있었으면 뗄 때 녹음을 끝낸다. 짧으면 핸즈프리로 계속한다.
pub const HYBRID_HOLD: Duration = Duration::from_millis(500);
/// `double_tap`에서 두 탭(뗌과 뗌) 사이가 이 안이면 시작·종료한다. 경계값은 두 번 탭으로 친다.
pub const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEdge {
    Pressed,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerCommand {
    Start,
    /// `held`: 누른 채 녹음하다 키를 떼서 끝났다(`push_to_talk`, `hybrid` 길게). 다시 눌러 끝냈거나(`toggle`,
    /// `hybrid` 짧게) 두 번 탭으로 끝냈으면(`double_tap`) `false`.
    Stop {
        held: bool,
    },
}

/// 녹음 단축키 하나의 상태.
#[derive(Debug, Clone)]
pub struct RecordTrigger {
    mode: HotkeyMode,
    recording: bool,
    /// 받아들인 마지막 누름. 떨림 판정의 기준이다.
    last_press: Option<Instant>,
    /// 지금 누르고 있는 누름이 녹음을 시작한 시각(`hybrid`·`push_to_talk`).
    held_since: Option<Instant>,
    /// 무시한 누름이나 종료에 쓴 누름의 뗌을 삼킨다.
    swallow_release: bool,
    /// `double_tap`의 앞 탭(뗌) 시각.
    last_tap: Option<Instant>,
}

impl RecordTrigger {
    pub fn new(mode: HotkeyMode) -> Self {
        Self {
            mode,
            recording: false,
            last_press: None,
            held_since: None,
            swallow_release: false,
            last_tap: None,
        }
    }

    pub fn mode(&self) -> HotkeyMode {
        self.mode
    }

    /// 누름·뗌 하나를 받아 녹음을 시작·종료할지 돌려준다.
    pub fn on_edge(&mut self, edge: KeyEdge, at: Instant) -> Option<TriggerCommand> {
        if self.mode == HotkeyMode::DoubleTap {
            return self.on_double_tap_edge(edge, at);
        }
        match edge {
            KeyEdge::Pressed => {
                if self
                    .last_press
                    .is_some_and(|last| at.saturating_duration_since(last) < DEBOUNCE)
                {
                    self.swallow_release = true;
                    return None;
                }
                self.last_press = Some(at);
                self.swallow_release = false;
                self.on_press(at)
            }
            KeyEdge::Released => {
                if std::mem::take(&mut self.swallow_release) {
                    return None;
                }
                self.on_release(at)
            }
        }
    }

    fn on_press(&mut self, at: Instant) -> Option<TriggerCommand> {
        match (self.mode, self.recording) {
            (HotkeyMode::Hybrid | HotkeyMode::Toggle, true) => {
                // 핸즈프리·토글 녹음을 끝낸 누름이다. 그 뗌은 아무 일도 하지 않는다.
                self.recording = false;
                self.held_since = None;
                self.swallow_release = true;
                Some(TriggerCommand::Stop { held: false })
            }
            (_, true) => None,
            (HotkeyMode::Toggle, false) => {
                self.recording = true;
                Some(TriggerCommand::Start)
            }
            (_, false) => {
                self.recording = true;
                self.held_since = Some(at);
                Some(TriggerCommand::Start)
            }
        }
    }

    fn on_release(&mut self, at: Instant) -> Option<TriggerCommand> {
        let since = self.held_since.take()?;
        if !self.recording {
            return None;
        }
        let stop = match self.mode {
            HotkeyMode::PushToTalk => true,
            HotkeyMode::Hybrid => at.saturating_duration_since(since) >= HYBRID_HOLD,
            HotkeyMode::Toggle | HotkeyMode::DoubleTap => false,
        };
        if stop {
            self.recording = false;
            Some(TriggerCommand::Stop { held: true })
        } else {
            None
        }
    }

    fn on_double_tap_edge(&mut self, edge: KeyEdge, at: Instant) -> Option<TriggerCommand> {
        if edge == KeyEdge::Pressed {
            return None;
        }
        match self.last_tap.take() {
            Some(previous) if at.saturating_duration_since(previous) <= DOUBLE_TAP_WINDOW => {
                self.recording = !self.recording;
                Some(if self.recording {
                    TriggerCommand::Start
                } else {
                    TriggerCommand::Stop { held: false }
                })
            }
            _ => {
                self.last_tap = Some(at);
                None
            }
        }
    }

    /// 이 단축키가 시작한 녹음이 아직 진행 중이라고 보는가.
    pub fn is_recording(&self) -> bool {
        self.recording
    }

    /// 마지막 누름을 떨림과 탭의 기준에서 뺀다. 녹음 중인지는 그대로다.
    pub fn forget_press(&mut self) {
        self.last_press = None;
        self.last_tap = None;
    }

    /// 녹음이 바깥(취소, 다른 단축키, 처리 실패)에서 끝났다. 다음 누름은 새 녹음으로 본다.
    pub fn recording_ended(&mut self) {
        self.recording = false;
        self.held_since = None;
        self.last_tap = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyEdge::{Pressed, Released};
    use TriggerCommand::Start;

    /// 누른 채 녹음하다 떼서 끝남.
    const HELD: TriggerCommand = TriggerCommand::Stop { held: true };
    /// 다시 눌러(또는 두 번 탭으로) 끝남.
    const TAPPED: TriggerCommand = TriggerCommand::Stop { held: false };

    /// 기준 시각에서 `ms` 뒤.
    struct Clock(Instant);

    impl Clock {
        fn new() -> Self {
            Self(Instant::now())
        }
        fn at(&self, ms: u64) -> Instant {
            self.0 + Duration::from_millis(ms)
        }
    }

    fn run(mode: HotkeyMode, edges: &[(KeyEdge, u64)]) -> Vec<Option<TriggerCommand>> {
        let clock = Clock::new();
        let mut trigger = RecordTrigger::new(mode);
        edges
            .iter()
            .map(|&(edge, ms)| trigger.on_edge(edge, clock.at(ms)))
            .collect()
    }

    #[test]
    fn hybrid_long_press_records_while_held() {
        let out = run(HotkeyMode::Hybrid, &[(Pressed, 0), (Released, 2000)]);
        assert_eq!(out, [Some(Start), Some(HELD)]);
    }

    #[test]
    fn hybrid_short_press_goes_hands_free_until_next_tap() {
        let out = run(
            HotkeyMode::Hybrid,
            &[
                (Pressed, 0),
                (Released, 200),
                (Pressed, 3000),
                (Released, 3100),
            ],
        );
        assert_eq!(out, [Some(Start), None, Some(TAPPED), None]);
    }

    #[test]
    fn hybrid_hold_boundary_is_half_a_second() {
        let just_under = run(HotkeyMode::Hybrid, &[(Pressed, 0), (Released, 499)]);
        assert_eq!(just_under, [Some(Start), None], "499ms는 짧은 탭");
        let at_boundary = run(HotkeyMode::Hybrid, &[(Pressed, 0), (Released, 500)]);
        assert_eq!(
            at_boundary,
            [Some(Start), Some(HELD)],
            "500ms부터 누르는 동안 녹음"
        );
    }

    #[test]
    fn hybrid_hands_free_stop_ignores_the_long_release_after_it() {
        // 핸즈프리 중에 길게 눌러 끝내도, 뗌이 새 녹음이나 두 번째 종료를 만들지 않는다.
        let out = run(
            HotkeyMode::Hybrid,
            &[
                (Pressed, 0),
                (Released, 100),
                (Pressed, 5000),
                (Released, 7000),
            ],
        );
        assert_eq!(out, [Some(Start), None, Some(TAPPED), None]);
    }

    #[test]
    fn push_to_talk_starts_on_press_and_stops_on_release() {
        let out = run(HotkeyMode::PushToTalk, &[(Pressed, 0), (Released, 100)]);
        assert_eq!(out, [Some(Start), Some(HELD)]);
    }

    #[test]
    fn toggle_flips_on_press_and_ignores_release() {
        let out = run(
            HotkeyMode::Toggle,
            &[
                (Pressed, 0),
                (Released, 100),
                (Pressed, 2000),
                (Released, 2100),
            ],
        );
        assert_eq!(out, [Some(Start), None, Some(TAPPED), None]);
    }

    #[test]
    fn double_tap_starts_and_stops_on_second_release() {
        let out = run(
            HotkeyMode::DoubleTap,
            &[
                (Pressed, 0),
                (Released, 80),
                (Pressed, 300),
                (Released, 380),
                (Pressed, 5000),
                (Released, 5080),
                (Pressed, 5300),
                (Released, 5380),
            ],
        );
        assert_eq!(
            out,
            [
                None,
                None,
                None,
                Some(Start),
                None,
                None,
                None,
                Some(TAPPED)
            ]
        );
    }

    #[test]
    fn double_tap_window_boundary_is_seven_tenths_of_a_second() {
        let inside = run(
            HotkeyMode::DoubleTap,
            &[
                (Pressed, 0),
                (Released, 100),
                (Pressed, 700),
                (Released, 800),
            ],
        );
        assert_eq!(inside[3], Some(Start), "뗌 사이 700ms는 두 번 탭");
        let outside = run(
            HotkeyMode::DoubleTap,
            &[
                (Pressed, 0),
                (Released, 100),
                (Pressed, 701),
                (Released, 801),
            ],
        );
        assert_eq!(outside[3], None, "뗌 사이 701ms는 따로 친 한 번 탭");
    }

    #[test]
    fn double_tap_third_tap_does_not_chain_from_the_pair() {
        // 두 번 탭으로 시작한 뒤 곧바로 친 한 번 탭은 종료가 아니다. 새 쌍을 기다린다.
        let out = run(
            HotkeyMode::DoubleTap,
            &[
                (Pressed, 0),
                (Released, 50),
                (Pressed, 100),
                (Released, 150),
                (Pressed, 200),
                (Released, 250),
            ],
        );
        assert_eq!(out, [None, None, None, Some(Start), None, None]);
    }

    #[test]
    fn double_tap_is_not_debounced() {
        // 두 번 탭은 0.5초 안에 다시 누르는 것이 정상 동작이다.
        let out = run(
            HotkeyMode::DoubleTap,
            &[(Pressed, 0), (Released, 30), (Pressed, 60), (Released, 90)],
        );
        assert_eq!(out[3], Some(Start));
    }

    #[test]
    fn repress_within_half_a_second_is_ignored_with_its_release() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
        ] {
            let out = run(
                mode,
                &[
                    (Pressed, 0),
                    (Released, 50),
                    (Pressed, 499),
                    (Released, 2000),
                ],
            );
            // 두 번째 누름은 떨림이다. 뒤따르는 뗌도 그 누름의 것이라 녹음을 끝내지 않는다.
            assert_eq!(out[2], None, "{mode:?}: 499ms 안의 재누름");
            assert_eq!(out[3], None, "{mode:?}: 무시한 누름의 뗌");
        }
    }

    #[test]
    fn repress_at_half_a_second_counts() {
        let out = run(HotkeyMode::Toggle, &[(Pressed, 0), (Pressed, 500)]);
        assert_eq!(out, [Some(Start), Some(TAPPED)]);
    }

    #[test]
    fn recording_ended_elsewhere_resets_the_trigger() {
        let clock = Clock::new();
        let mut toggle = RecordTrigger::new(HotkeyMode::Toggle);
        assert_eq!(toggle.on_edge(Pressed, clock.at(0)), Some(Start));
        assert!(toggle.is_recording());
        toggle.recording_ended();
        assert!(!toggle.is_recording());
        // 취소 뒤 다음 누름은 종료가 아니라 새 녹음이다.
        assert_eq!(toggle.on_edge(Pressed, clock.at(2000)), Some(Start));

        let mut ptt = RecordTrigger::new(HotkeyMode::PushToTalk);
        assert_eq!(ptt.on_edge(Pressed, clock.at(0)), Some(Start));
        ptt.recording_ended();
        // 누르고 있는 동안 취소됐으면 뗌은 아무것도 끝내지 않는다.
        assert_eq!(ptt.on_edge(Released, clock.at(800)), None);

        let mut hybrid = RecordTrigger::new(HotkeyMode::Hybrid);
        assert_eq!(hybrid.on_edge(Pressed, clock.at(0)), Some(Start));
        hybrid.recording_ended();
        assert_eq!(hybrid.on_edge(Released, clock.at(2000)), None);
    }

    #[test]
    fn release_without_press_does_nothing() {
        for mode in [
            HotkeyMode::Hybrid,
            HotkeyMode::PushToTalk,
            HotkeyMode::Toggle,
            HotkeyMode::DoubleTap,
        ] {
            assert_eq!(run(mode, &[(Released, 0)]), [None], "{mode:?}");
        }
    }
}
