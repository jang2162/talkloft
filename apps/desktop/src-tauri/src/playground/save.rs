//! 플레이그라운드 「프로필로 저장」(D-69, playground.md 「프로필로 저장」). 저장 창의 저장 단추가 부르는 값 만들기다 —
//! 실험 값 중 프로필 칸(과 사람이 켠 공통 칸)을 설정 쓰기 경로의 바꿀 것으로 만든다.
//!
//! 지킬 것:
//!
//! - 설정 DB 에 쓰는 것은 저장 단추(`playground_save`)뿐이다. 바꿀 것은 쓰기 잠금 안에서 다시 읽은 저장된 값으로 만든다
//!   (runtime `write_playground`) — 덮어쓰기의 해시와 새 `id` 의 겹침을 그 자리에서 본다.
//! - 기기 칸(약한 조각 문턱)과 ① 선택 텍스트 맥락 칸, 실험 목록은 저장하지 않는다. 그래서 [`PlaygroundSaveInput`] 에 그
//!   칸이 없다.
//! - 칸마다의 뜻(「기본 따름」은 키를 지운다, 정리 방식의 체인, 원격 서버가 없으면 원격 방식을 쓰지 않음)은 프로필 화면과
//!   같다 — 프로필 화면의 [`profile_change`] 를 그대로 부른다.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;
use talkloft_config::settings::{Change, Entry, PartValue, Settings};
use talkloft_config::{KeyPath, Platform};
use talkloft_core::playground::{PlaygroundValues, profile_digest, rules_digest};
use talkloft_runtime::settings::{LoadedSettings, WriteError};
use talkloft_runtime::{SettingsWriteError, SettingsWritten};

use super::{PlaygroundCommon, PlaygroundFields, profile_fields, values_of};
use crate::commands::CommandError;
use crate::settings_screen::profiles::{
    ProfileEdit, ProfileLanguage, profile_change, profile_id_taken,
};
use crate::settings_screen::{FieldError, written_warnings};

/// 저장 방식(D-69 「프로필로 저장」).
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaygroundSaveTarget {
    /// 새 프로필로 만들기. `id` 는 저장 창이 보인 것(이름에서 만든 것, `profile_id_for_name`)이다 — 그사이 같은 `id` 가
    /// 생겼으면 쓰지 않고 거부한다.
    New { name: String, id: String },
    /// 시작 프로필에 덮어쓰기.
    Overwrite,
}

impl fmt::Debug for PlaygroundSaveTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::New { id, .. } => write!(f, "New({id})"),
            Self::Overwrite => f.write_str("Overwrite"),
        }
    }
}

/// 저장 창이 넘기는 값. 시작값(`start`, `start_rules`)과 해시는 실험을 시작할 때 화면이 받은 것([`super::PlaygroundStart`])
/// 이다. 기기 칸·맥락 칸은 저장하지 않으므로 없다.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
pub struct PlaygroundSaveInput {
    /// 시작 프로필. `None` 은 프로필 없음(덮어쓸 프로필이 없다).
    pub profile_id: Option<String>,
    pub profile_digest: String,
    pub rules_digest: String,
    pub start: PlaygroundFields,
    pub fields: PlaygroundFields,
    /// 시작 때의 공통 지침.
    pub start_rules: String,
    pub common: PlaygroundCommon,
    /// 「모든 프로필에 적용되는 것」을 함께 쓴다(기본 꺼짐).
    pub include_common: bool,
    pub target: PlaygroundSaveTarget,
}

/// 지시문·공통 지침은 사람이 쓴 내용이라 로그에 싣지 않는다(D-24).
impl fmt::Debug for PlaygroundSaveInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundSaveInput")
            .field("profile_id", &self.profile_id)
            .field("include_common", &self.include_common)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

/// 저장하지 않은 까닭. 화면이 문구를 고른다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaygroundSaveRefusal {
    /// 「프로필 없음」으로 시작해 덮어쓸 프로필이 없다.
    NoProfile,
    /// 실험을 시작한 뒤 시작 프로필이 바뀌었거나 지워졌다(설정 화면·에이전트). 지금 값으로 다시 시작해야 한다.
    ProfileChanged,
    /// 공통 지침을 함께 쓰려는데 실험을 시작한 뒤 공통 지침이 바뀌었다.
    RulesChanged,
    /// 새 프로필의 이름이 비었다.
    NameEmpty,
    /// 새 프로필의 `id` 가 그사이 생겼다(목록이나 남은 이 기기 단축키 덮어쓰기, 대소문자 무시).
    IdTaken,
    /// 덮어쓸 것이 없다(프로필 칸이 시작값과 같고 공통 칸도 쓰지 않는다).
    Nothing,
    /// 칸 값이 프로필 화면의 규칙에 맞지 않거나 설정 검증에 실패했다(`errors`).
    Invalid,
}

