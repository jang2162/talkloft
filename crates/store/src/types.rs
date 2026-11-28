use std::fmt;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use ulid::{Generator, Ulid};

// 프로세스 안에서 만드는 ULID 는 모두 이 생성기를 거쳐 단조 증가한다. 같은 밀리초에 만든
// 발화·수정도 ID 순서가 만든 순서와 같아서, `created_at` 이 같을 때 ID로 순서를 정할 수 있다.
static IDS: Mutex<Generator> = Mutex::new(Generator::new());

/// 같은 밀리초 안에서 난수 부분(80비트)이 넘치면 `None`.
pub(crate) fn next_ulid(time: SystemTime) -> Option<Ulid> {
    // 생성기는 직전 값 하나만 들고 있어 패닉 뒤에도 깨질 상태가 없다.
    let mut ids = IDS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    ids.generate_from_datetime(time).ok()
}

/// UTC 밀리초 시각. 모든 행의 `created_at`·`updated_at`·`deleted_at` 형식이다(storage.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnixMillis(pub i64);

impl UnixMillis {
    pub fn now() -> Self {
        Self::from_system_time(SystemTime::now())
    }

    pub fn from_system_time(time: SystemTime) -> Self {
        // 시계가 1970년보다 앞이면 0으로 둔다. ULID 도 같은 방식으로 자른다.
        let ms = time
            .duration_since(UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        Self(ms)
    }
}

impl ToSql for UnixMillis {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.0))
    }
}

impl FromSql for UnixMillis {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

/// 받아쓴 텍스트·선택 텍스트·프롬프트·LLM 응답처럼 내용 보호 대상인 문자열(D-24).
///
/// store 는 core 에 의존하지 않으므로 core 의 `Sensitive<String>` 을 쓸 수 없다. 같은 약속을
/// 이 타입이 진다: `Debug`·`Display` 는 길이만 내고, 내용은 `expose()`·`into_inner()` 로만 꺼낸다.
/// 내용이 담긴 열을 `String` 으로 바꾸면 기록 구조체의 `Debug` 가 그대로 내용을 찍는다.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SensitiveText(String);

impl SensitiveText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl From<String> for SensitiveText {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<&str> for SensitiveText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl fmt::Debug for SensitiveText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted len={}>", self.0.chars().count())
    }
}

impl fmt::Display for SensitiveText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl ToSql for SensitiveText {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for SensitiveText {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        String::column_result(value).map(Self)
    }
}

macro_rules! ulid_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(Ulid);

        impl $name {
            pub fn from_ulid(ulid: Ulid) -> Self {
                Self(ulid)
            }

            pub fn as_ulid(&self) -> Ulid {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = ulid::DecodeError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Ulid::from_string(s).map(Self)
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(ToSqlOutput::from(self.0.to_string()))
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                let text = value.as_str()?;
                Ulid::from_string(text)
                    .map(Self)
                    .map_err(|e| FromSqlError::Other(Box::new(e)))
            }
        }
    };
}

ulid_id!(
    /// `device.id`. 다른 테이블의 `device_id` 도 이 값이다.
    DeviceId
);
ulid_id!(
    /// `utterance.id`. 로그는 발화를 이 ID로만 가리키므로(D-24) 녹음 세션을 시작할 때
    /// core 가 [`UtteranceId::new`] 로 만들고, 기록할 때 그대로 넘긴다.
    UtteranceId
);
ulid_id!(
    /// `correction.id`. 저장소가 만든다.
    CorrectionId
);
ulid_id!(
    /// `prompt_proposal.id`. 저장소가 만든다.
    ProposalId
);

impl UtteranceId {
    pub fn new() -> Self {
        let now = SystemTime::now();
        // 넘침은 한 밀리초에 2^80 개를 만들어야 일어나므로, 그때만 단조성을 포기한다.
        Self(next_ulid(now).unwrap_or_else(|| Ulid::from_datetime(now)))
    }
}

