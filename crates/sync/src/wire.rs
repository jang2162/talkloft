//! 바이트 모양의 작은 도구: 연관 데이터 이어 붙이기, base64.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};

/// 연관 데이터(AAD)·HMAC 입력. 칸마다 4바이트 길이(빅엔디언)를 앞에 붙여 이어 붙인다 — 구분 문자를 쓰면 키에
/// 그 문자가 들어 있을 때 서로 다른 두 칸 묶음이 같은 바이트가 된다.
pub(crate) fn aad(fields: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fields.iter().map(|f| f.len() + 4).sum());
    for field in fields {
        let len = u32::try_from(field.len()).expect("field shorter than 4 GiB");
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(field);
    }
    out
}

pub(crate) fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub(crate) fn decode(text: &str) -> Result<Vec<u8>, base64::DecodeError> {
    STANDARD.decode(text)
}

pub(crate) fn encode_id(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}
