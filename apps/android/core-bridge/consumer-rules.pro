# 앱이 R8 을 켤 때 지켜야 하는 것(지금 릴리스는 R8 을 끈다, android.md 「빌드」).
# Rust 가 JNI 로 이름을 찾아 부르는 클래스는 R8 이 보지 못하므로 남긴다(rustls-platform-verifier README 「Proguard」).
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }
-keep class dev.talkloft.android.bridge.PlatformTls { native <methods>; }
