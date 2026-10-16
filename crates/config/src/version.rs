//! 파일 종류와 `version` 변환.
//!
//! 낮은 버전은 읽을 때 코드에서 단계별로 바꾼다(config.md 「가져오기」 2). 가져오는 파일은 고쳐 쓰지 않고, 바꾼
//! 값을 설정 DB에 넣는다. 설정 DB의 값에는 `version`이 없다 — 값의 판은 설정 DB의 스키마 판이 정한다.

use serde_json::Value;

/// 설정 파일 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Config,
    Profiles,
    Dictionary,
    Styles,
    Examples,
}

impl FileKind {
    pub const ALL: [Self; 5] = [
        Self::Config,
        Self::Profiles,
        Self::Dictionary,
        Self::Styles,
        Self::Examples,
    ];

    /// 몫 파일 폴더(내보내기·가져오기, 시험의 원문 묶음) 기준 상대 경로.
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Config => "config.yaml",
            Self::Profiles => "profiles.yaml",
            Self::Dictionary => "dictionary.yaml",
            Self::Styles => "prompts/styles.yaml",
            Self::Examples => "prompts/examples.yaml",
        }
    }
}

/// 한 단계 변환: `MIGRATIONS[i]`는 버전 `i + 1`을 `i + 2`로 바꾼다.
///
/// 형식을 바꿀 때는 여기에 함수를 더하고, 그 함수가 받는 파일 종류만 고친다. 변환은
/// 타입으로 읽기 전의 값에 하므로 옛 키 이름도 다룰 수 있다.
pub(crate) type Migration = fn(FileKind, Value) -> Value;

pub(crate) const MIGRATIONS: &[Migration] = &[];

/// 이 코드가 아는 최신 형식.
pub const CURRENT_VERSION: u32 = MIGRATIONS.len() as u32 + 1;

/// `from` 버전의 값을 최신 형식으로 바꾼다. `from`이 최신 이상이면 그대로 둔다.
pub(crate) fn migrate(kind: FileKind, from: u32, value: Value) -> Value {
    migrate_with(MIGRATIONS, kind, from, value)
}

fn migrate_with(steps: &[Migration], kind: FileKind, from: u32, mut value: Value) -> Value {
    let start = from.saturating_sub(1) as usize;
    for step in steps.iter().skip(start) {
        value = step(kind, value);
    }
    value
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn current_version_is_one_until_a_migration_exists() {
        assert_eq!(CURRENT_VERSION, 1);
    }

    #[test]
    fn migrations_run_in_order_from_the_file_version() {
        fn v1_to_v2(_: FileKind, mut value: Value) -> Value {
            value["steps"].as_array_mut().unwrap().push(json!(2));
            value
        }
        fn v2_to_v3(_: FileKind, mut value: Value) -> Value {
            value["steps"].as_array_mut().unwrap().push(json!(3));
            value
        }
        let steps: &[Migration] = &[v1_to_v2, v2_to_v3];

        let from_v1 = migrate_with(steps, FileKind::Config, 1, json!({"steps": []}));
        assert_eq!(from_v1["steps"], json!([2, 3]));
        let from_v2 = migrate_with(steps, FileKind::Config, 2, json!({"steps": []}));
        assert_eq!(from_v2["steps"], json!([3]));
        let current = migrate_with(steps, FileKind::Config, 3, json!({"steps": []}));
        assert_eq!(current["steps"], json!([]));
    }
}