/// 저장 결과.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PlaygroundSaved {
    /// 썼다. `profile_id` 는 저장한 프로필(새 시작 프로필), `change_id` 는 변경 기록(가져오기·내보내기 화면에서 되돌린다).
    Saved {
        profile_id: String,
        change_id: Option<String>,
        warnings: Vec<String>,
    },
    Refused {
        reason: PlaygroundSaveRefusal,
        errors: Vec<FieldError>,
    },
}

/// 실험 값 중 프로필 칸 하나. 화면의 칸 이름과 같다(`playgroundLogic.ts` 의 `FieldKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileField {
    SttMode,
    SttProvider,
    Language,
    LlmMethod,
    Style,
    Instructions,
    OutputMode,
}

/// 시작값과 다른 프로필 칸(표 순서). 정리 방식은 방식과 체인을 함께 본다(「사용자 지정」 체인).
pub fn changed_profile_fields(
    start: &PlaygroundFields,
    now: &PlaygroundFields,
) -> Vec<ProfileField> {
    let mut out = Vec::new();
    let mut push = |changed: bool, field| {
        if changed {
            out.push(field);
        }
    };
    push(start.stt_mode != now.stt_mode, ProfileField::SttMode);
    push(
        start.stt_provider != now.stt_provider,
        ProfileField::SttProvider,
    );
    push(start.language != now.language, ProfileField::Language);
    push(
        start.llm_method != now.llm_method || start.llm_chain != now.llm_chain,
        ProfileField::LlmMethod,
    );
    push(start.style != now.style, ProfileField::Style);
    push(
        start.instructions.trim() != now.instructions.trim(),
        ProfileField::Instructions,
    );
    push(
        start.output_mode != now.output_mode,
        ProfileField::OutputMode,
    );
    out
}

/// 바꾼 프로필 칸 하나를 프로필 `id` 의 바꿀 것으로. 뜻은 프로필 화면의 칸과 같다([`profile_change`]).
fn field_change(
    id: &str,
    field: ProfileField,
    fields: &PlaygroundFields,
    loaded: &LoadedSettings,
    platform: Platform,
) -> Result<Change, Vec<FieldError>> {
    let id = id.to_owned();
    let key = |dotted: &str| KeyPath::parse(dotted);
    let edit = match field {
        ProfileField::SttMode => ProfileEdit::SetSttMode {
            id,
            mode: fields.stt_mode,
        },
        // 플레이그라운드의 모델 칸은 `stt.providers` 의 제공자를 고른다(프로필 화면은 카탈로그 모델을 고른다). 있는
        // 제공자를 가리키는 키 하나라 그대로 쓴다. 없는 제공자는 쓰기 경로의 검증이 거부한다.
        ProfileField::SttProvider => {
            return Ok(match &fields.stt_provider {
                None => Change::RemoveProfileKey {
                    id,
                    path: key("stt.provider"),
                },
                Some(provider) => Change::SetProfileKey {
                    id,
                    path: key("stt.provider"),
                    value: json!(provider),
                },
            });
        }
        ProfileField::Language => {
            let language = &fields.language;
            let language = match (language.follows, language.value.as_deref()) {
                (true, _) => ProfileLanguage::Follow,
                (false, None) => ProfileLanguage::Auto,
                (false, Some("ko")) => ProfileLanguage::Ko,
                (false, Some("en")) => ProfileLanguage::En,
                // 가져오기로 넣은 다른 언어 코드를 그대로 둔 실험.
                (false, Some(other)) => {
                    return Ok(Change::SetProfileKey {
                        id,
                        path: key("stt.language"),
                        value: json!(other),
                    });
                }
            };
            ProfileEdit::SetLanguage { id, language }
        }
        ProfileField::LlmMethod => match fields.llm_method {
            Some(method) => ProfileEdit::SetLlmMethod { id, method },
            // 「사용자 지정」: 시작 프로필의 체인을 그대로 둔 실험이다. 체인을 쓰고 켠다(프로필 화면은 이 값을 만들지 않는다).
            None => {
                return Ok(Change::Batch(vec![
                    match &fields.llm_chain {
                        Some(chain) => Change::SetProfileKey {
                            id: id.clone(),
                            path: key("llm.chain"),
                            value: json!(chain),
                        },
                        None => Change::RemoveProfileKey {
                            id: id.clone(),
                            path: key("llm.chain"),
                        },
                    },
                    Change::RemoveProfileKey {
                        id,
                        path: key("llm.enabled"),
                    },
                ]));
            }
        },
        ProfileField::Style => ProfileEdit::SetStyle {
            id,
            style: fields.style.clone(),
        },
        ProfileField::Instructions => ProfileEdit::SetInstructions {
            id,
            text: fields.instructions.clone(),
        },
        ProfileField::OutputMode => ProfileEdit::SetOutputMode {
            id,
            value: fields.output_mode.clone(),
        },
    };
    profile_change(&edit, loaded, platform)
}

