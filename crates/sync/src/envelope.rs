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
    DeviceId, HISTORY_SYNC_SCHEMA_VERSION, HistoryRow, HistoryTable, HistoryValues,
    SETTINGS_SCHEMA_VERSION, SensitiveText, SettingsRow, SettingsTable, SyncedCorrection,
    SyncedUtterance, UnixMillis,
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
    /// 그 컬렉션의 값 판: 설정 DB 컬렉션은 설정 DB 스키마 판, 기록 몫 컬렉션은 기록 값 판
    /// ([`HISTORY_SYNC_SCHEMA_VERSION`]).
    schema: u32,
}

/// 지운 행의 평문. [`RowPlain`] 과 같고 빈 칸을 적지 않는다. 읽는 쪽은 옛 앱도 없는 칸을 `null` 로 본다. 지운 때가 들어가는
/// 만큼 다른 칸이 줄지 않으면, 본문이 없는 짧은 용어는 지울수록 저장량이 는다.
#[derive(Serialize)]
struct DeletedPlain<'a> {
    collection: &'a str,
    key: &'a str,
    updated_at: i64,
    updated_by: &'a str,
    deleted_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<&'a str>,
    schema: u32,
}

impl RowPlain {
    fn to_json(&self) -> zeroize::Zeroizing<Vec<u8>> {
        let json = if self.deleted_at.is_some() {
            serde_json::to_vec(&DeletedPlain {
                collection: &self.collection,
                key: &self.key,
                updated_at: self.updated_at,
                updated_by: &self.updated_by,
                deleted_at: self.deleted_at,
                position: self.position.as_deref(),
                body: self.body.as_deref(),
                schema: self.schema,
            })
        } else {
            serde_json::to_vec(self)
        };
        zeroize::Zeroizing::new(json.expect("row serializes"))
    }
}

