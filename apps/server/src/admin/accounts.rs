//! 계정·초대·기기 API(D-91 「관리자 콘솔」). 링크·코드·토큰은 만든 응답에 한 번만 싣고, 감사 로그에는 한 일·대상
//! ID·결과만 남긴다. 기기는 늘 계정 ID 와 함께 찾는다 — 다른 계정의 기기 ID 는 없는 것이다.

use std::collections::HashMap;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use talkloft_sync_proto::path;
use talkloft_sync_server::db::{
    Access, AccountInfo, AccountLimits, DeviceRow, Error, InviteInfo, NewInvite, UsageCounts,
};
use talkloft_sync_server::{Db, now_ms};

use super::usage::{Month, Used, limits_json, usage_json};
use super::{AdminError, AdminJson, Shared, audited, blocking};
use crate::qr::qr_path;
use crate::{invite_link, invite_ttl_ms, is_link_base, link_base, relay_link};

pub(super) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/accounts", get(list).post(create_account))
        .route("/api/invites", post(create_invite))
        .route("/api/invites/{id}/delete", post(delete_invite))
        .route("/api/accounts/{id}/update", post(update_account))
        .route("/api/accounts/{id}/recovery-invite", post(recovery_invite))
        .route("/api/accounts/{id}/delete", post(delete_account))
        .route(
            "/api/accounts/{id}/relay-devices",
            post(create_relay_device),
        )
        .route(
            "/api/accounts/{id}/devices/{device}/move",
            post(move_device),
        )
        .route(
            "/api/accounts/{id}/devices/{device}/revoke",
            post(revoke_device),
        )
}

/// 저장소의 거절을 API 의 오류로.
fn refused(error: Error) -> AdminError {
    let (status, code) = match &error {
        Error::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        Error::BadName => (StatusCode::UNPROCESSABLE_ENTITY, "bad_name"),
        Error::NotRelayDevice => (StatusCode::UNPROCESSABLE_ENTITY, "not_relay_device"),
        _ => return AdminError::internal(error),
    };
    AdminError::new(status, code)
}

fn ttl(days: u32) -> Result<i64, AdminError> {
    invite_ttl_ms(days)
        .ok_or_else(|| AdminError::new(StatusCode::UNPROCESSABLE_ENTITY, "bad_expiry"))
}

/// 링크의 앞부분. 없으면 아무것도 만들기 전에 거절한다.
fn public_base(console: &Shared) -> Result<String, AdminError> {
    link_base(console.server.options.public_url.as_deref())
        .filter(|base| is_link_base(base))
        .map(str::to_owned)
        .ok_or_else(|| AdminError::new(StatusCode::CONFLICT, "no_public_url"))
}

/// 꺼진 역할의 링크는 기기에서 404 라 만들지 않는다. 명령 줄은 이 검사를 하지 않는다.
fn require_role(on: bool) -> Result<(), AdminError> {
    on.then_some(())
        .ok_or_else(|| AdminError::new(StatusCode::CONFLICT, "role_off"))
}

/// 링크와 그 QR.
fn link_reply(link: String) -> Result<Value, AdminError> {
    let (size, d) = qr_path(&link).ok_or_else(|| AdminError::internal("link too long for a QR"))?;
    Ok(json!({ "link": link, "qr": { "size": size, "path": d } }))
}

fn account(db: &Db, id: &str) -> Result<AccountInfo, AdminError> {
    db.accounts()
        .map_err(refused)?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| AdminError::new(StatusCode::NOT_FOUND, "not_found"))
}

/// `devices` 는 해제하지 않은 기기다.
fn account_json(
    a: AccountInfo,
    devices: Vec<DeviceRow>,
    mut used: Used,
    limits: &AccountLimits,
) -> Value {
    let mut sum = UsageCounts::default();
    let devices: Vec<Value> = devices
        .into_iter()
        .map(|d| {
            let access = match d.access {
                Access::Full => "full",
                Access::Relay => "relay",
            };
            let used = used.take(&d.id);
            sum.add(&used);
            json!({ "id": d.id, "name": d.name, "access": access,
                "connected_at": d.connected_at, "last_seen_at": d.last_seen_at,
                "usage": usage_json(&used) })
        })
        .collect();
    let gone = used.rest();
    sum.add(&gone);
    let mut usage = usage_json(&sum);
    usage["gone"] = usage_json(&gone);
    json!({
        "id": a.id,
        "name": a.name,
        "created_at": a.created_at,
        "relay_enabled": a.relay_enabled,
        "has_recovery_key": a.has_recovery_key,
        "rows": a.rows,
        "storage_bytes": a.storage_bytes,
        "last_seen_at": a.last_seen_at,
        "usage": usage,
        "limits": limits_json(limits),
        "devices": devices,
    })
}

