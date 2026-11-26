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
