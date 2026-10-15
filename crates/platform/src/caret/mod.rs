//! 텍스트 커서(캐럿) 위치와 녹음 알약 배치(floating-ui.md 「위치」).
//!
//! 녹음을 시작할 때 한 번 읽어 알약을 캐럿 근처에 놓는다. 읽지 못하면 `None` 이고, 그때 앱은 대체 위치(활성
//! 화면 아래쪽 가운데)를 쓴다. 배치 계산([`place_near_caret`])은 OS 와 무관한 순수 함수다.
//!
//! 캐럿 위치는 사용자가 어디에 무엇을 쓰는지를 드러내므로 창 제목처럼 로그에 남기지 않는다(구현 안내 규칙 3).
//! 그래서 [`Caret`] 의 `Debug` 는 값을 보이지 않는다.

use std::fmt;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

/// 화면 좌표의 사각형. 원점은 왼쪽 위, y 는 아래로 커진다.
///
/// 단위는 OS 마다 다르다 — macOS 는 전역 포인트(주 화면 왼쪽 위 원점), Windows 는 가상 화면의 물리 픽셀.
/// 한 번의 배치 계산에 들어가는 값은 모두 같은 단위여야 한다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// 왼쪽·위 변은 포함하고 오른쪽·아래 변은 뺀다. 붙어 있는 두 화면의 경계가 한 화면에만 속하게 한다.
    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// 읽어 낸 캐럿 사각형. 로그에 남기지 않는다 — `Debug` 는 값을 보이지 않는다.
#[derive(Clone, Copy, PartialEq)]
pub struct Caret(ScreenRect);

impl Caret {
    /// OS 가 돌려준 사각형을 캐럿으로 받아들일 수 있으면 감싼다.
    ///
    /// 높이가 0 이하이거나 값이 유한하지 않으면 `None` 이다. 너비는 0 이어도 된다 — 선택이 없는 캐럿은 대개
    /// 너비 0, 높이는 줄 높이로 온다. 화면 밖인지는 화면 목록이 있어야 알 수 있어 [`place_near_caret`] 이 본다.
    pub fn new(rect: ScreenRect) -> Option<Self> {
        let finite = [rect.x, rect.y, rect.width, rect.height]
            .iter()
            .all(|v| v.is_finite());
        (finite && rect.width >= 0.0 && rect.height > 0.0).then_some(Self(rect))
    }

    /// 배치 계산([`place_near_caret`])에만 쓴다. 크레이트 밖에 내주지 않는다 — `ScreenRect` 는 `Debug` 로 값을
    /// 보이므로 꺼낼 수 있으면 로그에 새기 쉽다.
    fn rect(&self) -> ScreenRect {
        self.0
    }
}

impl fmt::Debug for Caret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<caret redacted>")
    }
}

/// 캐럿을 읽는 쪽. 시험은 가짜로 바꾼다.
pub trait CaretProbe {
    /// 지금 앞에 있는 앱의 캐럿(선택 범위) 위치. 권한이 없거나, 요소가 지원하지 않거나, 값이 쓸 수 없으면 `None`.
    fn caret(&self) -> Option<Caret>;
}

/// OS 에서 실제로 읽는다. 읽기만 하고 포커스·화면을 바꾸지 않는다. 권한 요청 창도 띄우지 않는다.
///
/// - macOS: 앞 앱의 `AXFocusedUIElement` → `AXSelectedTextRange` → `AXBoundsForRange`. 접근성 권한이 필요하다.
/// - Windows: 앞 창 스레드의 `GetGUIThreadInfo` `rcCaret` 을 화면 좌표로. 시스템 캐럿을 쓰지 않는 앱
///   (Chromium·Electron 계열 등)은 `None` 이다.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemCaret;

impl CaretProbe for SystemCaret {
    fn caret(&self) -> Option<Caret> {
        #[cfg(target_os = "macos")]
        let rect = macos::caret_rect();
        #[cfg(target_os = "windows")]
        let rect = windows::caret_rect();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let rect: Option<ScreenRect> = None;
        rect.and_then(Caret::new)
    }
}

