//! 클라이언트가 호스트에서 받는 플랫폼 기능(D-71 「모바일 경계」). 시험은 정한 시각·정한 난수를 넣어 결정적으로 돈다.
//! 비밀 저장(keyring·Keystore)과 기기 이름은 호스트가 키·토큰을 꺼내 넘기므로 이 크레이트에는 trait 이 없다.

use talkloft_store::UnixMillis;

/// 지금 시각. 동기화 상태 표의 시각에만 쓴다 — 행의 시각은 설정 쓰기 경로가 정한다.
pub trait Clock {
    fn now(&self) -> UnixMillis;
}

/// OS 시계.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UnixMillis {
        UnixMillis::now()
    }
}

/// 암호용 난수: 동기화 키, 논스, 솔트.
pub trait RandomSource {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomUnavailable>;
}

#[derive(Debug, thiserror::Error)]
#[error("the operating system random source is unavailable")]
pub struct RandomUnavailable;

/// OS 난수(getrandom).
#[derive(Clone, Copy, Debug, Default)]
pub struct OsRandom;

impl RandomSource for OsRandom {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), RandomUnavailable> {
        getrandom::fill(out).map_err(|_| RandomUnavailable)
    }
}
