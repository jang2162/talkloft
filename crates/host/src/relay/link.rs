//! 릴레이 연결·끊기(D-74 「기기 쪽 설정과 화면」). 데스크톱 「릴레이」 화면과 Android ffi(`connect_relay`·`disconnect_relay`)가
//! 같은 규칙을 쓴다: 연결 URI(`talkloft-relay:`) 읽기, 릴레이 ID 꼴(config `relay_id_problem`), 주소 사전 검사(config
//! `relay_url_problem`, 토큰을 넣기 전에), 토큰은 보안 저장소의 `relay-<id>` 에만(설정에는 `keychain:relay-<id>` 참조만,
//! 규칙 5), 같은 ID 로 다시 연결하면 주소·토큰 칸만 바꿈, 토큰은 받은 서버로만 감, 실패하면 앞 토큰으로 되돌림, 끊기의
//! 순서. 동기화 기기 토큰으로 잇는 길(D-91 「앱의 연결」)도 [`connect_token`] 하나를 지난다.
//!
//! 설정은 한 번의 쓰기(`Change::Batch`)로 쓴다 — 쓰기 경로가 끝 상태 하나만 검증하고 실패하면 아무것도 쓰지 않으므로,
//! 반쯤 쓴 설정이 생기지 않는다. 남는 되돌리기는 보안 저장소의 토큰뿐이다.
//!
//! 쓰기는 [`RelaySettings`] 로 한다. 데스크톱은 단축키·STT 뒤처리를 하는 앱의 쓰기 경로를, ffi 는 [`Host`] 를 넘긴다.
//! 토큰은 URI 를 읽자마자 `SecretString` 으로 감싸고 로그·오류 어디에도 싣지 않는다.

use std::collections::BTreeSet;

use crate::AssemblyError;
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use talkloft_config::KeyPath;
use talkloft_config::config_file::SttProviderType;
use talkloft_config::pipeline::{
    PipelineMode, RELAY_SECRET_PREFIX, relay_id_problem, relay_url_problem,
};
use talkloft_config::settings::Change;
use talkloft_llm::relay_proto::{ConnectUri, UriError};

use crate::secrets::{
    SecretError, StoreError, llm_destination, origin, same_origin, stt_destination,
};
use crate::settings::{Edit, LoadedSettings};
use crate::sync::SYNC_TOKEN_SECRET;
use crate::{Host, Secrets, SettingsReadError, SettingsWriteError, SettingsWritten};

/// 연결·끊기가 쓰는 것: 저장된 설정 읽기, 쓰기 경로, 보안 저장소.
pub trait RelaySettings {
    fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError>;
    /// 쓰기 경로(출처 화면). 실행 중 구성을 바꾸는 뒤처리까지 한다.
    fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError>;
    fn secrets(&self) -> &Secrets;
}

impl RelaySettings for Host {
    fn stored_settings(&self) -> Result<LoadedSettings, SettingsReadError> {
        Host::stored_settings(self)
    }

    fn write_settings(&self, edit: Edit) -> Result<SettingsWritten, SettingsWriteError> {
        Host::write_settings(self, edit)
    }

    fn secrets(&self) -> &Secrets {
        Host::secrets(self)
    }
}

/// 앱이 새로 잇는 릴레이의 기본 ID.
pub const DEFAULT_RELAY_ID: &str = "home";

/// 보안 저장소의 릴레이 토큰 이름(`relay-<id>`).
pub fn token_name(id: &str) -> String {
    format!("{RELAY_SECRET_PREFIX}{id}")
}

/// 설정의 토큰 참조(`keychain:relay-<id>`). 게이트웨이를 쓰는 `openai_compatible` 제공자의 `api_key` 도 이 값이다.
pub fn token_reference(id: &str) -> String {
    format!("keychain:{}", token_name(id))
}

