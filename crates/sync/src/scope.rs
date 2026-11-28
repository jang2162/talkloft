//! 동기화 몫(D-71 「무엇을 동기화하는가」)과 설정 DB 테이블의 대응.

use talkloft_store::SettingsTable;

/// 몫. 「동기화」 화면이 몫마다 켜고 끈다. 받아쓰기 기록(작업 D)은 기록 DB 몫이라 여기에 아직 없다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// `profile` 행과 문서 `profiles`(`default`).
    Profiles,
    /// `vocabulary_term`·`replacement` 행과 문서 `language`(받아쓰기 언어 고르기, D-76).
    Dictionary,
    /// 문서 `prompt_rules`·`prompt_styles`·`prompt_examples`.
    Prompts,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Self::Profiles, Self::Dictionary, Self::Prompts];

    /// `sync_scope.scope` 에 쓰는 이름.
    pub fn name(self) -> &'static str {
        match self {
            Self::Profiles => "profiles",
            Self::Dictionary => "dictionary",
            Self::Prompts => "prompts",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// 몫 행이 없을 때의 켜짐(D-71 표의 「처음 켰을 때」). 세 몫 모두 켜짐이다.
    pub fn enabled_by_default(self) -> bool {
        true
    }

    /// 이 몫의 행을 담는 테이블.
    pub fn tables(self) -> &'static [SettingsTable] {
        match self {
            Self::Profiles => &[SettingsTable::Document, SettingsTable::Profile],
            Self::Dictionary => &[
                SettingsTable::Document,
                SettingsTable::VocabularyTerm,
                SettingsTable::Replacement,
            ],
            Self::Prompts => &[SettingsTable::Document],
        }
    }

    /// 행 하나가 어느 몫인가. 동기화하지 않는 행(문서 `config`, 모르는 문서 이름)은 `None` 이다.
    pub fn of(table: SettingsTable, key: &str) -> Option<Self> {
        match table {
            SettingsTable::Profile => Some(Self::Profiles),
            SettingsTable::VocabularyTerm | SettingsTable::Replacement => Some(Self::Dictionary),
            SettingsTable::Document => match key {
                "profiles" => Some(Self::Profiles),
                // 받아쓰기 언어 고르기는 사전 몫 안의 문서 행이다(D-76 「동기화」). `hide` 가 사전 항목의 키라 함께 간다.
                "language" => Some(Self::Dictionary),
                "prompt_rules" | "prompt_styles" | "prompt_examples" => Some(Self::Prompts),
                // `config`(기기 설정, 제공자 정의 포함)는 동기화하지 않는다.
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_document_is_never_synced() {
        assert_eq!(Scope::of(SettingsTable::Document, "config"), None);
        assert_eq!(Scope::of(SettingsTable::Document, "nope"), None);
        assert_eq!(
            Scope::of(SettingsTable::Document, "profiles"),
            Some(Scope::Profiles)
        );
        assert_eq!(
            Scope::of(SettingsTable::Document, "language"),
            Some(Scope::Dictionary)
        );
        for name in ["prompt_rules", "prompt_styles", "prompt_examples"] {
            assert_eq!(
                Scope::of(SettingsTable::Document, name),
                Some(Scope::Prompts)
            );
        }
    }

    #[test]
    fn every_scope_lists_the_tables_its_rows_live_in() {
        for table in SettingsTable::ALL {
            for key in ["profiles", "prompt_rules", "language", "x"] {
                if let Some(scope) = Scope::of(table, key) {
                    assert!(scope.tables().contains(&table), "{scope:?} {table:?}");
                }
            }
        }
    }
}
