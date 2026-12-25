//! 동기화 클라이언트(`talkloft-sync`)와 서버(`talkloft-sync-server`)가 함께 쓰는 와이어 타입(D-71 「프로토콜」).
//! 모양과 뜻은 docs/guides/design/sync.md 「프로토콜」이 원본이다.
//!
//! 여기에는 암호화도 합치기도 없다. 서버는 봉투를 열지 못하고, 행의 이름도 동기화 키로 만든 HMAC(`row_id`)으로만
//! 안다. 이진 값(논스·암호문·솔트)은 표준 base64(채움 있음) 문자열이다.

use serde::{Deserialize, Serialize};

/// 프로토콜 판. 요청·응답마다 싣는다. 모르는 판의 요청은 서버가 거절하고, 클라이언트는 앱을 올리라고 알린다.
pub const PROTOCOL_VERSION: u32 = 1;

/// 한 요청에 싣는 행(푸시) 또는 한 쪽에 받는 행(풀)의 상한. 서버는 이보다 큰 `limit` 을 이 값으로 줄인다.
pub const MAX_ROWS_PER_REQUEST: u32 = 500;

/// 봉투 하나의 `ciphertext`(base64 글자 수) 상한. 서버는 이보다 큰 봉투가 든 푸시를 통째로 거절한다(413).
/// 설정 행 하나는 이보다 훨씬 작다. 요청 본문의 상한은 이 값 × [`MAX_ROWS_PER_REQUEST`] 에 여유를 더한 것이다.
pub const MAX_CIPHERTEXT_CHARS: usize = 256 * 1024;

/// 푸시 요청 본문(바이트)의 상한: 꽉 찬 푸시 한 번(행 수 상한 × 봉투 상한)에 겉 JSON 여유를 더한 것. 클라이언트는
/// 행 수로만 쪽을 나누므로 이보다 작으면 정상 푸시가 413 으로 영영 막힌다. 이 큰 상한은 인증된 푸시에만 건다.
pub const MAX_PUSH_BODY_BYTES: usize =
    MAX_ROWS_PER_REQUEST as usize * (MAX_CIPHERTEXT_CHARS + 1024);

/// 풀 한 쪽에 싣는 봉투의 크기(글자 수) 상한. 넘으면 행 수가 `limit` 에 못 미쳐도 쪽을 나누고 `has_more` 로 알린다.
/// 보통의 봉투는 꽉 찬 쪽(500행)도 이보다 훨씬 작다.
pub const MAX_PAGE_CHARS: usize = 16 * 1024 * 1024;

/// 푸시 밖의 모든 요청 본문(바이트)의 상한. 인증 없는 연결 주소도 이것이라, 누구나 큰 본문으로 서버 메모리를
/// 채우지 못한다. 가장 큰 것은 복구본(칸마다 1 KiB 이하)이다.
pub const MAX_SMALL_BODY_BYTES: usize = 16 * 1024;

/// `row_id`·`collection`·기기 ID·기기 이름의 글자 수 상한. 서버가 이보다 긴 값을 거절한다(400).
pub const MAX_ROW_ID_CHARS: usize = 128;
pub const MAX_COLLECTION_CHARS: usize = 64;
pub const MAX_DEVICE_ID_CHARS: usize = 64;
pub const MAX_DEVICE_NAME_CHARS: usize = 100;

/// 서버 순번. 계정마다 1부터 늘어난다. 0 은 「아무것도 받지 않음」이다.
pub type Seq = u64;

/// 행 하나의 암호문. 서버는 계정마다 `row_id` 하나에 마지막으로 받은 봉투 하나만 둔다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    /// 행의 이름: HMAC-SHA256(키, 컬렉션 ‖ 자연 키)의 base64url(채움 없음). 자연 키는 서버에 가지 않는다.
    pub row_id: String,
    /// 컬렉션 이름(`settings_document`, `profile`, `vocabulary_term`, `replacement`). 연관 데이터에 들어가므로
    /// 서버가 바꾸면 봉투가 열리지 않는다.
    pub collection: String,
    /// 이 봉투를 잠근 동기화 키의 판(키 교체 대비, 1부터).
    pub key_version: u32,
    /// XChaCha20-Poly1305 논스 24바이트(base64).
    pub nonce: String,
    /// 암호문과 태그(base64).
    pub ciphertext: String,
}