/// 기록 몫 행의 `body`(JSON). 동기화하는 열만 칸이 있다 — 트레이스 열과 선택 텍스트 열은 이 타입에 없어 실을 길이
/// 없다(D-71 「무엇을 동기화하는가」). 행을 만든 기기는 평문의 `updated_by` 다(기록 행은 만든 기기만 쓴다).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct DeviceBody {
    created_at: i64,
    name: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct UtteranceBody {
    created_at: i64,
    app_id: Option<String>,
    profile_id: Option<String>,
    raw_text: Option<String>,
    replaced_text: Option<String>,
    final_text: Option<String>,
    status: String,
    mode: Option<String>,
    output_mode: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct CorrectionBody {
    created_at: i64,
    utterance_id: String,
    corrected_text: String,
    source: String,
    edit_ops_json: Option<String>,
    use_as_example: bool,
}

/// 다시 봉하기(키 교체)에서 평문의 행 자리만 읽는다. 나머지 칸(더 새 판의 모양 포함)은 보지 않고 그대로 옮긴다.
#[derive(Deserialize, Zeroize, ZeroizeOnDrop)]
struct PlainPlace {
    collection: String,
    key: String,
    updated_at: i64,
    updated_by: String,
}

/// 봉투 평문의 판(`(updated_at, updated_by)`). 다시 봉하기가 같은 행의 옛 판·새 판 가운데 나중 것을 고를 때 쓴다 —
/// `merge::compare` 와 같은 순서다(기기 ID 는 ULID 라 글자 순서가 값 순서다).
pub type PlainStamp = (i64, String);

/// [`reseal`] 의 결과: 새 키로 잠근 봉투와 그 평문의 판.
#[derive(Debug)]
pub struct Resealed {
    pub envelope: Envelope,
    pub stamp: PlainStamp,
}

/// 봉투를 열어 행 자리가 맞는지 보고 평문의 판만 읽는다(나머지 칸은 보지 않는다).
pub fn peek_stamp(
    keys: &SubKeys,
    account_id: &str,
    envelope: &Envelope,
) -> Result<PlainStamp, OpenError> {
    if envelope.key_version != keys.version {
        return Err(OpenError::KeyVersion {
            found: envelope.key_version,
            have: keys.version,
        });
    }
    let plain = decrypt(keys, account_id, envelope)?;
    let mut place = place_of(keys, envelope, &plain)?;
    Ok((place.updated_at, std::mem::take(&mut place.updated_by)))
}

fn place_of(keys: &SubKeys, envelope: &Envelope, plain: &[u8]) -> Result<PlainPlace, OpenError> {
    let place: PlainPlace =
        serde_json::from_slice(plain).map_err(|_| OpenError::Malformed("row"))?;
    if place.collection != envelope.collection
        || row_id(keys, &place.collection, &place.key) != envelope.row_id
    {
        return Err(OpenError::Malformed("row id does not match the content"));
    }
    Ok(place)
}

/// 판만 먼저 읽는다. 더 새 판의 평문은 모양이 다를 수 있어 전체를 읽기 전에 거른다.
#[derive(Deserialize)]
struct SchemaOnly {
    schema: u32,
}

/// 연 봉투.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// 받은 기록 몫 행(작업 D). 값 목록 밖의 값(모르는 `status` 등)은 여기까지 오지 않는다 — 열 때
    /// [`OpenError::Malformed`] 다.
    History(HistoryRow),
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

/// 키 판의 확인 값: HMAC-SHA256(HMAC 하위 키, 칸("talkloft-sync/v1/key-check"))의 base64url. 키를 모르면 만들 수 없고
/// 키를 드러내지 않는다. 서버가 같은 키 교체를 다시 받았는지 가린다(D-79).
pub fn key_check(keys: &SubKeys) -> String {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(&keys.mac).expect("HMAC takes any key length");
    mac.update(&aad(&[b"talkloft-sync/v1/key-check"]));
    encode_id(&mac.finalize().into_bytes())
}

/// 옛 키 판의 봉투를 새 키 판으로 다시 봉한다(키 교체, D-79). 평문은 열어 행 자리(컬렉션·자연 키)만 읽고 바이트를
/// 그대로 새 키로 잠근다 — 이 앱이 모르는 더 새 판의 행이나 꺼진 몫의 행도 옮겨진다. 행 이름은 새 HMAC 키로 다시
/// 만든다. 옛 행 이름이 평문과 맞지 않으면(키를 가진 쪽이 바꿔치기한 봉투) [`OpenError::Malformed`].
pub fn reseal(
    old: &SubKeys,
    new: &SubKeys,
    account_id: &str,
    envelope: &Envelope,
    rng: &mut impl RandomSource,
) -> Result<Resealed, ResealError> {
    if envelope.key_version != old.version {
        return Err(ResealError::Open(OpenError::KeyVersion {
            found: envelope.key_version,
            have: old.version,
        }));
    }
    let plain = decrypt(old, account_id, envelope).map_err(ResealError::Open)?;
    let mut place = place_of(old, envelope, &plain).map_err(ResealError::Open)?;
    let new_row_id = row_id(new, &place.collection, &place.key);
    let mut nonce = [0u8; 24];
    rng.fill(&mut nonce).map_err(ResealError::Random)?;
    let ciphertext = XChaCha20Poly1305::new((&new.enc).into())
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &plain,
                aad: &row_aad(account_id, &place.collection, &new_row_id, new.version),
            },
        )
        .expect("XChaCha20-Poly1305 encryption does not fail for in-memory rows");
    Ok(Resealed {
        stamp: (place.updated_at, std::mem::take(&mut place.updated_by)),
        envelope: Envelope {
            row_id: new_row_id,
            collection: envelope.collection.clone(),
            key_version: new.version,
            nonce: encode(&nonce),
            ciphertext: encode(&ciphertext),
        },
    })
}

/// 지운 설정 행의 본문 자리에 두는 값. 본문이 있는 컬렉션은 봉투에 본문 칸이 있어야 옛 앱이 연다.
const NO_CONTENT: &str = "{}";

/// 지운 행에서 내용을 뺀 것. 살아 있는 행이면 `None` 이다. 판(시각과 기기)은 그대로라, 이미 그 행을 지운 기기는 받아도 제 것을
/// 그대로 둔다. 저장 한도를 넘은 계정이 자리를 비울 때만 쓴다.
pub(crate) fn without_content(row: &SettingsRow) -> Option<SettingsRow> {
    row.deleted_at?;
    let body = row.body.as_ref().map(|_| SensitiveText::new(NO_CONTENT));
    Some(SettingsRow {
        body,
        ..row.clone()
    })
}

/// [`without_content`] 와 같고 기록 몫이다. 받아쓴 글, 수정한 글, 앱과 프로필 이름을 뺀다.
pub(crate) fn history_without_content(row: &HistoryRow) -> Option<HistoryRow> {
    row.deleted_at?;
    let mut bare = row.clone();
    match &mut bare.values {
        HistoryValues::Device { .. } => {}
        HistoryValues::Utterance(u) => {
            u.app_id = None;
            u.profile_id = None;
            u.raw_text = None;
            u.replaced_text = None;
            u.final_text = None;
        }
        HistoryValues::Correction(c) => {
            c.corrected_text = SensitiveText::new("");
            c.edit_ops_json = None;
        }
    }
    Some(bare)
}

