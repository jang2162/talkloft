//! 릴레이 설정 API(D-91 「릴레이 설정과 API 키」). 키는 받기만 하고, 어떤 답에도 키 값·키 참조·파일 경로가 없다.
//! 감사 줄의 대상은 역할과 개수까지다 — 항목 ID 는 운영자가 적는 글이다.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use secrecy::SecretString;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use talkloft_config::config_file::{LlmProviderConfig, LlmProviderType, SttProviderConfig};
use talkloft_llm::{LlmCheck, SttCheck, check_connection, check_llm};
use talkloft_relay_proto::{Destination, UpstreamRole, UpstreamStatus};

use super::{AdminError, AdminJson, Shared, audited, blocking, state_of};
use crate::relay_store::{
    Draft, DraftEntry, KeyChange, RelayStore, RelayView, SaveError, SavedKey, ViewEntry,
};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/relay", get(read))
        .route("/api/relay/save", post(save))
        .route("/api/relay/restore", post(restore))
        .route("/api/relay/test", post(test))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Key {
    None {},
    Keep {},
    Set { value: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    #[serde(default)]
    previous_id: Option<String>,
    settings: Map<String, Value>,
    #[serde(default)]
    allow_cloud: bool,
    key: Key,
}

impl From<Entry> for DraftEntry {
    fn from(entry: Entry) -> Self {
        Self {
            id: entry.id,
            previous_id: entry.previous_id,
            settings: entry.settings,
            allow_cloud: entry.allow_cloud,
            key: match entry.key {
                Key::None {} => KeyChange::None,
                Key::Keep {} => KeyChange::Keep,
                Key::Set { value } => KeyChange::Set(SecretString::from(value)),
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    revision: String,
    stt: Vec<Entry>,
    llm: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Restore {
    revision: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Stt,
    Llm,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    role: Role,
    entry: Entry,
}

fn store(console: &Shared) -> Result<Arc<RelayStore>, AdminError> {
    console
        .server
        .relay
        .clone()
        .ok_or_else(|| AdminError::new(StatusCode::NOT_FOUND, "relay_off"))
}

fn refused(error: SaveError) -> AdminError {
    let (status, code, problems) = match error {
        SaveError::Stale => (StatusCode::CONFLICT, "stale", Vec::new()),
        SaveError::NotEditable => (StatusCode::CONFLICT, "not_editable", Vec::new()),
        SaveError::NoPrevious => (StatusCode::CONFLICT, "no_previous", Vec::new()),
        SaveError::KeyRequired(at) => (StatusCode::UNPROCESSABLE_ENTITY, "key_required", at),
        SaveError::CloudNotConfirmed(at) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "cloud_not_confirmed", at)
        }
        SaveError::Invalid(why) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid", why),
        SaveError::MissingKeys(at) => (StatusCode::UNPROCESSABLE_ENTITY, "missing_key", at),
        SaveError::Io(e) => return AdminError::internal(e),
    };
    AdminError {
        status,
        code,
        problems,
    }
}

fn entry_json(e: ViewEntry) -> Value {
    let key = match e.key {
        SavedKey::None => "none",
        SavedKey::Saved => "saved",
        SavedKey::Server => "server",
    };
    let status = match e.status {
        UpstreamStatus::Up => "up",
        UpstreamStatus::Down => "down",
        UpstreamStatus::Unchecked => "unchecked",
    };
    let (cloud, vendor) = match e.place.destination {
        Destination::Cloud { vendor } => (true, Some(vendor)),
        Destination::OwnServer => (false, None),
    };
    json!({
        "id": e.id,
        "settings": e.settings,
        "allow_cloud": e.allow_cloud,
        "key": key,
        "place": {
            "host": e.place.host,
            "cloud": cloud,
            "vendor": vendor,
            "by_name": by_name(&e.place.host),
        },
        "status": status,
    })
}

/// IP·`localhost` 가 아닌 호스트인가. `host` 는 포트가 붙을 수 있다.
fn by_name(host: &str) -> bool {
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => host.split(':').next().unwrap_or(host),
    };
    !host.eq_ignore_ascii_case("localhost") && host.parse::<IpAddr>().is_err()
}

fn view_json(view: RelayView) -> Value {
    let (state, problems) = state_of(view.state);
    let entries = |list: Vec<ViewEntry>| list.into_iter().map(entry_json).collect::<Vec<_>>();
    json!({
        "revision": view.revision,
        "state": state,
        "problems": problems,
        "editable": view.editable,
        "previous": view.previous.map(|(stt, llm)| json!({ "stt": stt, "llm": llm })),
        "stt": entries(view.stt),
        "llm": entries(view.llm),
    })
}

async fn read(State(console): State<Shared>) -> Result<Json<Value>, AdminError> {
    let relay = store(&console)?;
    blocking(move || Ok(Json(view_json(relay.view())))).await
}

fn counts(stt: usize, llm: usize) -> String {
    format!("stt={stt},llm={llm}")
}

async fn save(
    State(console): State<Shared>,
    AdminJson(body): AdminJson<Save>,
) -> Result<Json<Value>, AdminError> {
    let relay = store(&console)?;
    let target = counts(body.stt.len(), body.llm.len());
    audited("relay.save", target, move |_| {
        let draft = Draft {
            revision: body.revision,
            stt: body.stt.into_iter().map(Into::into).collect(),
            llm: body.llm.into_iter().map(Into::into).collect(),
        };
        relay.save(draft).map_err(refused)?;
        Ok(Json(view_json(relay.view())))
    })
    .await
}

async fn restore(
    State(console): State<Shared>,
    AdminJson(body): AdminJson<Restore>,
) -> Result<Json<Value>, AdminError> {
    let relay = store(&console)?;
    audited("relay.restore", "-".to_owned(), move |target| {
        relay.restore(&body.revision).map_err(refused)?;
        let view = relay.view();
        *target = counts(view.stt.len(), view.llm.len());
        Ok(Json(view_json(view)))
    })
    .await
}

async fn test(
    State(console): State<Shared>,
    AdminJson(body): AdminJson<Test>,
) -> Result<Json<Value>, AdminError> {
    let relay = store(&console)?;
    let timeout = console.test_timeout;
    let (role, target) = match body.role {
        Role::Stt => (UpstreamRole::Stt, "stt"),
        Role::Llm => (UpstreamRole::Llm, "llm"),
    };
    let runtime = tokio::runtime::Handle::current();
    // 요청이 끊겨도 보낸 시험의 감사 줄이 남게 블로킹 일 안에서 기다린다. 저장 잠금은 키를 정하는 동안만 쥔다.
    audited("relay.test", target.to_owned(), move |_| {
        let started = Instant::now();
        let code = match relay.resolve_draft(role, body.entry.into()) {
            Ok((settings, key)) => runtime.block_on(check(role, settings, key, timeout))?,
            Err(SaveError::MissingKeys(_)) => "missing_key",
            Err(e) => return Err(refused(e)),
        };
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(Json(json!({
            "ok": code == "connected",
            "code": code,
            "elapsed_ms": elapsed_ms,
        })))
    })
    .await
}

/// 요청 하나를 보내고 답을 코드로. 코드에는 주소·키·응답 본문이 없다.
async fn check(
    role: UpstreamRole,
    mut settings: Map<String, Value>,
    key: Option<SecretString>,
    timeout: Duration,
) -> Result<&'static str, AdminError> {
    settings.remove("id");
    settings.remove("allow_cloud");
    let settings = Value::Object(settings);
    let code = match role {
        UpstreamRole::Stt => {
            let config: SttProviderConfig = serde_json::from_value(settings)
                .map_err(|e| AdminError::internal(format!("{:?}", e.classify())))?;
            match tokio::time::timeout(timeout, check_connection(&config, None, key)).await {
                Err(_) => "unreachable",
                Ok(SttCheck::Connected(_)) => "connected",
                Ok(SttCheck::AuthFailed(_)) => "auth_failed",
                Ok(SttCheck::NotFound) => "not_found",
                Ok(SttCheck::ConnectFailed | SttCheck::TimedOut) => "unreachable",
                Ok(SttCheck::MalformedResponse) => "bad_response",
                Ok(SttCheck::MissingKey) => "missing_key",
                Ok(SttCheck::ServerError(_) | SttCheck::InvalidAddress) => "failed",
            }
        }
        UpstreamRole::Llm => {
            let config: LlmProviderConfig = serde_json::from_value(settings)
                .map_err(|e| AdminError::internal(format!("{:?}", e.classify())))?;
            // `check_llm` 은 키가 없는 것도 인증 실패로 낸다. 화면이 키를 넣으라고 알리게 먼저 가른다.
            if config.kind == LlmProviderType::Anthropic && key.is_none() {
                return Ok("missing_key");
            }
            match check_llm(&config, key, timeout).await {
                LlmCheck::Connected => "connected",
                LlmCheck::Unrecognized => "bad_response",
                LlmCheck::AuthFailed => "auth_failed",
                LlmCheck::ModelNotFound => "not_found",
                LlmCheck::Unreachable => "unreachable",
                LlmCheck::Failed { .. } | LlmCheck::InvalidConfig => "failed",
            }
        }
    };
    Ok(code)
}