impl Default for UtteranceId {
    fn default() -> Self {
        Self::new()
    }
}

/// `prompt_version.id`. ULID 가 아니라 조립된 system 프롬프트의 해시다(playground.md
/// 「프롬프트 버전」). 같은 내용이면 같은 ID라 한 번만 저장된다.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PromptVersionId(String);

impl PromptVersionId {
    pub fn new(hash: impl Into<String>) -> Self {
        Self(hash.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PromptVersionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl ToSql for PromptVersionId {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

impl FromSql for PromptVersionId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        String::column_result(value).map(Self)
    }
}

/// DB에 설계 목록 밖의 문자열이 들어 있을 때. 값은 상태 코드라 내용 보호 대상이 아니다.
#[derive(Debug, thiserror::Error)]
#[error("unknown {kind} value {value:?}")]
pub struct UnknownValue {
    pub kind: &'static str,
    pub value: String,
}

macro_rules! string_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(&self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }
        }

        impl FromStr for $name {
            type Err = UnknownValue;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($text => Ok($name::$variant),)+
                    other => Err(UnknownValue { kind: stringify!($name), value: other.to_owned() }),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ToSql for $name {
            fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
                Ok(ToSqlOutput::from(self.as_str()))
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                value
                    .as_str()?
                    .parse()
                    .map_err(|e: UnknownValue| FromSqlError::Other(Box::new(e)))
            }
        }
    };
}

string_enum!(
    /// `utterance.status` (storage.md 「`utterance`」).
    UtteranceStatus {
        Inserted => "inserted",
        InsertUnconfirmed => "insert_unconfirmed",
        // 넣을 글이 있었고 앱이 입력 칸에 넣지 못했다고 알렸다(D-78, Android `report_insert`).
        InsertFailed => "insert_failed",
        ClipboardOnly => "clipboard_only",
        Cancelled => "cancelled",
        Failed => "failed",
        // 받아쓴 것이 없다(무음). 입력하지 않는다(결정 6).
        Empty => "empty",
    }
);

string_enum!(
    /// `utterance.mode` (D-20).
    UtteranceMode {
        Dictate => "dictate",
        DictateWithContext => "dictate_with_context",
        Command => "command",
    }
);

string_enum!(
    /// `utterance.selection_source` (selection-context.md 「기록」).
    SelectionSource {
        Accessibility => "accessibility",
        CopyFallback => "copy_fallback",
    }
);

string_enum!(
    /// `utterance.output_mode` (D-19). 프로필 설정이 `preview_on_change` 여도 이 열에는
    /// 이번 발화가 실제로 간 쪽(`auto` 또는 `preview`)을 남긴다.
    OutputMode {
        Auto => "auto",
        Preview => "preview",
    }
);

string_enum!(
    /// `correction.source`.
    CorrectionSource {
        HistoryEdit => "history_edit",
        FixLast => "fix_last",
        PreviewEdit => "preview_edit",
    }
);

string_enum!(
    /// `prompt_version.source` (playground.md 「저장소 변경」).
    PromptVersionSource {
        AppUpdate => "app_update",
        UserEdit => "user_edit",
        AgentApply => "agent_apply",
        Rollback => "rollback",
    }
);

string_enum!(
    /// `prompt_proposal.status`.
    ProposalStatus {
        Open => "open",
        Applied => "applied",
        Discarded => "discarded",
    }
);

ulid_id!(
    /// `settings_change.id` (설정 DB 변경 기록). 저장소가 만든다.
    SettingsChangeId
);

string_enum!(
    /// `settings_change.source` (storage.md 「설정 DB」). `playground` 는 설정 창 플레이그라운드의 「프로필로 저장」
    /// (D-69)이다. `sync` 는 사용자가 켠 동기화로 받은 다른 기기의 변경(D-71)이다.
    SettingsChangeSource {
        Import => "import",
        AgentApply => "agent_apply",
        Undo => "undo",
        Playground => "playground",
        Sync => "sync",
    }
);