#[derive(Debug, thiserror::Error)]
pub enum ResealError {
    #[error(transparent)]
    Open(OpenError),
    #[error(transparent)]
    Random(RandomUnavailable),
}

fn decrypt(
    keys: &SubKeys,
    account_id: &str,
    envelope: &Envelope,
) -> Result<zeroize::Zeroizing<Vec<u8>>, OpenError> {
    let nonce = decode(&envelope.nonce).map_err(|_| OpenError::Malformed("nonce base64"))?;
    if nonce.len() != 24 {
        return Err(OpenError::Malformed("nonce length"));
    }
    let ciphertext =
        decode(&envelope.ciphertext).map_err(|_| OpenError::Malformed("ciphertext base64"))?;
    Ok(zeroize::Zeroizing::new(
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
    ))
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
    seal_plain(keys, account_id, collection, &plain, rng)
}

/// 기록 몫 행 하나를 봉투로 잠근다. `schema` 는 기록 값 판이고 `position` 은 없다.
pub fn seal_history(
    keys: &SubKeys,
    account_id: &str,
    row: &HistoryRow,
    rng: &mut impl RandomSource,
) -> Result<Envelope, RandomUnavailable> {
    let collection = row.table().name();
    let created_at = row.created_at.0;
    let text = |t: &Option<SensitiveText>| t.as_ref().map(|t| t.expose().to_owned());
    let body = zeroize::Zeroizing::new(
        match &row.values {
            HistoryValues::Device { name } => serde_json::to_string(&DeviceBody {
                created_at,
                name: name.clone(),
            }),
            HistoryValues::Utterance(u) => serde_json::to_string(&UtteranceBody {
                created_at,
                app_id: u.app_id.clone(),
                profile_id: u.profile_id.clone(),
                raw_text: text(&u.raw_text),
                replaced_text: text(&u.replaced_text),
                final_text: text(&u.final_text),
                status: u.status.as_str().to_owned(),
                mode: u.mode.map(|m| m.as_str().to_owned()),
                output_mode: u.output_mode.map(|m| m.as_str().to_owned()),
            }),
            HistoryValues::Correction(c) => serde_json::to_string(&CorrectionBody {
                created_at,
                utterance_id: c.utterance_id.to_string(),
                corrected_text: c.corrected_text.expose().to_owned(),
                source: c.source.as_str().to_owned(),
                edit_ops_json: text(&c.edit_ops_json),
                use_as_example: c.use_as_example,
            }),
        }
        .expect("history body serializes"),
    );
    let plain = RowPlain {
        collection: collection.to_owned(),
        key: row.id.clone(),
        updated_at: row.updated_at.0,
        updated_by: row.device_id.to_string(),
        deleted_at: row.deleted_at.map(|t| t.0),
        position: None,
        body: Some(body.to_string()),
        schema: HISTORY_SYNC_SCHEMA_VERSION,
    };
    seal_plain(keys, account_id, collection, &plain, rng)
}