/// 배치에 쓰는 화면 하나. `bounds`·`work_area` 는 캐럿과 같은 단위다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// 화면 전체. 캐럿이 어느 화면에 있는지 고르는 데 쓴다.
    pub bounds: ScreenRect,
    /// 메뉴 막대·Dock·작업 표시줄을 뺀 영역. 알약은 이 안에 놓는다.
    pub work_area: ScreenRect,
    /// 논리 크기를 이 단위로 바꾸는 배율. 단위가 포인트(macOS)면 1, 물리 픽셀(Windows)이면 그 화면의 배율.
    pub scale: f64,
}

/// 캐럿 근처에 놓을 알약의 왼쪽 위 모서리(캐럿과 같은 단위, 반올림).
///
/// - 캐럿 사각형의 가운데가 든 화면을 고른다. 어느 화면에도 없으면(화면 밖) `None` — 앱은 대체 위치를 쓴다.
/// - 캐럿 바로 아래(`gap` 만큼 띄워), 가로는 캐럿 가운데에 맞춘다. 아래가 작업 영역을 넘으면 캐럿 위로 놓는다.
///   위도 넘으면(캐럿이 화면보다 큰 선택 범위 등) 작업 영역 안으로 끌어넣는다.
/// - `width`·`height`·`gap` 은 논리 단위다. 그 화면의 `scale` 을 곱해 쓴다 — 배율이 다른 화면이 섞여도 알약
///   크기가 그 화면 기준으로 맞는다.
pub fn place_near_caret(
    caret: &Caret,
    screens: &[Screen],
    width: f64,
    height: f64,
    gap: f64,
) -> Option<(f64, f64)> {
    let rect = caret.rect();
    let (cx, cy) = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
    let screen = screens.iter().find(|s| s.bounds.contains(cx, cy))?;
    let area = screen.work_area;
    let (w, h, g) = (
        width * screen.scale,
        height * screen.scale,
        gap * screen.scale,
    );

    let x = clamp_start(cx - w / 2.0, w, area.x, area.right());

    let below = rect.bottom() + g;
    let above = rect.y - g - h;
    let y = if below + h <= area.bottom() {
        below
    } else if above >= area.y {
        above
    } else {
        clamp_start(below, h, area.y, area.bottom())
    };
    Some((x.round(), y.round()))
}

