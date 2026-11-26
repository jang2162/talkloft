//! Android 에서만 있는 초기화: reqwest(rustls)가 Android 시스템 신뢰 저장소로 서버 인증서를 검증하게 한다
//! (D-72 「무엇을 내보내는가」의 네트워크, 「확인할 것」, docs/guides/design/ffi.md 「Android TLS 초기화」).
//!
//! reqwest 0.13 의 `rustls` 기능은 `rustls-platform-verifier` 를 쓰고, 그 검증기는 Android 에서 JVM 의 `Context` 와
//! 클래스 로더를 거쳐 Kotlin 구성 요소(`org.rustls.platformverifier`)를 부른다. 초기화 없이 첫 TLS 연결이 나가면
//! 검증기 안에서 패닉한다. 그래서:
//!
//! - Kotlin(`dev.talkloft.android.bridge.PlatformTls`)이 `openCore` 전에 JNI 로 [`init`] 을 한 번 부른다. UniFFI 는
//!   `jobject` 를 나르지 못하므로 이 함수만 UniFFI 겉면 밖의 JNI 진입점이다.
//! - [`open_core`](crate::open_core) 는 초기화가 안 됐으면 `Internal { code: "tls_not_initialized" }` 로 거절한다.
//!   네트워크 요청 가운데서 패닉하는 대신 열 때 막는다.

use std::sync::atomic::{AtomicBool, Ordering};

use jni::EnvUnowned;
use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JObject};

static TLS_READY: AtomicBool = AtomicBool::new(false);

/// 초기화가 끝났는가. `open_core` 가 본다.
pub(crate) fn tls_ready() -> bool {
    TLS_READY.load(Ordering::Acquire)
}

/// `PlatformTls.nativeInit(context)` 의 몸. 두 번째 호출부터는 검증기가 처음 값을 그대로 쓴다(`OnceCell`).
///
/// 실패(JNI 오류·패닉)는 Kotlin 에 `RuntimeException` 으로 던진다. 이름은 JNI 규칙의 맹글링이다 — Kotlin 클래스
/// `dev.talkloft.android.bridge.PlatformTls` 의 `external fun nativeInit(context: Context)` 와 짝이고, 그 클래스의
/// 패키지·이름을 바꾸면 여기도 바꾼다.
// `no_mangle` 이 unsafe 인 까닭은 같은 이름의 심볼이 겹칠 수 있어서다. 이 이름은 JNI 맹글링(`Java_<패키지>_<클래스>_<메서드>`)이라
// 이 함수 하나만 쓴다. 몸에는 unsafe 가 없다 — JNIEnv 의 수명은 `EnvUnowned` 가 맡는다.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_talkloft_android_bridge_PlatformTls_nativeInit<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    context: JObject<'caller>,
) {
    unowned_env
        .with_env(|env| -> jni::errors::Result<()> {
            rustls_platform_verifier::android::init_with_env(env, context)?;
            TLS_READY.store(true, Ordering::Release);
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}