/// 거부 하나.
fn refused(reason: PlaygroundSaveRefusal) -> (PlaygroundSaveRefusal, Vec<FieldError>) {
    (reason, Vec::new())
}

/// 저장할 바꿀 것과 저장할 프로필 `id`. `loaded` 는 쓰기 잠금 안에서 다시 읽은 저장된 값이다.
///
/// - 새로 만들기: 시작 프로필의 저장된 본문을 복사하고(프로필 없음이면 빈 본문) 대상 앱(`match`)·전용 단축키(`hotkey`)를
///   뺀 뒤 이름을 넣어 끝에 더하고, 바꾼 프로필 칸을 그 위에 쓴다. 시작 프로필과 같은 앱을 가져가면 목록 순서에 따라 어느
///   쪽이 쓰일지 사람이 모르게 바뀐다(D-69).
/// - 덮어쓰기: 바꾼 프로필 칸만 시작 프로필에 쓴다. 실험을 시작할 때 읽은 그 프로필의 해시가 지금과 다르면 쓰지 않는다.
/// - 공통 칸은 `include_common` 일 때만: 바뀐 공통 지침(그사이 바뀌었으면 거부)과 실험용 치환(같은 `match` 는 바꾼다).
pub fn save_change(
    input: &PlaygroundSaveInput,
    loaded: &LoadedSettings,
    platform: Platform,
) -> Result<(Change, String), (PlaygroundSaveRefusal, Vec<FieldError>)> {
    let settings = &loaded.settings;
    let changed = changed_profile_fields(&input.start, &input.fields);
    let mut changes = Vec::new();
    let id = match &input.target {
        PlaygroundSaveTarget::Overwrite => {
            let Some(id) = input.profile_id.clone().filter(|id| !id.is_empty()) else {
                return Err(refused(PlaygroundSaveRefusal::NoProfile));
            };
            if profile_digest(settings, Some(&id)) != input.profile_digest {
                return Err(refused(PlaygroundSaveRefusal::ProfileChanged));
            }
            id
        }
        PlaygroundSaveTarget::New { name, id } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(refused(PlaygroundSaveRefusal::NameEmpty));
            }
            let id = id.trim();
            if id.is_empty() || profile_id_taken(loaded, id) {
                return Err(refused(PlaygroundSaveRefusal::IdTaken));
            }
            let mut body = match input.profile_id.as_deref().filter(|id| !id.is_empty()) {
                None => Map::new(),
                Some(start) => match settings.profiles.items.iter().find(|e| e.key == start) {
                    Some(entry) => entry.body.clone(),
                    // 복사할 시작 프로필이 그사이 지워졌다.
                    None => return Err(refused(PlaygroundSaveRefusal::ProfileChanged)),
                },
            };
            body.remove("match");
            body.remove("hotkey");
            body.insert("name".into(), json!(name));
            changes.push(Change::AddProfile(Entry {
                key: id.to_owned(),
                body,
            }));
            id.to_owned()
        }
    };
    for field in &changed {
        changes.push(
            field_change(&id, *field, &input.fields, loaded, platform)
                .map_err(|errors| (PlaygroundSaveRefusal::Invalid, errors))?,
        );
    }
    if input.include_common {
        changes.extend(common_changes(input, settings)?);
    }
    if changes.is_empty() {
        return Err(refused(PlaygroundSaveRefusal::Nothing));
    }
    Ok((Change::Batch(changes), id))
}

fn common_changes(
    input: &PlaygroundSaveInput,
    settings: &Settings,
) -> Result<Vec<Change>, (PlaygroundSaveRefusal, Vec<FieldError>)> {
    let mut changes = Vec::new();
    if input.common.rules.trim() != input.start_rules.trim() {
        if rules_digest(settings) != input.rules_digest {
            return Err(refused(PlaygroundSaveRefusal::RulesChanged));
        }
        let rules = Some(input.common.rules.clone()).filter(|t| !t.trim().is_empty());
        changes.push(Change::ReplaceParts(vec![PartValue::PromptRules(rules)]));
    }
    for add in &input.common.replacements_add {
        if add.pattern.trim().is_empty() {
            continue;
        }
        // 사전 화면이 더하는 꼴과 같다(조사 살리기는 기본값 켬이라 적지 않는다).
        let mut body = Map::new();
        body.insert("to".into(), Value::String(add.to.clone()));
        changes.push(Change::PutReplacement(Entry {
            key: add.pattern.clone(),
            body,
        }));
    }
    Ok(changes)
}