/// 푸시 요청: 이 기기에서 바뀐 행들.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushRequest {
    pub protocol: u32,
    pub rows: Vec<PushRow>,
}

/// 올릴 행 하나와 「내가 마지막으로 본 그 행의 순번」.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushRow {
    /// 서버에서 그 행을 본 적이 없으면 `None`. 서버는 그 행의 지금 순번이 이것과 같을 때만(없으면 `None` 일 때만)
    /// 받는다 — 행 단위 비교 후 교체.
    pub base_seq: Option<Seq>,
    pub envelope: Envelope,
    /// 키 교체(sync.md 「키 교체」)에서 옛 키 판으로 잠긴 같은 행의 이름. 서버는 이 행을 받을 때 같은 트랜잭션에서
    /// 그 이름의 봉투를 지운다(그 봉투의 키 판이 이 봉투보다 낮을 때만). 평소 푸시에는 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
}

/// 푸시 응답. 요청의 행마다 받음 또는 거절 하나가 있다. 행은 서로 따로 판정한다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushResponse {
    pub protocol: u32,
    pub accepted: Vec<Accepted>,
    pub rejected: Vec<Rejected>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accepted {
    pub row_id: String,
    /// 서버가 이 봉투에 매긴 새 순번.
    pub seq: Seq,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rejected {
    pub row_id: String,
    /// 그 행의 서버 쪽 지금 순번. 클라이언트는 먼저 풀로 그 판을 받아 합친 뒤 다시 올린다.
    pub current_seq: Option<Seq>,
}

/// 풀 요청: `since` 보다 큰 순번의 봉투.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullRequest {
    pub protocol: u32,
    pub since: Seq,
    pub limit: u32,
}

/// 풀 응답 한 쪽. 행은 순번 오름차순이다. 서버는 행마다 마지막 봉투만 두므로 덮인 옛 순번은 오지 않는다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullResponse {
    pub protocol: u32,
    pub rows: Vec<PulledRow>,
    /// 더 받을 쪽이 있으면 `true`. 다음 요청의 `since` 는 이 쪽 마지막 행의 순번이다.
    pub has_more: bool,
    /// 서버가 그 계정에 마지막으로 매긴 순번(`account.last_seq`). 기기가 이미 받은 순번보다 작으면 서버가 백업·스냅숏에서
    /// 되돌려진 것이다(sync.md 「되감긴 서버」). 1판 배포 전에 더한 칸이라 판을 올리지 않았다.
    pub last_seq: Seq,
    /// 그 계정의 지금 동기화 키 판(`account.key_version`). 기기가 가진 키 판보다 크면 다른 기기가 키를 바꾼 것이다 —
    /// 그 기기는 받지도 올리지도 않고 보류한다(D-79). 1판 배포 전에 더한 칸이라 판을 올리지 않았다.
    #[serde(default = "first_key_version")]
    pub key_version: u32,
}

fn first_key_version() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PulledRow {
    pub seq: Seq,
    pub envelope: Envelope,
}

/// 복구 암호문구로 감싼 동기화 키(D-71 「복구본」). 서버는 계정마다 하나를 그대로 보관만 한다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrappedKey {
    /// 이 모양의 판(1).
    pub format: u32,
    /// 감싼 동기화 키의 판.
    pub key_version: u32,
    /// 키 유도 함수. 지금은 `argon2id` 하나다.
    pub kdf: String,
    /// Argon2id 메모리(KiB)·반복·병렬. 감쌀 때의 값을 실어, 나중에 기본값을 올려도 옛 복구본을 연다.
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    /// 솔트 16바이트(base64).
    pub salt: String,
    /// XChaCha20-Poly1305 논스 24바이트(base64).
    pub nonce: String,
    /// 감싼 키 32바이트 + 태그(base64).
    pub ciphertext: String,
}

