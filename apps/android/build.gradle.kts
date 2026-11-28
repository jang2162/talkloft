// 모듈 설정은 각 모듈의 build.gradle.kts 에 있다. 여기서는 플러그인 판만 한 곳에서 정한다.
plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.kotlin.jvm) apply false
}
