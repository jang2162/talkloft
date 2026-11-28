import org.jetbrains.kotlin.gradle.dsl.JvmTarget

// Kotlin 로그 lint 사용자 규칙(D-75 「시험과 확인」 정적 층, android.md 「`HostInfo`·로그」). :app·:core-bridge 가 lintChecks 로 건다.
plugins {
    alias(libs.plugins.kotlin.jvm)
}

// lint 는 AGP 가 도는 JVM 에서 읽는다. 앱 모듈과 같은 17 바이트코드로 낸다.
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
}

dependencies {
    compileOnly(libs.lint.api)
    compileOnly(libs.lint.checks)
    testImplementation(libs.lint.api)
    testImplementation(libs.lint.checks)
    testImplementation(libs.lint.tests)
    testImplementation(libs.junit)
}

tasks.jar {
    manifest { attributes("Lint-Registry-v2" to "dev.talkloft.android.lint.TalkloftIssueRegistry") }
}