/// 주소(`POST`, 본문과 응답은 JSON). 주소 앞의 경로는 서버 주소에 붙인다(리버스 프록시의 경로 접두어를 쓸 수 있다).
/// 인증이 필요한 요청은 `Authorization: Bearer <기기 토큰>` 을 싣는다. 뜻은 docs/guides/design/sync.md
/// 「HTTP 와 인증」이 원본이다.
pub mod path {
    /// 푸시([`PushRequest`](super::PushRequest) → [`PushResponse`](super::PushResponse)). 인증.
    pub const PUSH: &str = "/v1/push";
    /// 풀([`PullRequest`](super::PullRequest) → [`PullResponse`](super::PullResponse)). 인증.
    pub const PULL: &str = "/v1/pull";
    /// 초대로 첫 기기 연결([`ConnectRequest`](super::ConnectRequest) → [`ConnectResponse`](super::ConnectResponse)).
    pub const CONNECT_INVITE: &str = "/v1/connect/invite";
    /// 연결 토큰으로 다음 기기 연결([`ConnectRequest`](super::ConnectRequest) → [`ConnectResponse`](super::ConnectResponse)).
    pub const CONNECT_LINK: &str = "/v1/connect/link";
    /// 새 기기를 붙일 연결 토큰 만들기([`Empty`](super::Empty) → [`LinkTokenResponse`](super::LinkTokenResponse)). 인증.
    pub const LINK_TOKEN: &str = "/v1/link-token";
    /// 계정의 기기 목록([`Empty`](super::Empty) → [`DeviceList`](super::DeviceList)). 인증.
    pub const DEVICES: &str = "/v1/devices";
    /// 기기 해제([`RevokeDevice`](super::RevokeDevice) → [`Empty`](super::Empty)). 인증.
    pub const REVOKE_DEVICE: &str = "/v1/devices/revoke";
    /// 복구본 올리기([`PutRecoveryKey`](super::PutRecoveryKey) → [`Empty`](super::Empty)). 인증.
    pub const RECOVERY_KEY: &str = "/v1/recovery-key";
    /// 복구본 꺼내기([`Empty`](super::Empty) → [`RecoveryKeyResponse`](super::RecoveryKeyResponse)). 인증.
    pub const RECOVERY_KEY_GET: &str = "/v1/recovery-key/get";
    /// 복구 초대로 기존 계정에 기기 연결([`ConnectRequest`](super::ConnectRequest) →
    /// [`ConnectResponse`](super::ConnectResponse)). 그 계정에 복구본이 없으면 초대를 쓰지 않고 거절한다.
    pub const CONNECT_RECOVER: &str = "/v1/connect/recover";
    /// 동기화 키 판 올리기([`RotateKey`](super::RotateKey) → [`Empty`](super::Empty)). 인증.
    pub const KEY_ROTATE: &str = "/v1/key/rotate";
    /// 살아 있는지(`GET`, 본문 `ok`). 컨테이너 상태 확인용이고 앱은 부르지 않는다.
    pub const HEALTH: &str = "/healthz";
    /// 초대 링크의 경로 앞부분(`GET <서버 주소>/invite/<초대 코드>`). 앱은 링크에서 서버 주소와 코드를 떼어
    /// [`CONNECT_INVITE`] 로 보낸다. 브라우저로 열면 서버가 안내 글만 보이고 초대를 쓰지 않는다.
    pub const INVITE_LINK_PREFIX: &str = "/invite/";
    /// 복구 초대 링크의 경로 앞부분(`GET <서버 주소>/recover/<복구 초대 코드>`). 앱은 [`CONNECT_RECOVER`] 로 보낸다.
    pub const RECOVER_LINK_PREFIX: &str = "/recover/";
}

