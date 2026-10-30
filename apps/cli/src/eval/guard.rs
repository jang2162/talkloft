//! 출력 검사 기준값 덮어쓰기(cleanup-prompt.md 「기준값」, D-29).
//!
//! 기준값은 core `GuardSettings` 의 기본값뿐이고 설정 키는 없다. D-12 기준값 평가는 이 인자로 값을 바꿔 돌리고,
//! 고른 값을 core 내장값으로 고정한다. 기준은 바꿀 수 있어도 검사를 끌 수는 없다 — 범위를 넓히는 것뿐이다.

use clap::Args;
use talkloft_core::{GuardSettings, RatioRange};

/// 명령줄로 준 기준값. 주지 않은 것은 core 기본값이다.
#[derive(Args, Debug, Clone, Default)]
pub struct GuardArgs {
    /// 출력 검사의 minimal 스타일 길이 비율 범위(양 끝 포함, 예: 0.5..1.3) [기본: 앱 내장값]
    #[arg(long, value_name = "MIN..MAX", value_parser = parse_range)]
    pub guard_minimal: Option<RatioRange>,
    /// 출력 검사의 casual 스타일 길이 비율 범위(양 끝 포함) [기본: 앱 내장값]
    #[arg(long, value_name = "MIN..MAX", value_parser = parse_range)]
    pub guard_casual: Option<RatioRange>,
    /// 출력 검사의 polished 스타일 길이 비율 범위(양 끝 포함) [기본: 앱 내장값]
    #[arg(long, value_name = "MIN..MAX", value_parser = parse_range)]
    pub guard_polished: Option<RatioRange>,
    /// 입력 용어 중 출력에서 사라진 비율이 이 값을 넘으면 검사 실패(0~1) [기본: 앱 내장값]
    #[arg(long, value_name = "RATIO", value_parser = parse_term_loss)]
    pub guard_max_term_loss: Option<f64>,
    /// 이 글자 수 이상인 영어 단어만 용어로 센다(1 이상) [기본: 앱 내장값]
    #[arg(long, value_name = "N", value_parser = parse_term_chars)]
    pub guard_min_term_chars: Option<usize>,
}

impl GuardArgs {
    /// 이 실행에 쓸 기준. 필드를 하나씩 꺼낸다 — `GuardSettings` 에 기준이 늘면 여기서 컴파일이 깨져 인자를
    /// 더할지 정하게 한다.
    pub fn settings(&self) -> GuardSettings {
        let GuardSettings {
            minimal,
            casual,
            polished,
            max_term_loss,
            min_term_chars,
        } = GuardSettings::default();
        GuardSettings {
            minimal: self.guard_minimal.unwrap_or(minimal),
            casual: self.guard_casual.unwrap_or(casual),
            polished: self.guard_polished.unwrap_or(polished),
            max_term_loss: self.guard_max_term_loss.unwrap_or(max_term_loss),
            min_term_chars: self.guard_min_term_chars.unwrap_or(min_term_chars),
        }
    }
}

fn parse_range(s: &str) -> Result<RatioRange, String> {
    let (min, max) = s
        .split_once("..")
        .ok_or_else(|| format!("`MIN..MAX` 꼴이어야 한다(예: 0.5..1.3): `{s}`"))?;
    let number = |v: &str| {
        v.trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .ok_or_else(|| format!("0 이상의 수가 아니다: `{v}`"))
    };
    let (min, max) = (number(min)?, number(max)?);
    if min > max {
        return Err(format!("MIN 이 MAX 보다 크다: `{s}`"));
    }
    Ok(RatioRange { min, max })
}

fn parse_term_loss(s: &str) -> Result<f64, String> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| (0.0..=1.0).contains(n))
        .ok_or_else(|| format!("0 이상 1 이하의 비율이어야 한다: `{s}`"))
}

fn parse_term_chars(s: &str) -> Result<usize, String> {
    s.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| format!("1 이상의 정수여야 한다: `{s}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_arguments_keep_the_core_defaults() {
        assert_eq!(GuardArgs::default().settings(), GuardSettings::default());
        let args = GuardArgs {
            guard_casual: Some(RatioRange { min: 0.3, max: 1.6 }),
            guard_max_term_loss: Some(0.2),
            ..GuardArgs::default()
        };
        let g = args.settings();
        assert_eq!(g.casual, RatioRange { min: 0.3, max: 1.6 });
        assert_eq!(g.max_term_loss, 0.2);
        assert_eq!(g.minimal, GuardSettings::default().minimal);
        assert_eq!(g.min_term_chars, GuardSettings::default().min_term_chars);
    }

    #[test]
    fn values_are_checked_when_parsed() {
        assert_eq!(
            parse_range("0.5..1.3"),
            Ok(RatioRange { min: 0.5, max: 1.3 })
        );
        assert_eq!(parse_range("1..1"), Ok(RatioRange { min: 1.0, max: 1.0 }));
        for bad in [
            "0.5", "0.5-1.3", "1.3..0.5", "-0.1..1", "a..1", "0..inf", "0..NaN",
        ] {
            assert!(parse_range(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_term_loss("0.25"), Ok(0.25));
        assert_eq!(parse_term_loss("0"), Ok(0.0));
        for bad in ["1.1", "-0.1", "NaN", "x"] {
            assert!(parse_term_loss(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_term_chars("3"), Ok(3));
        for bad in ["0", "-1", "2.5"] {
            assert!(parse_term_chars(bad).is_err(), "{bad}");
        }
    }
}
