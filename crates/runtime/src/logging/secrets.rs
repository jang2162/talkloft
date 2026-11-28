//! 진단 zip 의 설정 사본 가리기. 구현은 `talkloft_config::sanitize`(Android 진단 정보와 같은 함수)다.

pub use talkloft_config::sanitize::{ConfigCopy, mask_plaintext_secrets, sanitize_config};
