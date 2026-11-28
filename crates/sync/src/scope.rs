//! 동기화 몫(D-71 「무엇을 동기화하는가」)과 설정 DB 테이블의 대응.

use talkloft_store::SettingsTable;

/// 몫. 「동기화」 화면이 몫마다 켜고 끈다. 세 몫은 설정 DB 의 것이고, [`Scope::History`] 만 기록 DB 의 것이다(작업 D).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// `profile` 행과 문서 `profiles`(`default`).
    Profiles,
    /// `vocabulary_term`·`replacement` 행과 문서 `language`(받아쓰기 언어 고르기, D-76).
    Dictionary,
    /// 문서 `prompt_rules`·`prompt_styles`·`prompt_examples`.
    Prompts,
    /// 받아쓰기 기록·수정 로그: 기록 DB `device`·`utterance`·`correction` 의 정한 열(D-71 「무엇을 동기화하는가」).
    /// 처음에 꺼져 있다.
    History,
}

impl Scope {
    pub const ALL: [Scope; 4] = [
        Self::Profiles,
        Self::Dictionary,
        Self::Prompts,
        Self::History,
    ];

    /// 설정 DB 의 몫. 받은 값의 검증(`ApplyGate`)·변경 기록·첫 동기화의 바꾸기가 이 몫들의 것이다.
    pub const SETTINGS: [Scope; 3] = [Self::Profiles, Self::Dictionary, Self::Prompts];

    /// `sync_scope.scope` 에 쓰는 이름.
    pub fn name(self) -> &'static str {
        match self {
            Self::Profiles => "profiles",
            Self::Dictionary => "dictionary",
            Self::Prompts => "prompts",
            Self::History => "history",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// 몫 행이 없을 때의 켜짐(D-71 표의 「처음 켰을 때」). 설정 몫은 켜짐, 기록은 꺼짐이다 — 받아쓴 글 전체가 연결된
    /// 모든 기기에 모이므로 사람이 켤 때만 간다(D-71 「대가」).
    pub fn enabled_by_default(self) -> bool {
        !matches!(self, Self::History)
    }

    /// 설정 DB 의 몫인가.
    pub fn is_settings(self) -> bool {
        !matches!(self, Self::History)
    }

    /// 이 몫의 행을 담는 설정 DB 테이블. 기록 몫은 설정 DB 테이블이 없어 비어 있다.
    pub fn tables(self) -> &'static [SettingsTable] {
        match self {
            Self::Profiles => &[SettingsTable::Document, SettingsTable::Profile],
            Self::Dictionary => &[
                SettingsTable::Document,
                SettingsTable::VocabularyTerm,
                SettingsTable::Replacement,
            ],
            Self::Prompts => &[SettingsTable::Document],
            Self::History => &[],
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
    fn history_is_off_until_someone_turns_it_on() {
        assert!(!Scope::History.enabled_by_default());
        assert!(!Scope::History.is_settings());
        assert_eq!(Scope::from_name("history"), Some(Scope::History));
        for scope in Scope::SETTINGS {
            assert!(scope.enabled_by_default() && scope.is_settings());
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