/// 본문이 판뿐인 요청·응답.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {
    pub protocol: u32,
}

impl Default for Empty {
    fn default() -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
        }
    }
}

/// 초대 코드나 연결 토큰으로 이 기기를 계정에 붙인다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectRequest {
    pub protocol: u32,
    /// 초대 코드([`path::CONNECT_INVITE`]) 또는 연결 토큰([`path::CONNECT_LINK`]).
    pub code: String,
    /// 이 기기 ID(설정 DB 의 `device_id`, 행의 `updated_by` 와 같은 값). 같은 계정에 같은 ID 로 다시 붙으면 그
    /// 기기의 토큰을 새로 낸다(옛 토큰은 무효).
    pub device_id: String,
    /// 기기 목록에 보일 이름. 서버는 평문으로 안다.
    pub device_name: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectResponse {
    pub protocol: u32,
    pub account_id: String,
    /// 기기 토큰. OS 보안 저장소에만 둔다. 서버는 해시만 갖는다.
    pub device_token: String,
}

impl std::fmt::Debug for ConnectResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectResponse")
            .field("protocol", &self.protocol)
            .field("account_id", &self.account_id)
            .field("device_token", &"<redacted>")
            .finish()
    }
}

/// 새 기기에 건넬 일회용 연결 토큰(QR·연결 코드에 싣는다).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkTokenResponse {
    pub protocol: u32,
    pub link_token: String,
    /// 이 시각(유닉스 밀리초)이 지나면 쓰지 못한다. 만든 뒤 [`LINK_TOKEN_TTL_MS`].
    pub expires_at: i64,
}

impl std::fmt::Debug for LinkTokenResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkTokenResponse")
            .field("protocol", &self.protocol)
            .field("link_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// 연결 토큰의 수명(D-71 「계정과 기기 연결」: 10분, 한 번).
pub const LINK_TOKEN_TTL_MS: i64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceList {
    pub protocol: u32,
    /// 해제하지 않은 기기. 먼저 붙은 순서다.
    pub devices: Vec<DeviceInfo>,
    /// 마지막 키 교체 뒤(교체한 적이 없으면 계정을 만든 뒤) 해제한 기기 수. 그 기기들은 지금 동기화 키를 아직 안다 —
    /// 0 보다 크면 화면이 키 교체를 권한다(D-79).
    #[serde(default)]
    pub revoked_since_key_change: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceInfo {
    pub device_id: String,
    pub name: String,
    /// 붙은 시각(유닉스 밀리초).
    pub connected_at: i64,
    /// 마지막으로 인증된 요청을 보낸 시각(유닉스 밀리초, 1분 단위로 적는다).
    pub last_seen_at: i64,
    /// 이 요청을 보낸 기기인지.
    pub this_device: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevokeDevice {
    pub protocol: u32,
    pub device_id: String,
}

/// 계정의 복구본을 바꾼다(없으면 둔다). 서버는 그대로 보관만 한다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutRecoveryKey {
    pub protocol: u32,
    pub wrapped: WrappedKey,
}

/// 복구본 꺼내기의 응답.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryKeyResponse {
    pub protocol: u32,
    /// 그 계정의 지금 동기화 키 판. 복구본의 판이 이보다 낮으면 옛 키를 감싼 것이다(키를 바꾼 뒤 다시 정하지 않음).
    pub key_version: u32,
    /// 없으면 `None`(복구 암호문구를 정한 적이 없다).
    pub wrapped: Option<WrappedKey>,
}

/// 동기화 키 판을 하나 올린다(D-79 「키 교체」). 서버는 지금 판이 `from_version` 일 때만 받는다 — 두 기기가 함께
/// 바꾸면 한쪽만 이긴다. 같은 `to_version`·`check` 로 다시 보내면(교체 도중 끊긴 뒤) 이미 된 것으로 답한다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RotateKey {
    pub protocol: u32,
    pub from_version: u32,
    pub to_version: u32,
    /// 새 키에서 만든 확인 값(HMAC, base64url). 키를 모르면 만들 수 없고 키를 드러내지 않는다. 다시 보낸 요청이 같은
    /// 교체인지 가리는 데만 쓴다.
    pub check: String,
    /// 새 키를 감싼 복구본. 없으면 서버의 옛 복구본을 지운다(옛 키를 감싼 사본은 새 키를 되찾지 못한다).
    pub recovery: Option<WrappedKey>,
}

