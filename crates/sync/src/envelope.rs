//! 행 ↔ 봉투(D-71 「종단간 암호화」, sync.md 「봉투」).
//!
//! 평문은 `{collection, key, updated_at, updated_by, deleted_at, position, body, schema}` JSON 이고,
//! XChaCha20-Poly1305 로 잠근다. 연관 데이터는 계정 ID·컬렉션·행 이름(키 HMAC)·키 판이라, 서버가 봉투를 다른 계정이나
//! 다른 행 자리로 옮기면 열리지 않는다.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use talkloft_store::{
    DeviceId, SETTINGS_SCHEMA_VERSION, SensitiveText, SettingsRow, SettingsTable, UnixMillis,
};
use talkloft_sync_proto::Envelope;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::key::SubKeys;
use crate::platform::{RandomSource, RandomUnavailable};
use crate::wire::{aad, decode, encode, encode_id};

/// 봉투의 평문. 테이블에 없는 열은 `null` 이다. 키와 본문이 사용자가 쓴 내용이라 놓을 때 지운다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct RowPlain {
    collection: String,
    key: String,
    updated_at: i64,
    updated_by: String,
    deleted_at: Option<i64>,
    position: Option<String>,
    /// 설정 DB `body` 열의 JSON 문자열 그대로.
    body: Option<String>,
    /// 설정 DB 스키마 판.
    schema: u32,
}

/// 판만 먼저 읽는다. 더 새 판의 평문은 모양이 다를 수 있어 전체를 읽기 전에 거른다.
#[derive(Deserialize)]
struct SchemaOnly {
    schema: u32,
}

/// 연 봉투.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// 받은 행. `device_id`·`created_at` 은 봉투에 없어 받은 판의 기기·시각으로 채운다
    /// ([`SettingsWrite::put_received`](talkloft_store::SettingsWrite::put_received) 는 있던 행의 것을 두므로 새 행에만 쓰인다).
    Row(SettingsRow),
    /// 이 앱보다 새 스키마 판의 행이다. 내용을 읽지 않았다.
    NewerSchema { found: u32 },
    /// 이 앱이 모르는 컬렉션이다(나중 판이 더한 것). 건너뛴다.
    UnknownCollection(String),
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("envelope is locked with key version {found}, this device has {have}")]
    KeyVersion { found: u32, have: u32 },
    /// 다른 키·다른 계정·다른 행 자리의 봉투이거나 암호문이 바뀌었다.
    #[error("envelope does not open with this sync key")]
    Undecryptable,
    #[error("envelope content is malformed: {0}")]
    Malformed(&'static str),
}

/// 행의 이름: HMAC-SHA256(HMAC 하위 키, 컬렉션 ‖ 자연 키)의 base64url. 같은 키면 모든 기기가 같은 이름을 낸다.
pub fn row_id(keys: &SubKeys, collection: &str, key: &str) -> String {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(&keys.mac).expect("HMAC takes any key length");
    mac.update(&aad(&[collection.as_bytes(), key.as_bytes()]));
    encode_id(&mac.finalize().into_bytes())
}

/// 행 하나를 봉투로 잠근다. `schema` 는 이 앱의 설정 DB 스키마 판이다.
pub fn seal(
    keys: &SubKeys,
    account_id: &str,
    row: &SettingsRow,
    rng: &mut impl RandomSource,
) -> Result<Envelope, RandomUnavailable> {
    let collection = row.table.name();
    let plain = RowPlain {
        collection: collection.to_owned(),
        key: row.key.clone(),
        updated_at: row.updated_at.0,
        updated_by: row.updated_by.to_string(),
        deleted_at: row.deleted_at.map(|t| t.0),
        position: row.position.clone(),
        body: row.body.as_ref().map(|b| b.expose().to_owned()),
        schema: SETTINGS_SCHEMA_VERSION,
    };
    let msg = zeroize::Zeroizing::new(serde_json::to_vec(&plain).expect("row serializes"));
    let row_id = row_id(keys, collection, &row.key);
    let mut nonce = [0u8; 24];
    rng.fill(&mut nonce)?;
    let ciphertext = XChaCha20Poly1305::new((&keys.enc).into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &msg,
                aad: &row_aad(account_id, collection, &row_id, keys.version),
            },
        )
        .expect("XChaCha20-Poly1305 encryption does not fail for in-memory rows");
    Ok(Envelope {
        row_id,
        collection: collection.to_owned(),
        key_version: keys.version,
        nonce: encode(&nonce),
        ciphertext: encode(&ciphertext),
    })
}