fn seal_plain(
    keys: &SubKeys,
    account_id: &str,
    collection: &str,
    plain: &RowPlain,
    rng: &mut impl RandomSource,
) -> Result<Envelope, RandomUnavailable> {
    let msg = plain.to_json();
    let row_id = row_id(keys, collection, &plain.key);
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
    let plain = decrypt(keys, account_id, envelope)?;

    let SchemaOnly { schema } =
        serde_json::from_slice(&plain).map_err(|_| OpenError::Malformed("schema"))?;
    // 판은 컬렉션마다 다르다. 봉투의 컬렉션은 연관 데이터에 묶여 있어 복호화가 통과했으면 믿을 수 있다.
    let supported = if HistoryTable::from_name(&envelope.collection).is_some() {
        HISTORY_SYNC_SCHEMA_VERSION
    } else {
        SETTINGS_SCHEMA_VERSION
    };
    if schema > supported {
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
    if let Some(table) = HistoryTable::from_name(&row.collection) {
        return open_history(table, &mut row).map(Opened::History);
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

/// 기록 몫 평문을 행으로. 값 목록 밖의 값·정한 칸 밖의 칸·틀린 ID 는 [`OpenError::Malformed`] 다 — 그런 행을
/// 얹으면 이 기기의 기록 목록·통계 읽기가 그 행 하나로 깨진다(D-78).
fn open_history(table: HistoryTable, row: &mut RowPlain) -> Result<HistoryRow, OpenError> {
    const BAD: OpenError = OpenError::Malformed("history row");
    if row.position.is_some() {
        return Err(OpenError::Malformed("columns do not match the collection"));
    }
    let body = row
        .body
        .take()
        .map(zeroize::Zeroizing::new)
        .ok_or(OpenError::Malformed("columns do not match the collection"))?;
    let device_id: DeviceId = row
        .updated_by
        .parse()
        .map_err(|_| OpenError::Malformed("updated_by"))?;
    let canonical = |id: &str| {
        ulid_text(id).ok_or(BAD)?;
        Ok::<(), OpenError>(())
    };
    canonical(&row.key)?;
    let text = |t: &mut Option<String>| t.take().map(SensitiveText::new);
    let (created_at, values) = match table {
        HistoryTable::Device => {
            let mut b: DeviceBody = serde_json::from_str(&body).map_err(|_| BAD)?;
            // 기기 행은 그 기기만 쓰므로 행 ID 가 곧 쓴 기기다.
            if row.key != row.updated_by {
                return Err(BAD);
            }
            (
                b.created_at,
                HistoryValues::Device {
                    name: std::mem::take(&mut b.name),
                },
            )
        }
        HistoryTable::Utterance => {
            let mut b: UtteranceBody = serde_json::from_str(&body).map_err(|_| BAD)?;
            let status = b.status.parse().map_err(|_| BAD)?;
            let mode = b
                .mode
                .as_deref()
                .map(str::parse)
                .transpose()
                .map_err(|_| BAD)?;
            let output_mode = b
                .output_mode
                .as_deref()
                .map(str::parse)
                .transpose()
                .map_err(|_| BAD)?;
            (
                b.created_at,
                HistoryValues::Utterance(SyncedUtterance {
                    app_id: b.app_id.take(),
                    profile_id: b.profile_id.take(),
                    raw_text: text(&mut b.raw_text),
                    replaced_text: text(&mut b.replaced_text),
                    final_text: text(&mut b.final_text),
                    status,
                    mode,
                    output_mode,
                }),
            )
        }
        HistoryTable::Correction => {
            let mut b: CorrectionBody = serde_json::from_str(&body).map_err(|_| BAD)?;
            let utterance_id = ulid_text(&b.utterance_id)
                .and_then(|_| b.utterance_id.parse().ok())
                .ok_or(BAD)?;
            let source = b.source.parse().map_err(|_| BAD)?;
            (
                b.created_at,
                HistoryValues::Correction(SyncedCorrection {
                    utterance_id,
                    corrected_text: SensitiveText::new(std::mem::take(&mut b.corrected_text)),
                    source,
                    edit_ops_json: text(&mut b.edit_ops_json),
                    use_as_example: b.use_as_example,
                }),
            )
        }
    };
    Ok(HistoryRow {
        id: std::mem::take(&mut row.key),
        device_id,
        created_at: UnixMillis(created_at),
        updated_at: UnixMillis(row.updated_at),
        deleted_at: row.deleted_at.map(UnixMillis),
        values,
    })
}

/// 정규 ULID 글자(대문자 26자)인가. 소문자도 읽히는 ULID 를 그대로 받으면 같은 행이 두 키가 된다.
fn ulid_text(id: &str) -> Option<()> {
    let parsed: DeviceId = id.parse().ok()?;
    (parsed.to_string() == id).then_some(())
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

/// 시험이 봉투의 평문을 그대로 볼 때 쓴다(기록 몫에 트레이스·선택 텍스트 칸이 없는지).
#[cfg(test)]
pub(crate) fn open_plain(
    keys: &SubKeys,
    account_id: &str,
    envelope: &Envelope,
) -> serde_json::Value {
    let plain = XChaCha20Poly1305::new((&keys.enc).into())
        .decrypt(
            XNonce::from_slice(&decode(&envelope.nonce).unwrap()),
            Payload {
                msg: &decode(&envelope.ciphertext).unwrap(),
                aad: &row_aad(
                    account_id,
                    &envelope.collection,
                    &envelope.row_id,
                    envelope.key_version,
                ),
            },
        )
        .unwrap();
    serde_json::from_slice(&plain).unwrap()
}