/// 연결한 결과.
#[derive(Debug)]
pub struct Connected {
    /// 같은 ID 의 릴레이가 이미 있었다(주소·토큰만 바꿈).
    pub reconnected: bool,
    /// `pipeline.relay` 가 다른 릴레이를 가리키고 있었다(그 릴레이의 설정·토큰은 남는다). 「쓰는 릴레이를 바꾼다」.
    pub replaced: Option<String>,
    /// 이 릴레이의 토큰을 키로 쓰지만 주소가 새 서버가 아니어서 `api_key` 를 지운 제공자. `(stt|llm, 제공자 ID)`.
    pub keys_removed: Vec<(&'static str, String)>,
    pub written: SettingsWritten,
}

/// 연결 URI 로 잇기: URI 를 읽고 [`connect_token`] 을 부른다.
pub fn connect(
    target: &impl RelaySettings,
    relay_id: &str,
    uri: &SecretString,
) -> Result<Connected, RelayLinkError> {
    check_id(relay_id)?;
    let parsed = ConnectUri::parse(uri.expose_secret()).map_err(|error| {
        tracing::info!(%error, "relay connection link refused");
        RelayLinkError::Uri(error)
    })?;
    let token = SecretString::from(parsed.token);
    connect_token(target, relay_id, &parsed.base_url, token)
}

/// 연결: ID 꼴과 주소를 설정 검증과 같은 규칙으로 보고, 토큰을 보안 저장소의 `relay-<id>` 에 넣고, 설정에
/// `pipeline.relays.<id>`(`base_url`, `token: keychain:relay-<id>`)와 `pipeline.relay: <id>` 를 한 번에 쓴다(쓰기 경로,
/// D-27). `pipeline.mode` 는 바꾸지 않는다 — 「통합 처리로 받아쓰기」는 사람이 따로 고른다(규칙 6). 같은 ID 로 다시
/// 연결하면 주소·토큰 칸만 바꾸고 그 릴레이의 다른 칸(시간 제한·비트율)은 그대로 둔다.
///
/// 토큰은 받은 서버로만 간다(D-91). 같은 쓰기가, `keychain:relay-<id>` 를 `api_key` 로 쓰면서 주소의 origin 이 새 주소와
/// 다른 제공자의 `api_key` 를 지운다. 순서는 늘 앞 토큰 지우기 → 설정 쓰기 → 적용 확인 → 받은 origin 의 기록 → 새 토큰 넣기다(D-93). 앱은 릴레이
/// 토큰을 발화마다 새로 읽으므로, 실행 중 구성이 새 주소를 쓰기 전에 넣으면 새 토큰이 옛 주소로 간다. 그 사이의 발화는
/// 토큰이 없어 실패하거나 단계별이 된다.
///
/// 설정을 쓰지 못하면 앞 토큰으로 되돌린다. 되돌리지 못하면(앞 토큰을 읽지 못한 때 포함) [`RelayLinkError::Restore`].
/// 설정을 쓴 뒤의 실패([`RelayLinkError::NotApplied`]·[`RelayLinkError::TokenNotStored`])는 토큰 없이 남는다.
pub fn connect_token(
    target: &impl RelaySettings,
    relay_id: &str,
    base_url: &str,
    token: SecretString,
) -> Result<Connected, RelayLinkError> {
    check_id(relay_id)?;
    let id = relay_id;
    // 읽지 못하는 origin 은 토큰을 묶을 수 없다(D-93).
    let unbindable = || {
        origin(base_url)
            .is_none()
            .then_some("주소에서 서버를 읽지 못합니다")
    };
    if let Some(problem) = relay_url_problem(base_url).or_else(unbindable) {
        tracing::info!(relay = id, problem, "relay address refused");
        // 쓰기 경로의 전체 검증이 같은 칸에서 내는 오류와 같다. 토큰을 넣기 전에 막는다.
        return Err(RelayLinkError::Address {
            relay: id.to_owned(),
            problem,
        });
    }
    // 아래 `set_api_key` 가 거절할 값은 아무것도 바꾸기 전에 거절한다.
    if token.expose_secret().trim().is_empty() {
        return Err(RelayLinkError::Secret(SecretError::EmptyKey));
    }
    let set_now = target.stored_settings().map_err(RelayLinkError::Read)?.set;
    let pipeline = &set_now.config.pipeline;
    let existed = pipeline.relays.contains_key(id);
    let replaced = pipeline.relay.clone().filter(|current| current != id);
    let (kept, keys_removed): (Vec<_>, Vec<_>) = provider_addresses(&set_now, id)
        .into_iter()
        .partition(|(_, _, url)| same_origin(url, base_url));
    let keys_removed: Vec<(&'static str, String)> = keys_removed
        .into_iter()
        .map(|(role, provider, _)| (role, provider))
        .collect();
    let key_required: Vec<String> = keys_removed
        .iter()
        .filter(|(role, provider)| {
            *role == "stt"
                && set_now.config.stt.providers.get(provider).is_some_and(|p| {
                    matches!(
                        p.kind,
                        SttProviderType::Deepgram | SttProviderType::Elevenlabs
                    )
                })
        })
        .map(|(_, provider)| provider.clone())
        .collect();
    if !key_required.is_empty() {
        tracing::info!(
            relay = id,
            "relay token is a required key of another server"
        );
        return Err(RelayLinkError::KeyRequired {
            providers: key_required,
        });
    }

    let at = relay_path(id);
    let mut changes = if existed {
        vec![
            set(at.clone().key("base_url"), json!(base_url)),
            set(at.key("token"), json!(token_reference(id))),
        ]
    } else {
        vec![set(
            at,
            json!({ "base_url": base_url, "token": token_reference(id) }),
        )]
    };
    let in_use = set(KeyPath::parse("pipeline.relay"), json!(id));
    changes.push(in_use.clone());
    changes.extend(keys_removed.iter().map(|(role, provider)| {
        Change::RemoveKey {
            path: KeyPath::root()
                .key(*role)
                .key("providers")
                .key(provider)
                .key("api_key"),
        }
    }));

    let name = token_name(id);
    // 되돌릴 값. 읽지 못하는 항목이 다시 연결까지 막으면 고칠 길이 없으므로 이어 간다.
    let previous = target.secrets().store().get(&name);
    target
        .secrets()
        .delete_api_key(&name)
        .map_err(RelayLinkError::Secret)?;
    let mut written = match target.write_settings(Edit::Screen(Change::Batch(changes))) {
        Ok(written) => written,
        Err(error) => return Err(put_back(target, id, previous, error)),
    };
    if !written.outcome.applied {
        let reason = written.outcome.assembly_error;
        let why = reason.as_ref().map(ToString::to_string);
        tracing::warn!(
            relay = id,
            reason = why.as_deref(),
            "relay settings saved but not applied"
        );
        return Err(RelayLinkError::NotApplied {
            reason,
            keys_removed,
        });
    }
    // 기록 → 토큰의 순서다(D-93 결정 3).
    let stored = target
        .secrets()
        .bind_token(&name, &token, base_url)
        .and_then(|()| target.secrets().set_api_key(&name, token));
    if let Err(source) = stored {
        return Err(RelayLinkError::TokenNotStored {
            source,
            keys_removed,
        });
    }
    // 앱은 쓰기 때 구성을 다시 만들며 제공자의 키를 읽는다. 키를 남긴 제공자가 있으면 토큰을 넣은 지금 한 번 더 쓴다.
    if !kept.is_empty() {
        match target.write_settings(Edit::Screen(in_use)) {
            Ok(again) if again.outcome.applied => written = again,
            _ => tracing::warn!(
                relay = id,
                "settings not reloaded after storing the relay token"
            ),
        }
    }
    tracing::info!(
        relay = id,
        reconnected = existed,
        replaced = replaced.is_some(),
        keys_removed = keys_removed.len(),
        "relay connected"
    );
    Ok(Connected {
        reconnected: existed,
        replaced,
        keys_removed,
        written,
    })
}

fn check_id(relay_id: &str) -> Result<(), RelayLinkError> {
    match relay_id_problem(relay_id) {
        Some(problem) => {
            tracing::info!(problem, "relay id refused");
            Err(RelayLinkError::RelayId(problem))
        }
        None => Ok(()),
    }
}

/// 설정을 쓰지 못한 뒤, 먼저 지운 `relay-<id>` 를 앞 값으로 되돌린다. `previous` 는 지우기 전에 읽은 결과다.
fn put_back(
    target: &impl RelaySettings,
    id: &str,
    previous: Result<Option<SecretString>, StoreError>,
    write: SettingsWriteError,
) -> RelayLinkError {
    let name = token_name(id);
    let restored = previous.and_then(|previous| match previous {
        Some(previous) => target.secrets().store().set(&name, &previous),
        None => Ok(()),
    });
    match restored {
        Ok(()) => RelayLinkError::Write(write),
        Err(source) => {
            tracing::warn!(relay = id, error = %source, "previous relay token not restored");
            RelayLinkError::Restore(SecretError::Store { name, source })
        }
    }
}

/// 이 릴레이의 토큰을 키로 쓰는 제공자와 그 제공자가 실제로 요청을 보내는 주소. `(stt|llm, 제공자 ID, 주소)`.
fn provider_addresses(
    set: &talkloft_config::ConfigSet,
    id: &str,
) -> Vec<(&'static str, String, String)> {
    gateway_users(set, id)
        .into_iter()
        .map(|(role, provider)| {
            let url = if role == "stt" {
                set.config.stt.providers.get(&provider).map(stt_destination)
            } else {
                set.config.llm.providers.get(&provider).map(llm_destination)
            };
            let url = url.unwrap_or_default().to_owned();
            (role, provider, url)
        })
        .collect()
}

/// 값이 동기화 기기 토큰과 같은 릴레이(D-91 「끊기」). 동기화에 연결하지 않았으면(기기 토큰 없음) 비어 있다. 토큰을 읽지
/// 못하면 오류다 — 「같은 릴레이 없음」으로 보면 끊을 때 사본이 남는다.
pub fn synced_relays(target: &impl RelaySettings) -> Result<Vec<String>, RelayLinkError> {
    let read = |name: &str| {
        target.secrets().store().get(name).map_err(|source| {
            RelayLinkError::Secret(SecretError::Store {
                name: name.to_owned(),
                source,
            })
        })
    };
    let Some(device) = read(SYNC_TOKEN_SECRET)? else {
        return Ok(Vec::new());
    };
    let set = target.stored_settings().map_err(RelayLinkError::Read)?.set;
    let mut ids = Vec::new();
    for id in set.config.pipeline.relays.keys() {
        if read(&token_name(id))?
            .is_some_and(|copy| copy.expose_secret().trim() == device.expose_secret().trim())
        {
            ids.push(id.clone());
        }
    }
    Ok(ids)
}

/// 「동기화 서버의 릴레이를 쓰는 중」인가(D-93 결정 4): `pipeline.relay` 의 주소가 동기화 서버와 같은 origin 이고, 그 토큰
/// 참조가 그 주소로 동기화 기기 토큰과 같은 값을 줄 때만 참이다. 읽지 못하면 거짓이다 — 화면이 다시 연결하는 길을 보인다.
pub fn sync_relay_in_use(
    secrets: &Secrets,
    set: &talkloft_config::ConfigSet,
    server_url: &str,
    device_token: &SecretString,
) -> bool {
    let pipeline = &set.config.pipeline;
    pipeline
        .relay
        .as_deref()
        .and_then(|id| pipeline.relays.get(id))
        .filter(|relay| same_origin(&relay.base_url, server_url))
        .and_then(|relay| secrets.resolve(&relay.token, &relay.base_url).ok())
        .is_some_and(|token| token.expose_secret() == device_token.expose_secret())
}

/// 있던 릴레이 `id` 가 지금 잇는 것과 다른가: 주소의 origin 이 다르거나(읽지 못하면 다르다), 이 기기 토큰이 아닌 토큰이
/// 있다. 토큰이 없고 origin 이 같으면 앞 연결이 토큰을 두지 못한 것이라 같은 릴레이다. 토큰을 읽지 못하면 다르다고 본다 —
/// 해제 부탁을 한 번 더 보이는 쪽이 빠뜨리는 쪽보다 낫다. 그런 릴레이가 설정에 없으면 거짓이다. 연결하기 **전에** 부른다.
pub fn replaces_other(
    target: &impl RelaySettings,
    set: &talkloft_config::ConfigSet,
    id: &str,
    server_url: &str,
    token: &SecretString,
) -> bool {
    let Some(relay) = set.config.pipeline.relays.get(id) else {
        return false;
    };
    !same_origin(&relay.base_url, server_url)
        || target
            .secrets()
            .store()
            .get(&token_name(id))
            .map_or(true, |stored| {
                stored.is_some_and(|stored| {
                    stored.expose_secret().trim() != token.expose_secret().trim()
                })
            })
}

/// [`release_synced`] 가 끝까지 끊지 못했다.
#[derive(Debug)]
pub struct ReleaseFailed {
    pub error: RelayLinkError,
    /// 실패하기 전에 끊은 릴레이.
    pub released: Vec<String>,
    /// 그 릴레이의 토큰을 키로 쓰던 제공자.
    pub keyless_providers: Vec<String>,
}

/// [`disconnect_synced`] 가 한 일.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SyncReleased {
    /// 끊은 릴레이.
    pub relays: Vec<String>,
    /// 설정에 없는 릴레이의 사본을 지웠다. 설정은 쓰지 않았으므로 부른 쪽이 키를 다시 읽는다.
    pub removed_copies: bool,
    /// 끊은 릴레이의 토큰이나 그 사본을 키로 쓰던 제공자. 화면이 「키가 지워졌다」고 알린다.
    pub keyless_providers: Vec<String>,
}

/// 동기화를 끊기 전에 [`disconnect_synced`] 를 부르고, 실패하면 어디까지 끊었는지 함께 돌려준다.
pub fn release_synced(target: &impl RelaySettings) -> Result<SyncReleased, Box<ReleaseFailed>> {
    let nothing = |error| {
        Box::new(ReleaseFailed {
            error,
            released: Vec::new(),
            keyless_providers: Vec::new(),
        })
    };
    let before = synced_relays(target).map_err(nothing)?;
    let set = target
        .stored_settings()
        .map_err(|error| nothing(RelayLinkError::Read(error)))?
        .set;
    disconnect_synced(target).map_err(|error| {
        // host 의 끊기는 어디까지 갔는지 알려 주지 않으므로, 앞의 목록 가운데 설정에서 사라진 것을 센다.
        let released: Vec<String> = match target.stored_settings() {
            Ok(loaded) => {
                let left = &loaded.set.config.pipeline.relays;
                before
                    .into_iter()
                    .filter(|id| !left.contains_key(id))
                    .collect()
            }
            Err(_) => Vec::new(),
        };
        let names: Vec<String> = released.iter().map(|id| token_name(id)).collect();
        Box::new(ReleaseFailed {
            error,
            keyless_providers: providers_using(&set, &names),
            released,
        })
    })
}

/// [`disconnect_synced`] 가 할 일을 바꾸지 않고 알려 준다. 끊기 확인 단계가 함께 끊길 릴레이와 키를 잃을 제공자를 보인다.
pub fn release_preview(target: &impl RelaySettings) -> Result<SyncReleased, RelayLinkError> {
    let relays = synced_relays(target)?;
    let set = target.stored_settings().map_err(RelayLinkError::Read)?.set;
    let mut names: Vec<String> = relays.iter().map(|id| token_name(id)).collect();
    names.extend(matching_copies(target.secrets(), &leftover_ids(&set)));
    Ok(SyncReleased {
        keyless_providers: providers_using(&set, &names),
        relays,
        removed_copies: false,
    })
}

/// [`synced_relays`] 를 모두 끊는다. 동기화를 끊기 **전에** 부른다(끊고 나면 견줄 토큰이 없다).
/// 설정에 없는 릴레이의 사본([`leftover_ids`])도 지운다. 화면에 보일 릴레이가 아니므로 `relays` 에는 넣지 않는다.
pub fn disconnect_synced(target: &impl RelaySettings) -> Result<SyncReleased, RelayLinkError> {
    let ids = synced_relays(target)?;
    // 끊으면 릴레이 칸의 참조가 사라지므로 먼저 모은다.
    let set = target.stored_settings().map_err(RelayLinkError::Read)?.set;
    let leftovers = leftover_ids(&set);
    for id in &ids {
        disconnect(target, id)?;
    }
    let removed = remove_copies(target.secrets(), &leftovers);
    let removed_copies = !removed.is_empty();
    let mut lost: Vec<String> = ids.iter().map(|id| token_name(id)).collect();
    lost.extend(removed);
    Ok(SyncReleased {
        keyless_providers: providers_using(&set, &lost),
        relays: ids,
        removed_copies,
    })
}

/// 설정의 `pipeline.relays` 에는 없지만 토큰 사본이 있을 수 있는 ID: 제공자와 다른 릴레이 칸이 가리키는 `relay-<id>`,
/// 앱의 기본 ID(D-93 결정 5). 되돌리기로 릴레이 칸만 사라진 경우다.
fn leftover_ids(set: &talkloft_config::ConfigSet) -> BTreeSet<String> {
    let config = &set.config;
    let stt = config
        .stt
        .providers
        .values()
        .filter_map(|p| p.api_key.as_ref());
    let llm = config
        .llm
        .providers
        .values()
        .filter_map(|p| p.api_key.as_ref());
    let relays = config.pipeline.relays.values().map(|r| &r.token);
    let mut ids: BTreeSet<String> = stt
        .chain(llm)
        .chain(relays)
        .filter_map(|reference| match reference {
            talkloft_config::SecretRef::Keychain(name) => name.strip_prefix(RELAY_SECRET_PREFIX),
            talkloft_config::SecretRef::Env(_) => None,
        })
        .map(str::to_owned)
        .collect();
    ids.insert(DEFAULT_RELAY_ID.to_owned());
    ids.retain(|id| !config.pipeline.relays.contains_key(id));
    ids
}

/// `names` 가운데 하나를 키로 쓰는 STT·LLM 제공자 ID(겹치지 않게, ID 순).
fn providers_using(set: &talkloft_config::ConfigSet, names: &[String]) -> Vec<String> {
    let config = &set.config;
    let stt = config
        .stt
        .providers
        .iter()
        .map(|(id, p)| (id, p.api_key.as_ref()));
    let llm = config
        .llm
        .providers
        .iter()
        .map(|(id, p)| (id, p.api_key.as_ref()));
    let ids: BTreeSet<&String> = stt
        .chain(llm)
        .filter(|(_, reference)| {
            matches!(reference, Some(talkloft_config::SecretRef::Keychain(name)) if names.contains(name))
        })
        .map(|(id, _)| id)
        .collect();
    ids.into_iter().cloned().collect()
}

/// `ids` 가운데 토큰 값이 동기화 토큰과 같은 `relay-<id>` 이름. 읽지 못하면 뺀다.
fn matching_copies(secrets: &Secrets, ids: &BTreeSet<String>) -> Vec<String> {
    let read = |name: &str| {
        secrets
            .store()
            .get(name)
            .inspect_err(|error| tracing::warn!(%error, "relay token copy not read"))
            .ok()
            .flatten()
    };
    let Some(device) = read(SYNC_TOKEN_SECRET) else {
        return Vec::new();
    };
    ids.iter()
        .map(|id| token_name(id))
        .filter(|name| {
            read(name)
                .is_some_and(|copy| copy.expose_secret().trim() == device.expose_secret().trim())
        })
        .collect()
}

/// 동기화 토큰의 사본인 `relay-<id>` 를 지우고 지운 이름을 돌려준다. 설정은 쓰지 않는다. 읽거나 지우지 못해도 끊기를 막지 않는다 — 기록이
/// 남아 있어 사본은 받은 서버로만 간다.
fn remove_copies(secrets: &Secrets, ids: &BTreeSet<String>) -> Vec<String> {
    let mut removed = Vec::new();
    for name in matching_copies(secrets, ids) {
        match secrets.delete_api_key(&name) {
            Ok(_) => {
                secrets.forget_binding(&name);
                removed.push(name);
            }
            Err(error) => tracing::warn!(name, %error, "relay token copy not removed"),
        }
    }
    removed
}

/// 끊은 결과.
#[derive(Debug)]
pub struct Disconnected {
    /// 보안 저장소에 토큰이 있었다.
    pub token_deleted: bool,
    /// 설정을 쓴 결과. 설정에 그 릴레이가 없었으면(토큰만 지움) `None`.
    pub written: Option<SettingsWritten>,
}

/// 연결 끊기: 이 릴레이가 `pipeline.relay` 면 `pipeline.mode` 를 `steps` 로(통합 처리였으면) 쓰고 `pipeline.relay` 를
/// 지우고, `pipeline.relays.<id>` 를 지운다(한 번의 쓰기, D-74 「연결 끊기」). 토큰은 설정보다 **먼저** 지운다 — 뒤에
/// 지우다 실패하면 설정에 릴레이가 없어 다시 끊을 때 사본을 찾지 못한다. 설정을 쓰지 못하면 토큰을 되돌린다. 기록은 설정을 쓴 뒤에 지운다. 없는
/// 릴레이여도 토큰은 지운다. 설정에 있는 릴레이는 꼴을 보지 않는다 — 이 규칙 전에 가져오기로 들어온 대문자·점 ID 도 지울 수 있어야 한다.
///
/// 게이트웨이로 쓰는 제공자(`api_key: keychain:relay-<id>`)는 지우지 않는다. 토큰이 없어지면 그 제공자는 키 없음이 되고
/// 화면이 그 제공자를 알린다([`gateway_users`]).
pub fn disconnect(
    target: &impl RelaySettings,
    relay_id: &str,
) -> Result<Disconnected, RelayLinkError> {
    let pipeline = target
        .stored_settings()
        .map_err(RelayLinkError::Read)?
        .set
        .config
        .pipeline
        .clone();
    let known = pipeline.relays.contains_key(relay_id);
    if !known && let Some(problem) = relay_id_problem(relay_id) {
        tracing::info!(problem, "relay id refused");
        return Err(RelayLinkError::RelayId(problem));
    }
    let id = relay_id;
    let mut changes = Vec::new();
    if pipeline.relay.as_deref() == Some(id) {
        if pipeline.mode == PipelineMode::Integrated {
            changes.push(set(
                KeyPath::parse("pipeline.mode"),
                json!(PipelineMode::Steps.as_str()),
            ));
        }
        changes.push(Change::RemoveKey {
            path: KeyPath::parse("pipeline.relay"),
        });
    }
    if known {
        changes.push(Change::RemoveKey {
            path: relay_path(id),
        });
    }
    let name = token_name(id);
    let previous = target.secrets().store().get(&name);
    let token_deleted = target
        .secrets()
        .delete_api_key(&name)
        .map_err(RelayLinkError::Secret)?;
    let written = if changes.is_empty() {
        None
    } else {
        match target.write_settings(Edit::Screen(Change::Batch(changes))) {
            Ok(written) => Some(written),
            Err(error) => return Err(put_back(target, id, previous, error)),
        }
    };
    // 토큰 → 설정 → 기록의 순서다(D-93 결정 3).
    target.secrets().forget_binding(&name);
    tracing::info!(relay = id, token_deleted, "relay disconnected");
    Ok(Disconnected {
        token_deleted,
        written,
    })
}

/// 이 릴레이의 토큰을 게이트웨이 키로 쓰는 제공자(`stt.providers.*`·`llm.providers.*` 의 `api_key: keychain:relay-<id>`).
/// 끊기 전에 화면이 「이 제공자는 키가 없어진다」를 보인다. `(stt|llm, 제공자 ID)`.
pub fn gateway_users(set: &talkloft_config::ConfigSet, id: &str) -> Vec<(&'static str, String)> {
    let reference = talkloft_config::SecretRef::Keychain(token_name(id));
    let stt = set
        .config
        .stt
        .providers
        .iter()
        .filter(|(_, p)| p.api_key.as_ref() == Some(&reference))
        .map(|(pid, _)| ("stt", pid.clone()));
    let llm = set
        .config
        .llm
        .providers
        .iter()
        .filter(|(_, p)| p.api_key.as_ref() == Some(&reference))
        .map(|(pid, _)| ("llm", pid.clone()));
    stt.chain(llm).collect()
}

/// `pipeline.relays.<id>` 의 키 경로. 점 경로를 다시 읽지 않고 칸으로 만든다 — 이 규칙 전에 들어온 점·대문자 ID 도 가리킨다.
fn relay_path(id: &str) -> KeyPath {
    KeyPath::root().key("pipeline").key("relays").key(id)
}

fn set(path: KeyPath, value: serde_json::Value) -> Change {
    Change::SetKey { path, value }
}

/// 연결·끊기가 거절하거나 실패한 까닭. 화면(데스크톱 `FieldError.code`)과 ffi(`TalkloftError`)가 [`RelayLinkError::code`]
/// 로 나눈다. 원래 글자(URI·토큰)는 싣지 않는다.
#[derive(Debug, thiserror::Error)]
pub enum RelayLinkError {
    /// 새로 쓸 릴레이 ID 가 꼴 밖이다(`pipeline.relays`, 코드 `relay_id`).
    #[error("{0}")]
    RelayId(&'static str),
    /// 연결 URI 를 읽지 못했다(코드 `relay_uri_<까닭>`).
    #[error("연결 링크를 읽지 못했습니다: {0}")]
    Uri(UriError),
    /// 릴레이 주소가 설정 검증의 규칙 밖이다(`pipeline.relays.<id>.base_url`, 코드 `invalid`).
    #[error("{problem}")]
    Address {
        relay: String,
        problem: &'static str,
    },
    #[error(transparent)]
    Read(SettingsReadError),
    #[error(transparent)]
    Secret(SecretError),
    #[error(transparent)]
    Write(SettingsWriteError),
    /// 이 토큰을 필수 `api_key` 로 쓰는 `deepgram`·`elevenlabs` 제공자의 주소가 새 서버가 아니다. 키를 지우면 설정이
    /// 검증에 걸리므로 아무것도 바꾸지 않는다(코드 `relay_key_required`).
    #[error(
        "STT 제공자 {}가 이 릴레이 토큰을 다른 주소의 필수 키로 사용합니다. 그 제공자의 `api_key`를 변경한 뒤 다시 연결하세요",
        .providers.join(", ")
    )]
    KeyRequired { providers: Vec<String> },
    /// 설정은 저장했지만 앱이 적용하지 못해 앞 구성을 계속 쓴다. 릴레이 토큰은 없다(코드 `relay_not_applied`).
    #[error(
        "설정은 저장했지만 앱에 적용하지 못해 릴레이 토큰을 넣지 않았습니다. 설정의 오류를 수정한 뒤 다시 연결하세요{}",
        .reason.as_ref().map(|r| format!(": {r}")).unwrap_or_default()
    )]
    NotApplied {
        reason: Option<AssemblyError>,
        keys_removed: Vec<(&'static str, String)>,
    },
    /// 설정은 적용됐는데 새 토큰을 넣지 못했다. 다시 연결한다.
    #[error("설정은 적용했지만 릴레이 토큰을 저장하지 못했습니다. 다시 연결하세요: {source}")]
    TokenNotStored {
        source: SecretError,
        keys_removed: Vec<(&'static str, String)>,
    },
    /// 설정을 쓰지 못했는데 앞 토큰으로 되돌리지도 못했다. 그 릴레이는 다시 연결해야 한다.
    #[error("설정을 쓰지 못했고 이전 릴레이 토큰을 복원하지 못했습니다: {0}")]
    Restore(SecretError),
}

impl RelayLinkError {
    /// 거절 코드(ffi `Config { code }` 와 같다). 읽기·보안 저장소·쓰기 실패는 `None` — 부르는 쪽이 그 오류 갈래로 옮긴다.
    pub fn code(&self) -> Option<&'static str> {
        Some(match self {
            Self::RelayId(_) => "relay_id",
            Self::Uri(error) => uri_code(error),
            Self::Address { .. } => "invalid",
            Self::KeyRequired { .. } => "relay_key_required",
            Self::NotApplied { .. } => "relay_not_applied",
            Self::Read(_)
            | Self::Secret(_)
            | Self::Write(_)
            | Self::Restore(_)
            | Self::TokenNotStored { .. } => return None,
        })
    }

    /// 거절한 칸의 키 경로(`pipeline.relays`, `pipeline.relays.<id>.base_url`, URI 는 빈 경로).
    pub fn key_path(&self) -> String {
        match self {
            Self::RelayId(_) => "pipeline.relays".to_owned(),
            Self::Address { relay, .. } => format!("pipeline.relays.{relay}.base_url"),
            Self::KeyRequired { providers } => providers
                .first()
                .map(|p| format!("stt.providers.{p}.api_key"))
                .unwrap_or_default(),
            _ => String::new(),
        }
    }
}

/// 연결 URI 를 읽지 못한 까닭의 코드(`relay_uri_<까닭>`).
pub fn uri_code(error: &UriError) -> &'static str {
    match error {
        UriError::Scheme => "relay_uri_scheme",
        UriError::Version => "relay_uri_version",
        UriError::NewerVersion(_) => "relay_uri_newer",
        UriError::Token => "relay_uri_token",
        UriError::BaseUrl => "relay_uri_address",
    }
}

#[cfg(test)]
mod tests;
