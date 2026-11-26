//! 이 기기 ID(`talkloft-host` 의 [`device`](talkloft_host::device))와, 데스크톱이 행의 `name` 으로 쓰는 호스트
//! 이름. ID 를 정하고 `device_id` 파일을 쓰는 일은 host 가 하고, OS 에서 이름을 읽는 일만 여기 남는다(D-72).

pub use talkloft_host::device::*;

/// 행의 `name`. 호스트 이름을 못 읽으면 빈 문자열 대신 `unknown` 이다.
pub fn host_name() -> String {
    let name = gethostname::gethostname()
        .to_string_lossy()
        .trim()
        .to_owned();
    if name.is_empty() {
        "unknown".to_owned()
    } else {
        name
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_name_is_never_empty() {
        assert!(!host_name().is_empty());
    }
}