/// 저장 전 확인의 변경 전·후 값. 변경 전은 시작 프로필의 저장값 그대로, 변경 후는 저장할 값이다 — 공통 칸은 함께 쓸 때만
/// 얹고, 기기 칸(약한 조각 문턱)은 늘 내장값이다(저장하지 않는다).
pub fn check_values(input: &PlaygroundSaveCheckInput) -> (PlaygroundValues, PlaygroundValues) {
    let before = PlaygroundValues {
        profile_id: input.profile_id.clone(),
        ..PlaygroundValues::default()
    };
    let mut after = values_of(&super::PlaygroundVariantInput {
        name: "after".to_owned(),
        profile_id: input.profile_id.clone(),
        fields: input.fields.clone(),
        common: input.common.clone(),
        weak_dbfs: None,
    });
    after.profile = Some(profile_fields(&input.fields));
    if !input.include_common {
        after.rules = None;
        after.replacements_add.clear();
    }
    (before, after)
}

/// 저장 전 확인 요청.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
pub struct PlaygroundSaveCheckInput {
    pub profile_id: Option<String>,
    pub fields: PlaygroundFields,
    pub common: PlaygroundCommon,
    pub include_common: bool,
}

impl fmt::Debug for PlaygroundSaveCheckInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlaygroundSaveCheckInput")
            .field("profile_id", &self.profile_id)
            .field("include_common", &self.include_common)
            .finish_non_exhaustive()
    }
}

/// 저장 단추: `write`(앱의 `Services::write_settings_playground`)로 쓰기 경로를 지난다. 바꿀 것은 잠금 안에서 다시 읽은
/// 값으로 [`save_change`] 가 만들고, 거부 까닭은 화면에 돌려준다(아무것도 쓰지 않았다).
pub fn save_with(
    write: impl FnOnce(
        &mut dyn FnMut(&Settings) -> Result<Change, String>,
    ) -> Result<SettingsWritten, SettingsWriteError>,
    input: &PlaygroundSaveInput,
    platform: Platform,
) -> Result<PlaygroundSaved, CommandError> {
    let mut refusal: Option<(PlaygroundSaveRefusal, Vec<FieldError>)> = None;
    let mut saved_id = None;
    let mut make = |before: &Settings| -> Result<Change, String> {
        let loaded = match LoadedSettings::check(before.clone(), platform) {
            Ok(loaded) => loaded,
            Err(diagnostics) => {
                refusal = Some((
                    PlaygroundSaveRefusal::Invalid,
                    FieldError::from_diagnostics(&diagnostics),
                ));
                return Err("저장된 설정이 검증에 실패합니다".to_owned());
            }
        };
        match save_change(input, &loaded, platform) {
            Ok((change, id)) => {
                saved_id = Some(id);
                Ok(change)
            }
            Err(reason) => {
                let text = format!("{:?}", reason.0);
                refusal = Some(reason);
                Err(text)
            }
        }
    };
    let result = write(&mut make);
    let refuse = |reason, errors| Ok(PlaygroundSaved::Refused { reason, errors });
    match result {
        Ok(written) => Ok(PlaygroundSaved::Saved {
            profile_id: saved_id.unwrap_or_default(),
            change_id: written.written.change.as_ref().map(|c| c.id.to_string()),
            warnings: written_warnings(&written),
        }),
        Err(SettingsWriteError::Write(WriteError::Rejected(message))) => match refusal {
            Some((reason, errors)) => refuse(reason, errors),
            // 몫 검사(`write_playground`)가 거부했다 — 이 모듈이 만들지 않는 바꿀 것이라 앱 안의 오류다. 거부 문장은 몫
            // 이름뿐이라 로그에 남겨 원인을 찾게 한다.
            None => Err(CommandError::Internal.logged(message)),
        },
        Err(SettingsWriteError::Write(WriteError::Invalid(diagnostics))) => refuse(
            PlaygroundSaveRefusal::Invalid,
            FieldError::from_diagnostics(&diagnostics),
        ),
        Err(SettingsWriteError::Write(WriteError::Edit(error))) => refuse(
            PlaygroundSaveRefusal::Invalid,
            vec![FieldError::from_edit(&error)],
        ),
        Err(error) => Err(CommandError::of_settings_write(error)),
    }
}

#[cfg(test)]
mod tests;
