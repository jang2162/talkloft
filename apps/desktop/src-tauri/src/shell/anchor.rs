//! 녹음 알약과 미리보기 패널이 함께 쓰는 자리의 기준(미리보기 에디터 설계 「뜨는 자리」).
//!
//! 알약이 녹음을 시작할 때 정한 기준을 발화 ID 로 적어 두고([`Anchors`]), 그 발화의 패널이 꺼내 같은 자리에 연다. 패널을
//! 열 때 캐럿과 마우스 화면을 다시 읽으면 그 사이 옮겨 간 곳에 떠 알약과 어긋난다.
//!
//! 좌표는 모두 [`Screen`] 의 단위(macOS 전역 포인트, Windows 물리 픽셀)다. 기준에는 캐럿 위치가 들어 있으므로 로그에
//! 남기지 않는다(구현 안내 규칙 3).

use std::collections::VecDeque;

use talkloft_platform::{Caret, Screen, place_near_caret};

/// 화면 아래 끝에서 띄울 거리(논리 픽셀).
const BOTTOM_MARGIN: f64 = 72.0;
/// 캐럿 아래(또는 위)로 띄울 거리(논리 픽셀).
const CARET_GAP: f64 = 8.0;

/// 창을 놓을 기준. `screen` 은 기준을 정할 때의 화면이다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// 캐럿 아래, 넘치면 위.
    Caret { caret: Caret, screen: Screen },
    /// 작업 영역의 아래쪽 가운데. 높이가 다른 창도 아래 끝이 같다.
    BottomCenter { screen: Screen },
}

impl Anchor {
    /// 캐럿 기준. 캐럿이 어느 화면에도 없으면 `None`.
    pub fn near(caret: Caret, screens: &[Screen]) -> Option<Self> {
        // 캐럿은 값을 내주지 않으므로, 든 화면은 화면마다 배치가 되는지로 찾는다.
        let holds =
            |screen: &&Screen| place_near_caret(&caret, &[**screen], 0.0, 0.0, 0.0).is_some();
        let screen = *screens.iter().find(holds)?;
        Some(Self::Caret { caret, screen })
    }

    fn screen(&self) -> &Screen {
        match self {
            Self::Caret { screen, .. } | Self::BottomCenter { screen } => screen,
        }
    }
}

/// `width`×`height`(논리 픽셀) 창의 왼쪽 위 모서리. 작업 영역 밖으로 나가지 않게 당기고, 창이 작업 영역보다 크면 왼쪽
/// 위를 맞춘다.
///
/// 기준 화면이 지금 화면 목록(`screens`)에 없으면 `None` 이다. 화면은 자리와 크기로 알아보고 작업 영역은 지금 것을
/// 쓴다 — Dock 이 그 사이 나타났으면 그 위에 놓는다.
pub fn place(anchor: &Anchor, screens: &[Screen], width: f64, height: f64) -> Option<(f64, f64)> {
    let then = anchor.screen();
    let screen = *screens
        .iter()
        .find(|now| now.bounds == then.bounds && now.scale == then.scale)?;
    match anchor {
        Anchor::Caret { caret, .. } => place_near_caret(caret, &[screen], width, height, CARET_GAP),
        Anchor::BottomCenter { .. } => Some(bottom_center(&screen, width, height)),
    }
}

fn bottom_center(screen: &Screen, width: f64, height: f64) -> (f64, f64) {
    let area = screen.work_area;
    let (width, height) = (width * screen.scale, height * screen.scale);
    let x = area.x + (area.width - width) / 2.0;
    let y = area.y + area.height - BOTTOM_MARGIN * screen.scale - height;
    (x.max(area.x).round(), y.max(area.y).round())
}

/// 발화마다의 기준. 패널을 열지 않는 발화의 것은 꺼내 가지 않으므로 최근 [`Anchors::MAX`] 개만 둔다.
#[derive(Debug, Default)]
pub struct Anchors {
    kept: VecDeque<(String, Anchor)>,
}

impl Anchors {
    const MAX: usize = 16;

    pub fn remember(&mut self, utterance_id: &str, anchor: Anchor) {
        self.kept.retain(|(id, _)| id != utterance_id);
        self.kept.push_back((utterance_id.to_owned(), anchor));
        if self.kept.len() > Self::MAX {
            self.kept.pop_front();
        }
    }

    pub fn take(&mut self, utterance_id: &str) -> Option<Anchor> {
        let at = self.kept.iter().position(|(id, _)| id == utterance_id)?;
        self.kept.remove(at).map(|(_, anchor)| anchor)
    }
}

/// 알약이 한 번 떠 있는 동안의 자리. 떠 있는 채 다음 녹음을 시작하면 알약은 옮겨 가지 않으므로, 그 발화도 이 기준을 쓴다.
#[derive(Debug, Default)]
pub struct Seat {
    anchor: Option<Anchor>,
    /// 기준이 정해지기 전에 온 발화.
    waiting: Vec<String>,
}

