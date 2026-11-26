package dev.talkloft.android.bridge

import android.content.Context

/**
 * Rust 의 TLS 플랫폼 검증기를 Android 시스템 신뢰 저장소에 잇는다(D-72 「확인할 것」, ffi.md 「Android TLS 초기화」).
 *
 * reqwest(rustls)는 `rustls-platform-verifier` 로 서버 인증서를 검증하고, 그 검증기는 JVM 의 [Context] 와 클래스
 * 로더를 거쳐 Kotlin 구성 요소(`org.rustls:rustls-platform-verifier` aar)를 부른다. UniFFI 는 [Context] 를 나르지
 * 못하므로 이것만 생성 바인딩 밖의 JNI 호출이다. `openCore` 전에 한 번 불러야 한다 — 안 부르면 Rust 의 `open_core` 가
 * `Internal("tls_not_initialized")` 로 거절한다. [TalkloftLoader.open] 의 `prepareNative` 로 넘긴다.
 *
 * 신뢰하는 CA 는 시스템 저장소와 이 앱의 네트워크 보안 설정이 허락하는 것이다. 사용자가 깐 CA 는 앱이 매니페스트에서
 * 허락하지 않으므로(기본값) 믿지 않는다(D-75 사용자 결정 8).
 */
object PlatformTls {
    @Volatile private var initialized = false

    /** 실패는 `RuntimeException`(Rust 쪽 JNI 오류·패닉), `.so` 가 없으면 `UnsatisfiedLinkError` 다. */
    @Synchronized
    fun init(context: Context) {
        if (initialized) return
        System.loadLibrary(LIBRARY)
        nativeInit(context.applicationContext)
        initialized = true
    }

    // crates/ffi/src/android.rs 의 Java_dev_talkloft_android_bridge_PlatformTls_nativeInit 과 짝이다.
    // 이 객체의 패키지·이름을 바꾸면 그 Rust 함수 이름도 바꾼다.
    @JvmStatic private external fun nativeInit(context: Context)

    /** 생성 바인딩이 JNA 로 찾는 것과 같은 라이브러리(`libtalkloft_ffi.so`). */
    const val LIBRARY = "talkloft_ffi"
}
