//! 토큰 확인의 경계. 릴레이는 토큰을 저장하지 않고, 누구의 것인지를 띄우는 쪽에 묻는다(D-91: 계정 DB 는 서버의 것이다).

/// 토큰의 주인. 세션과 동시 세션 상한은 (계정, 기기)마다 가른다 — 기기 ID 는 계정 안에서만 유일하다.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Caller {
    pub account: String,
    pub device: String,
}

/// 토큰을 확인하지 못했다(저장소 오류). 모르는 토큰(401)과 달리 500 이다 — 401 이면 기기가 토큰이 해제된 것으로 안다.
/// 까닭은 구현하는 쪽이 남긴다.
#[derive(Debug, thiserror::Error)]
#[error("token lookup failed")]
pub struct AuthError;

/// 막는 호출이다. 릴레이가 spawn_blocking 으로 부른다.
pub trait TokenAuth: Send + Sync + 'static {
    /// `now` 는 유닉스 밀리초. 모르거나 해제한 토큰은 `Ok(None)` 이다.
    fn authenticate(&self, token: &str, now: i64) -> Result<Option<Caller>, AuthError>;
}