impl Seat {
    /// 이 자리에서 녹음하는 발화. 기준이 아직 없으면 정해질 때 적는다.
    pub fn recording(&mut self, utterance_id: &str, anchors: &mut Anchors) {
        match self.anchor {
            Some(anchor) => anchors.remember(utterance_id, anchor),
            None => self.waiting.push(utterance_id.to_owned()),
        }
    }

    /// 기준을 정했다.
    pub fn settle(&mut self, anchor: Anchor, anchors: &mut Anchors) {
        self.anchor = Some(anchor);
        for utterance_id in self.waiting.drain(..) {
            anchors.remember(&utterance_id, anchor);
        }
    }
}

#[cfg(test)]
mod tests {
    use talkloft_platform::ScreenRect;

    use super::*;

    const PILL: (f64, f64) = (440.0, 60.0);
    const PANEL: (f64, f64) = (560.0, 360.0);

    fn rect(x: f64, y: f64, width: f64, height: f64) -> ScreenRect {
        ScreenRect {
            x,
            y,
            width,
            height,
        }
    }

    fn screen(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Screen {
        Screen {
            bounds: rect(x, y, width, height),
            work_area: rect(x, y, width, height),
            scale,
        }
    }

    /// 1440×900 포인트, 위 25 는 메뉴 막대, 아래 70 은 Dock.
    fn laptop() -> Screen {
        Screen {
            work_area: rect(0.0, 25.0, 1440.0, 805.0),
            ..screen(0.0, 0.0, 1440.0, 900.0, 1.0)
        }
    }

    fn caret(x: f64, y: f64) -> Caret {
        Caret::new(rect(x, y, 0.0, 20.0)).unwrap()
    }

    fn at(anchor: Anchor, screens: &[Screen], size: (f64, f64)) -> (f64, f64) {
        place(&anchor, screens, size.0, size.1).expect("the screen is still there")
    }

    /// 창이 작업 영역 안에 통째로 든다.
    fn assert_inside(screen: &Screen, (x, y): (f64, f64), size: (f64, f64)) {
        let area = screen.work_area;
        let (right, bottom) = (x + size.0 * screen.scale, y + size.1 * screen.scale);
        assert!(
            x >= area.x
                && y >= area.y
                && right <= area.x + area.width
                && bottom <= area.y + area.height,
            "{x},{y} .. {right},{bottom} is outside {area:?}"
        );
    }

    #[test]
    fn bottom_anchor_lines_up_bottom_edge_and_center() {
        // 배율 1.5 는 Windows 의 물리 픽셀 화면이다.
        for screen in [laptop(), screen(0.0, 0.0, 2560.0, 1380.0, 1.5)] {
            let anchor = Anchor::BottomCenter { screen };
            let (pill_x, pill_y) = at(anchor, &[screen], PILL);
            let (panel_x, panel_y) = at(anchor, &[screen], PANEL);
            let k = screen.scale;
            assert_eq!(pill_y + PILL.1 * k, panel_y + PANEL.1 * k);
            assert_eq!(pill_x + PILL.0 * k / 2.0, panel_x + PANEL.0 * k / 2.0);
            let area = screen.work_area;
            assert_eq!(
                pill_y + PILL.1 * k,
                area.y + area.height - BOTTOM_MARGIN * k
            );
            assert_eq!(pill_x + PILL.0 * k / 2.0, area.x + area.width / 2.0);
        }
    }

    #[test]
    fn caret_anchor_goes_above_when_it_does_not_fit_below() {
        let screens = [laptop()];
        // 알약은 아래에 들어가지만 패널은 들어가지 않는 자리.
        let anchor = Anchor::near(caret(700.0, 600.0), &screens).unwrap();
        assert_eq!(at(anchor, &screens, PILL).1, 600.0 + 20.0 + CARET_GAP);
        assert_eq!(at(anchor, &screens, PANEL).1, 600.0 - CARET_GAP - PANEL.1);
        let high = Anchor::near(caret(700.0, 100.0), &screens).unwrap();
        assert_eq!(at(high, &screens, PANEL).1, 100.0 + 20.0 + CARET_GAP);
    }

    #[test]
    fn tall_panel_is_clamped_to_a_small_screen() {
        // 패널은 들어가지만 아래 여백까지는 들어가지 않는다.
        let low = screen(0.0, 0.0, 600.0, 400.0, 1.0);
        let bottom = Anchor::BottomCenter { screen: low };
        assert_eq!(at(bottom, &[low], PANEL), (20.0, 0.0));
        assert_inside(&low, at(bottom, &[low], PANEL), PANEL);
        let near = Anchor::near(caret(590.0, 200.0), &[low]).unwrap();
        assert_inside(&low, at(near, &[low], PANEL), PANEL);
        // 패널보다 작은 화면이면 왼쪽 위를 맞춘다.
        let tiny = screen(-320.0, -240.0, 320.0, 240.0, 1.0);
        for anchor in [
            Anchor::BottomCenter { screen: tiny },
            Anchor::near(caret(-100.0, -100.0), &[tiny]).unwrap(),
        ] {
            assert_eq!(at(anchor, &[tiny], PANEL), (-320.0, -240.0));
        }
    }

    #[test]
    fn anchor_on_a_removed_screen_is_none() {
        let right = screen(1440.0, 0.0, 1920.0, 1080.0, 1.0);
        let both = [laptop(), right];
        let near = Anchor::near(caret(2000.0, 300.0), &both).unwrap();
        for anchor in [near, Anchor::BottomCenter { screen: right }] {
            assert!(place(&anchor, &both, PANEL.0, PANEL.1).is_some());
            assert_eq!(place(&anchor, &[laptop()], PANEL.0, PANEL.1), None);
            // 같은 좌표를 다른 크기의 화면이 차지해도 기준 화면은 아니다.
            let other = screen(1440.0, 0.0, 2560.0, 1440.0, 1.0);
            assert_eq!(place(&anchor, &[laptop(), other], PANEL.0, PANEL.1), None);
        }
        // Dock 이 나타난 것은 같은 화면이고, 지금 작업 영역을 쓴다.
        let docked = Screen {
            work_area: rect(1440.0, 25.0, 1920.0, 900.0),
            ..right
        };
        let (_, y) = at(
            Anchor::BottomCenter { screen: right },
            &[laptop(), docked],
            PANEL,
        );
        assert_eq!(y, 925.0 - BOTTOM_MARGIN - PANEL.1);
        assert_eq!(Anchor::near(caret(9000.0, 300.0), &both), None);
    }

    #[test]
    fn second_monitor_offsets_are_kept() {
        // 왼쪽과 위의 화면은 원점이 음수다. 왼쪽은 배율 2 의 물리 픽셀이다.
        let left = screen(-2880.0, -200.0, 2880.0, 1800.0, 2.0);
        let above = screen(0.0, -1080.0, 1920.0, 1080.0, 1.0);
        let screens = [laptop(), left, above];
        let (x, y) = at(Anchor::BottomCenter { screen: left }, &screens, PILL);
        assert_eq!(x, -2880.0 + (2880.0 - PILL.0 * 2.0) / 2.0);
        assert_eq!(y, 1600.0 - (BOTTOM_MARGIN + PILL.1) * 2.0);
        for screen in [left, above] {
            let area = screen.bounds;
            let corners = [
                (area.x + 1.0, area.y + 1.0),
                (area.x + area.width - 1.0, area.y + area.height - 12.0),
            ];
            let near = corners.map(|(x, y)| Anchor::near(caret(x, y), &screens).unwrap());
            for anchor in near.into_iter().chain([Anchor::BottomCenter { screen }]) {
                assert_inside(&screen, at(anchor, &screens, PILL), PILL);
                assert_inside(&screen, at(anchor, &screens, PANEL), PANEL);
            }
        }
    }

    #[test]
    fn tiny_work_area_keeps_the_pill_on_screen() {
        let screen = Screen {
            work_area: rect(0.0, 100.0, 300.0, 60.0),
            ..screen(0.0, 0.0, 300.0, 160.0, 1.0)
        };
        let anchor = Anchor::BottomCenter { screen };
        assert_eq!(at(anchor, &[screen], PILL), (0.0, 100.0));
    }

    #[test]
    fn old_anchors_are_dropped_first() {
        let anchor = Anchor::BottomCenter { screen: laptop() };
        let mut anchors = Anchors::default();
        for n in 0..Anchors::MAX + 2 {
            anchors.remember(&n.to_string(), anchor);
        }
        assert_eq!(anchors.take("0"), None);
        assert_eq!(anchors.take("1"), None);
        assert_eq!(anchors.take("2"), Some(anchor));
        assert_eq!(anchors.take("2"), None, "an anchor is taken once");
        assert_eq!(anchors.take(&(Anchors::MAX + 1).to_string()), Some(anchor));
    }

    /// 알약이 떠 있는 채 시작한 다음 녹음은 알약이 옮겨 가지 않으므로 같은 기준을 쓴다. 기준을 정하는 동안 온 것도 같다.
    #[test]
    fn recordings_in_one_seat_share_its_anchor() {
        let anchor = Anchor::BottomCenter { screen: laptop() };
        let (mut seat, mut anchors) = (Seat::default(), Anchors::default());
        seat.recording("a", &mut anchors);
        assert_eq!(anchors.take("a"), None);
        seat.settle(anchor, &mut anchors);
        seat.recording("b", &mut anchors);
        assert_eq!(anchors.take("a"), Some(anchor));
        assert_eq!(anchors.take("b"), Some(anchor));
    }
}
