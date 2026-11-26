//! 서버가 내는 비밀(기기 토큰·초대 코드·연결 토큰). 256비트 무작위를 base64url(채움 없음)로 쓴다. DB 에는
//! SHA-256 해시만 둔다 — DB 파일이 새도 그 값으로 기기 행세를 하지 못한다. 무작위가 256비트라 맞혀 보기를
//! 막는 횟수 제한은 두지 않는다.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::db::Error;

pub fn generate() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::Random(e.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}