fn invite_json(i: InviteInfo, now: i64) -> Value {
    let kind = if i.recover_account_id.is_some() {
        "recover"
    } else {
        "new"
    };
    json!({
        "id": i.id,
        "kind": kind,
        "account_name": i.account_name,
        "note": i.note,
        "relay_enabled": i.relay_enabled,
        "recover_account_id": i.recover_account_id,
        "expires_at": i.expires_at,
        "expired": i.expires_at <= now,
    })
}

async fn list(State(console): State<Shared>) -> Result<Json<Value>, AdminError> {
    blocking(move || {
        let db = &console.server.db;
        let month = Month::now();
        let mut used = Used::by_account(db, &month).map_err(refused)?;
        let mut limits = db.all_limits().map_err(refused)?;
        let mut devices: HashMap<String, Vec<DeviceRow>> = HashMap::new();
        for device in db.all_devices(None).map_err(refused)? {
            if device.revoked_at.is_none() {
                let of = devices.entry(device.account_id.clone()).or_default();
                of.push(device);
            }
        }
        let accounts: Vec<Value> = db
            .accounts()
            .map_err(refused)?
            .into_iter()
            .map(|a| {
                let devices = devices.remove(&a.id).unwrap_or_default();
                let used = used.remove(&a.id).unwrap_or_default();
                let limits = limits.remove(&a.id).unwrap_or_default();
                account_json(a, devices, used, &limits)
            })
            .collect();
        let now = now_ms();
        let invites: Vec<Value> = db
            .invites()
            .map_err(refused)?
            .into_iter()
            .filter(|i| i.used_at.is_none())
            .map(|i| invite_json(i, now))
            .collect();
        Ok(Json(
            json!({ "accounts": accounts, "invites": invites, "resets_at": month.resets_at }),
        ))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateInvite {
    account_name: String,
    relay_enabled: bool,
    expires_in_days: u32,
}

async fn create_invite(
    State(console): State<Shared>,
    AdminJson(body): AdminJson<CreateInvite>,
) -> Result<Json<Value>, AdminError> {
    audited("invite_create", "-".to_owned(), move |target| {
        require_role(console.server.options.roles.sync)?;
        let ttl_ms = ttl(body.expires_in_days)?;
        let base = public_base(&console)?;
        // 저장소는 빈 이름을 메모로 채우지만 콘솔의 초대는 이름을 받는다.
        if body.account_name.trim().is_empty() {
            return Err(refused(Error::BadName));
        }
        let new = NewInvite {
            account_name: &body.account_name,
            note: "",
            relay_enabled: body.relay_enabled,
            ttl_ms,
        };
        let (info, code) = console
            .server
            .db
            .create_invite(now_ms(), &new)
            .map_err(refused)?;
        let mut reply = link_reply(invite_link(&base, path::INVITE_LINK_PREFIX, &code))?;
        reply["id"] = json!(info.id);
        reply["expires_at"] = json!(info.expires_at);
        *target = info.id;
        Ok(reply)
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

async fn delete_invite(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(Empty {}): AdminJson<Empty>,
) -> Result<StatusCode, AdminError> {
    audited("invite_delete", id.clone(), move |_| {
        console.server.db.delete_invite(&id).map_err(refused)
    })
    .await
    .map(|()| StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateAccount {
    name: String,
    relay_enabled: bool,
}

async fn create_account(
    State(console): State<Shared>,
    AdminJson(body): AdminJson<CreateAccount>,
) -> Result<Json<Value>, AdminError> {
    audited("account_create", "-".to_owned(), move |target| {
        let id = console
            .server
            .db
            .create_account(&body.name, body.relay_enabled, now_ms())
            .map_err(refused)?;
        target.clone_from(&id);
        Ok(id)
    })
    .await
    .map(|id| Json(json!({ "id": id })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateAccount {
    name: Option<String>,
    relay_enabled: Option<bool>,
}

async fn update_account(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(body): AdminJson<UpdateAccount>,
) -> Result<StatusCode, AdminError> {
    audited("account_update", id.clone(), move |_| {
        let db = &console.server.db;
        account(db, &id)?;
        // 이름을 먼저 바꾼다. 이름이 틀리면 아무것도 바뀌지 않는다.
        if let Some(name) = &body.name {
            db.rename_account(&id, name).map_err(refused)?;
        }
        if let Some(enabled) = body.relay_enabled {
            db.set_relay_enabled(&id, enabled).map_err(refused)?;
        }
        Ok(())
    })
    .await
    .map(|()| StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecoveryInvite {
    expires_in_days: u32,
}

async fn recovery_invite(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(body): AdminJson<RecoveryInvite>,
) -> Result<Json<Value>, AdminError> {
    audited("recovery_invite_create", id.clone(), move |_| {
        require_role(console.server.options.roles.sync)?;
        let ttl_ms = ttl(body.expires_in_days)?;
        let base = public_base(&console)?;
        let db = &console.server.db;
        if !account(db, &id)?.has_recovery_key {
            return Err(AdminError::new(StatusCode::CONFLICT, "no_recovery_key"));
        }
        let (_, code) = db
            .create_recovery_invite(&id, now_ms(), ttl_ms, "")
            .map_err(refused)?;
        link_reply(invite_link(&base, path::RECOVER_LINK_PREFIX, &code))
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteAccount {
    confirm_name: String,
}

async fn delete_account(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(body): AdminJson<DeleteAccount>,
) -> Result<StatusCode, AdminError> {
    audited("account_delete", id.clone(), move |_| {
        let db = &console.server.db;
        if account(db, &id)?.name != body.confirm_name.trim() {
            return Err(AdminError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "name_mismatch",
            ));
        }
        db.delete_account(&id).map_err(refused)
    })
    .await
    .map(|()| StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRelayDevice {
    name: String,
}

/// 기기 ID 는 계정 안에서만 유일해, 감사 줄의 대상은 `<계정>/<기기>` 다.
fn device_target(account: &str, device: &str) -> String {
    format!("{account}/{device}")
}

async fn create_relay_device(
    State(console): State<Shared>,
    Path(id): Path<String>,
    AdminJson(body): AdminJson<CreateRelayDevice>,
) -> Result<Json<Value>, AdminError> {
    let target = device_target(&id, "-");
    audited("relay_device_create", target, move |target| {
        require_role(console.server.options.roles.relay)?;
        let base = public_base(&console)?;
        let (device, token) = console
            .server
            .db
            .create_relay_device(&id, &body.name, now_ms())
            .map_err(refused)?;
        *target = device_target(&id, &device);
        let link =
            relay_link(&base, &token).ok_or_else(|| AdminError::internal("unusable public URL"))?;
        let mut reply = link_reply(link)?;
        reply["device_id"] = json!(device);
        Ok(reply)
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveDevice {
    to_account: String,
}

async fn move_device(
    State(console): State<Shared>,
    Path((id, device)): Path<(String, String)>,
    AdminJson(body): AdminJson<MoveDevice>,
) -> Result<StatusCode, AdminError> {
    let target = device_target(&id, &device);
    audited("device_move", target, move |target| {
        console
            .server
            .db
            .move_relay_device(&id, &device, &body.to_account)
            .map_err(refused)?;
        // 확인하지 않은 본문 값은 감사 줄에 남기지 않는다. 옮긴 뒤에야 계정 ID 다.
        *target = format!("{target}>{}", body.to_account);
        Ok(())
    })
    .await
    .map(|()| StatusCode::NO_CONTENT)
}

async fn revoke_device(
    State(console): State<Shared>,
    Path((id, device)): Path<(String, String)>,
    AdminJson(Empty {}): AdminJson<Empty>,
) -> Result<Json<Value>, AdminError> {
    let target = device_target(&id, &device);
    audited("device_revoke", target, move |_| {
        let db = &console.server.db;
        let access = db
            .all_devices(Some(&id))
            .map_err(refused)?
            .into_iter()
            .find(|d| d.id == device && d.revoked_at.is_none())
            .map(|d| d.access)
            .ok_or_else(|| AdminError::new(StatusCode::NOT_FOUND, "not_found"))?;
        db.revoke(&id, &device, now_ms()).map_err(refused)?;
        // 동기화 기기만 동기화 키를 가진 적이 있다.
        Ok(access == Access::Full)
    })
    .await
    .map(|advised| Json(json!({ "key_rotation_advised": advised })))
}