/// 길이 `len` 인 구간의 시작을 `[lo, hi]` 안으로 끌어넣는다. 구간이 더 길면 `lo` 에 붙인다.
fn clamp_start(start: f64, len: f64, lo: f64, hi: f64) -> f64 {
    start.min(hi - len).max(lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 260.0;
    const H: f64 = 44.0;
    const GAP: f64 = 8.0;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> ScreenRect {
        ScreenRect {
            x,
            y,
            width,
            height,
        }
    }

    fn caret(x: f64, y: f64) -> Caret {
        Caret::new(rect(x, y, 0.0, 20.0)).unwrap()
    }

    /// 1440×900 포인트, 위 25 는 메뉴 막대.
    fn laptop() -> Screen {
        Screen {
            bounds: rect(0.0, 0.0, 1440.0, 900.0),
            work_area: rect(0.0, 25.0, 1440.0, 875.0),
            scale: 1.0,
        }
    }

    #[test]
    fn pill_sits_just_below_the_caret_centered_on_it() {
        let at = place_near_caret(&caret(700.0, 300.0), &[laptop()], W, H, GAP);
        assert_eq!(at, Some((700.0 - W / 2.0, 300.0 + 20.0 + GAP)));
    }

    #[test]
    fn caret_near_the_bottom_puts_the_pill_above() {
        let (_, y) = place_near_caret(&caret(700.0, 860.0), &[laptop()], W, H, GAP).unwrap();
        assert_eq!(y, 860.0 - GAP - H);
    }

    #[test]
    fn caret_near_an_edge_keeps_the_pill_inside_the_work_area() {
        let (x, _) = place_near_caret(&caret(5.0, 300.0), &[laptop()], W, H, GAP).unwrap();
        assert_eq!(x, 0.0);
        let (x, _) = place_near_caret(&caret(1438.0, 300.0), &[laptop()], W, H, GAP).unwrap();
        assert_eq!(x, 1440.0 - W);
    }

    #[test]
    fn selection_taller_than_the_screen_is_clamped_into_the_work_area() {
        let tall = Caret::new(rect(100.0, 10.0, 300.0, 880.0)).unwrap();
        let (_, y) = place_near_caret(&tall, &[laptop()], W, H, GAP).unwrap();
        assert_eq!(y, 900.0 - H);
    }

    #[test]
    fn caret_outside_the_work_area_still_belongs_to_its_screen() {
        // 메뉴 막대 안의 입력란(검색 등). 화면은 작업 영역이 아니라 화면 전체로 고른다.
        let (_, y) = place_near_caret(&caret(700.0, 2.0), &[laptop()], W, H, GAP).unwrap();
        assert_eq!(y, 2.0 + 20.0 + GAP);
    }

    #[test]
    fn caret_off_every_screen_is_not_placed() {
        assert_eq!(
            place_near_caret(&caret(3000.0, 300.0), &[laptop()], W, H, GAP),
            None
        );
        assert_eq!(place_near_caret(&caret(700.0, 300.0), &[], W, H, GAP), None);
    }

    #[test]
    fn second_screen_on_the_left_with_another_scale_uses_its_own_scale() {
        // Windows 물리 픽셀: 주 화면 1920×1080 배율 1, 왼쪽에 2560×1440 배율 2.
        let main = Screen {
            bounds: rect(0.0, 0.0, 1920.0, 1080.0),
            work_area: rect(0.0, 0.0, 1920.0, 1040.0),
            scale: 1.0,
        };
        let left = Screen {
            bounds: rect(-2560.0, 0.0, 2560.0, 1440.0),
            work_area: rect(-2560.0, 0.0, 2560.0, 1380.0),
            scale: 2.0,
        };
        let at = place_near_caret(&caret(-1000.0, 400.0), &[main, left], W, H, GAP);
        assert_eq!(at, Some((-1000.0 - W, 400.0 + 20.0 + GAP * 2.0)));
        // 경계는 오른쪽 화면에 속한다.
        let (x, _) = place_near_caret(&caret(0.0, 400.0), &[left, main], W, H, GAP).unwrap();
        assert_eq!(x, 0.0);
    }

    #[test]
    fn screen_above_the_main_one_has_negative_y() {
        let above = Screen {
            bounds: rect(0.0, -1080.0, 1920.0, 1080.0),
            work_area: rect(0.0, -1080.0, 1920.0, 1080.0),
            scale: 1.0,
        };
        let (_, y) = place_near_caret(&caret(500.0, -50.0), &[laptop(), above], W, H, GAP).unwrap();
        assert_eq!(y, -50.0 - GAP - H);
    }

    #[test]
    fn unusable_rects_are_not_carets() {
        assert!(Caret::new(rect(10.0, 10.0, 0.0, 0.0)).is_none());
        assert!(Caret::new(rect(10.0, 10.0, 5.0, -1.0)).is_none());
        assert!(Caret::new(rect(10.0, 10.0, -1.0, 20.0)).is_none());
        assert!(Caret::new(rect(f64::NAN, 10.0, 0.0, 20.0)).is_none());
        assert!(Caret::new(rect(10.0, f64::INFINITY, 0.0, 20.0)).is_none());
        assert!(Caret::new(rect(10.0, 10.0, 0.0, 20.0)).is_some());
    }

    #[test]
    fn debug_never_shows_the_position() {
        let printed = format!("{:?}", Some(caret(1234.0, 567.0)));
        assert!(!printed.contains("1234"), "{printed}");
        assert!(!printed.contains("567"), "{printed}");
    }

    /// 지금 앞에 있는 앱의 캐럿을 실제로 읽는다. 읽었는지만 출력하고 위치는 출력하지 않는다.
    ///
    /// `cargo test -p talkloft-platform -- --ignored --nocapture reads_the_real_caret`
    #[test]
    #[ignore = "실제 OS의 캐럿을 읽는다. 수동 확인용"]
    fn reads_the_real_caret() {
        println!("caret read: {}", SystemCaret.caret().is_some());
    }
}
