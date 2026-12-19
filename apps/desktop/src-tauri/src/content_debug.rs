//! 내용 디버그 모드의 상태(logging.md 「내용 디버그 모드」): 설정 창의 「문제 해결」 절과 트레이 표시가 쓴다.
//!
//! 켜고 끄는 것은 설정 `logging.content_debug_until`(끝 시각)이다. 설정 창 「문제 해결」의 켜기(1시간·24시간)·끄기
//! 버튼이 쓰기 경로(`Services::write_settings` 에 `Edit::ContentDebug`, 값은 `settings_screen::content_debug_change`)로
//! 그 키를 쓴다(D-27, 구현 안내 작업 14). 끝 시각이 지나도 앱이 값을 지우지 않는다(config.md 「쓰기 경로」):
//! [`ContentLog`] 가 기록을 버리고, 이 상태도 꺼짐으로 바뀐다.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;
use specta::Type;
use talkloft_runtime::logging::ContentLog;
use tauri_specta::Event;

/// 끝 시각을 쓰는 설정 키. 화면이 「여기에 시각을 쓰면 켜진다」고 안내한다.
pub const UNTIL_KEY: &str = "logging.content_debug_until";

/// 내용 디버그 모드 상태. 바뀌면 `content-debug-status` 이벤트로도 간다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, Event)]
pub struct ContentDebugStatus {
    /// 지금 받아쓴 내용이 `logs/content-YYYYMMDD.log` 에 쓰인다.
    pub active: bool,
    /// 설정의 끝 시각(RFC 3339, UTC). 이미 지난 시각이어도 설정에 있으면 채운다.
    pub until: Option<String>,
    /// 끝 시각을 사용자 시간대로 쓴 것(`2026-10-14 15:00`).
    pub until_local: Option<String>,
    /// 로그를 걸지 못해 내용 로그도 없다(설정 값과 상관없이 꺼짐).
    pub unavailable: bool,
    /// 켜고 끄는 설정 키(`logging.content_debug_until`).
    pub key: String,
}

/// 지금 상태. `content` 가 없으면 로그를 걸지 못한 것이다.
pub fn current(content: Option<&ContentLog>) -> ContentDebugStatus {
    match content {
        Some(content) => status(content.until(), Timestamp::now(), &TimeZone::system()),
        None => ContentDebugStatus {
            unavailable: true,
            ..status(None, Timestamp::now(), &TimeZone::UTC)
        },
    }
}

/// `until` 이 `now` 보다 뒤면 켜져 있다 — [`ContentLog`] 가 기록할지 정하는 규칙과 같다.
pub fn status(until: Option<Timestamp>, now: Timestamp, tz: &TimeZone) -> ContentDebugStatus {
    ContentDebugStatus {
        active: until.is_some_and(|until| until > now),
        until: until.map(|until| until.to_string()),
        until_local: until.map(|until| {
            until
                .to_zoned(tz.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string()
        }),
        unavailable: false,
        key: UNTIL_KEY.to_owned(),
    }
}

/// 켜져 있는 동안 트레이 메뉴 맨 위에 둘 문구. 꺼져 있으면 `None`(항목을 뺀다).
pub fn tray_text(status: &ContentDebugStatus, lang: crate::ui_language::Lang) -> Option<String> {
    use crate::ui_language::{Text, content_debug_until};
    if !status.active {
        return None;
    }
    Some(match &status.until_local {
        Some(until) => content_debug_until(until, lang),
        None => Text::ContentDebugOn.get(lang).to_owned(),
    })
}

/// 트레이 아이콘 오른쪽 위에 빨간 점(흰 테두리)을 그린 RGBA. 점만 따로 그린 이미지 자산을 두지 않고 앱 아이콘에서 만든다.
pub fn badge_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let (w, h) = (f64::from(width), f64::from(height));
    let radius = w.min(h) * 0.24;
    let ring = (radius * 0.28).max(1.0);
    let (cx, cy) = (w - radius - ring, radius + ring);
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            let color = if d <= radius {
                BADGE
            } else if d <= radius + ring {
                [255, 255, 255, 255]
            } else {
                continue;
            };
            let i = ((y * width + x) * 4) as usize;
            if let Some(px) = out.get_mut(i..i + 4) {
                px.copy_from_slice(&color);
            }
        }
    }
    out
}

const BADGE: [u8; 4] = [229, 72, 77, 255];

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// 시간대 DB 가 없는 기기(Windows CI)에서도 돌게 고정 오프셋으로 둔다.
    fn seoul() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(9))
    }

    #[test]
    fn active_until_the_end_time_then_off() {
        let until = at("2026-10-14T06:00:00Z");

        let before = status(Some(until), at("2026-10-14T05:59:59Z"), &seoul());
        assert!(before.active);
        assert_eq!(before.until.as_deref(), Some("2026-10-14T06:00:00Z"));
        assert_eq!(before.until_local.as_deref(), Some("2026-10-14 15:00"));
        assert_eq!(before.key, "logging.content_debug_until");
        assert_eq!(
            tray_text(&before, crate::ui_language::Lang::Ko).as_deref(),
            Some("내용 디버그 모드 켜짐 (2026-10-14 15:00까지)")
        );
        assert_eq!(
            tray_text(&before, crate::ui_language::Lang::En).as_deref(),
            Some("Content debug mode on (until 2026-10-14 15:00)")
        );

        // 끝 시각이 되면 꺼지고 트레이 항목이 사라진다. 지난 값은 화면에 남는다.
        let after = status(Some(until), until, &seoul());
        assert!(!after.active);
        assert_eq!(after.until_local.as_deref(), Some("2026-10-14 15:00"));
        assert_eq!(tray_text(&after, crate::ui_language::Lang::Ko), None);
    }

    #[test]
    fn off_without_an_end_time() {
        let off = status(None, at("2026-10-14T05:00:00Z"), &seoul());
        assert!(!off.active);
        assert_eq!(off.until, None);
        assert_eq!(tray_text(&off, crate::ui_language::Lang::Ko), None);
    }

    #[test]
    fn missing_log_is_unavailable_and_off() {
        let status = current(None);
        assert!(status.unavailable);
        assert!(!status.active);
        assert_eq!(tray_text(&status, crate::ui_language::Lang::Ko), None);
    }

    #[test]
    fn badge_paints_the_top_right_corner_only() {
        let (w, h) = (32_u32, 32_u32);
        let icon = vec![10_u8; (w * h * 4) as usize];
        let badged = badge_rgba(&icon, w, h);
        let px = |x: u32, y: u32| &badged[((y * w + x) * 4) as usize..][..4];

        assert_eq!(badged.len(), icon.len());
        // 점의 가운데(오른쪽 위)는 빨강, 반대쪽 구석과 가운데는 그대로다.
        assert_eq!(px(w - 10, 9), BADGE);
        assert_eq!(px(1, h - 2), [10, 10, 10, 10]);
        assert_eq!(px(w / 2 - 4, h / 2 + 4), [10, 10, 10, 10]);
        // 흰 테두리가 있다.
        assert!(badged.chunks(4).any(|p| p == [255, 255, 255, 255]));
    }
}