/// 봉투를 연다. 열린 평문이 봉투의 행 이름·컬렉션과 맞는지, 테이블 모양(`position`·`body` 유무)이 맞는지 본다.
pub fn open(keys: &SubKeys, account_id: &str, envelope: &Envelope) -> Result<Opened, OpenError> {
    if envelope.key_version != keys.version {
        return Err(OpenError::KeyVersion {
            found: envelope.key_version,
            have: keys.version,
        });
    }
    let nonce = decode(&envelope.nonce).map_err(|_| OpenError::Malformed("nonce base64"))?;
    if nonce.len() != 24 {
        return Err(OpenError::Malformed("nonce length"));
    }
    let ciphertext =
        decode(&envelope.ciphertext).map_err(|_| OpenError::Malformed("ciphertext base64"))?;
    let plain = zeroize::Zeroizing::new(
        XChaCha20Poly1305::new((&keys.enc).into())
            .decrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &ciphertext,
                    aad: &row_aad(
                        account_id,
                        &envelope.collection,
                        &envelope.row_id,
                        envelope.key_version,
                    ),
                },
            )
            .map_err(|_| OpenError::Undecryptable)?,
    );

    let SchemaOnly { schema } =
        serde_json::from_slice(&plain).map_err(|_| OpenError::Malformed("schema"))?;
    if schema > SETTINGS_SCHEMA_VERSION {
        return Ok(Opened::NewerSchema { found: schema });
    }
    let mut row: RowPlain =
        serde_json::from_slice(&plain).map_err(|_| OpenError::Malformed("row"))?;
    // 키를 가진 쪽이 다른 행의 평문을 이 행 이름으로 잠갔다면 여기서 드러난다.
    if row.collection != envelope.collection
        || row_id(keys, &row.collection, &row.key) != envelope.row_id
    {
        return Err(OpenError::Malformed("row id does not match the content"));
    }
    let Some(table) = SettingsTable::from_name(&row.collection) else {
        return Ok(Opened::UnknownCollection(std::mem::take(
            &mut row.collection,
        )));
    };
    if row.position.is_some() != table.has_position() || row.body.is_some() != table.has_body() {
        return Err(OpenError::Malformed("columns do not match the collection"));
    }
    let updated_by: DeviceId = row
        .updated_by
        .parse()
        .map_err(|_| OpenError::Malformed("updated_by"))?;
    Ok(Opened::Row(SettingsRow {
        table,
        // 꺼내는 칸은 옮긴다(사본을 남기지 않는다). 남은 평문은 놓을 때 지워진다.
        key: std::mem::take(&mut row.key),
        device_id: updated_by,
        created_at: UnixMillis(row.updated_at),
        updated_at: UnixMillis(row.updated_at),
        updated_by,
        deleted_at: row.deleted_at.map(UnixMillis),
        position: row.position.take(),
        body: row.body.take().map(SensitiveText::new),
    }))
}

fn row_aad(account_id: &str, collection: &str, row_id: &str, key_version: u32) -> Vec<u8> {
    aad(&[
        b"talkloft-sync/v1/row",
        account_id.as_bytes(),
        collection.as_bytes(),
        row_id.as_bytes(),
        &key_version.to_be_bytes(),
    ])
}

/// 시험이 더 새 판·다른 모양의 평문을 잠글 때 쓴다.
#[cfg(test)]
pub(crate) fn seal_raw(
    keys: &SubKeys,
    account_id: &str,
    collection: &str,
    row_id: &str,
    plain: &serde_json::Value,
    nonce: [u8; 24],
) -> Envelope {
    let ciphertext = XChaCha20Poly1305::new((&keys.enc).into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &serde_json::to_vec(plain).unwrap(),
                aad: &row_aad(account_id, collection, row_id, keys.version),
            },
        )
        .unwrap();
    Envelope {
        row_id: row_id.to_owned(),
        collection: collection.to_owned(),
        key_version: keys.version,
        nonce: encode(&nonce),
        ciphertext: encode(&ciphertext),
    }
}