/// [`RotateKey::check`] 의 글자 수 상한.
pub const MAX_KEY_CHECK_CHARS: usize = 64;

/// 실패 응답의 본문. HTTP 상태와 함께 온다.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorResponse {
    /// 서버의 프로토콜 판. `error` 가 [`ErrorCode::Protocol`] 이면 클라이언트는 이 값으로 앱을 올리라고 알린다.
    pub protocol: u32,
    pub error: ErrorCode,
    /// 사람이 읽을 설명(영어). 요청의 내용을 싣지 않는다.
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 요청의 프로토콜 판을 모른다(400).
    Protocol,
    /// 기기 토큰이 없거나 무효다(해제된 기기 포함, 401).
    Unauthorized,
    /// 초대 코드·연결 토큰이 없거나, 썼거나, 지났다(403).
    InvalidCode,
    /// 해제할 기기가 이 계정에 없다(404).
    NotFound,
    /// 본문 모양이 틀렸다(400).
    BadRequest,
    /// 본문이 너무 크다(413).
    TooLarge,
    /// 서버 쪽 실패(500).
    Internal,
    /// 이 봉투의 키 판이 계정의 지금 키 판보다 낮다 — 다른 기기가 키를 바꿨다(409, D-79). 그 푸시는 통째로 거절된다.
    /// 복구본을 올릴 때도 감싼 키 판이 지금 판과 다르면 이것이다.
    StaleKey,
    /// 키 판 올리기의 `from_version` 이 지금 판과 다르다 — 다른 기기가 먼저 바꿨다(409).
    KeyConflict,
    /// 복구 초대로 붙으려는 계정에 복구본이 없다(409). 초대는 쓰지 않는다.
    NoRecoveryKey,
    /// 계정의 한도를 넘는다(402). 무엇인지는 머리말 [`limit::HEADER`] 다. 푸시면 통째로 거절되고, 연결이면 코드를 쓰지
    /// 않는다. 본문에 칸을 더하지 않는다 — 옛 앱은 모르는 칸이 든 응답을 통째로 읽지 못한다(D-99).
    LimitExceeded,
    /// 요청이 너무 잦거나 서버가 바쁘다(429). `Retry-After` 초 뒤에 다시 하면 된다.
    RateLimited,
}

/// 넘은 한도를 알리는 머리말과 그 값(D-99).
pub mod limit {
    pub const HEADER: &str = "talkloft-limit";
    pub const STORAGE: &str = "storage";
    pub const DEVICES: &str = "devices";
    pub const REQUESTS: &str = "requests-per-minute";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_row_json_shape_is_stable() {
        let row = PushRow {
            base_seq: None,
            envelope: Envelope {
                row_id: "r".into(),
                collection: "profile".into(),
                key_version: 1,
                nonce: "bg==".into(),
                ciphertext: "Yw==".into(),
            },
            replaces: None,
        };
        let json = serde_json::to_value(&row).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "base_seq": null,
                "envelope": {
                    "row_id": "r",
                    "collection": "profile",
                    "key_version": 1,
                    "nonce": "bg==",
                    "ciphertext": "Yw=="
                }
            })
        );
        assert_eq!(serde_json::from_value::<PushRow>(json).unwrap(), row);
    }

    #[test]
    fn unknown_fields_are_refused() {
        let err = serde_json::from_str::<PullRequest>(
            r#"{"protocol":1,"since":0,"limit":10,"extra":true}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("extra"), "{err}");
    }
}
