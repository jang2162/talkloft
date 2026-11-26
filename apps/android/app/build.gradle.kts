plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// 앱 판은 데스크톱과 같은 판 줄기다(D-75 「배포와 서명」): 워크스페이스 Cargo.toml 의 [workspace.package] version.
val repoRoot: File = rootDir.parentFile.parentFile
val workspaceVersion: String = run {
    val text = repoRoot.resolve("Cargo.toml").readText()
    val section = text.substringAfter("[workspace.package]", "").substringBefore("\n[")
    Regex("""(?m)^version\s*=\s*"([^"]+)"""").find(section)?.groupValues?.get(1)
        ?: error("Cargo.toml 에 [workspace.package] version 이 없다")
}

/**
 * versionCode = major·1_000_000 + minor·1_000 + patch. 판마다 커지고 사람이 따로 올리지 않는다.
 * minor·patch 는 999 까지, 꼬리표(-rc.1 등)는 받지 않는다 — 같은 판의 꼬리표끼리 순서를 셈할 수 없다.
 */
fun versionCodeOf(version: String): Int {
    val m = Regex("""^(\d+)\.(\d+)\.(\d+)$""").matchEntire(version)
        ?: error("versionCode 를 셈할 수 없는 판: $version (major.minor.patch 만)")
    val (major, minor, patch) = m.destructured.toList().map { it.toInt() }
    require(minor < 1000 && patch < 1000 && major < 2100) { "판 칸이 범위를 넘는다: $version" }
    return major * 1_000_000 + minor * 1_000 + patch
}

android {
    namespace = "dev.talkloft.android"
    compileSdk {
        version = release(36) { minorApiLevel = 1 }
    }

    // .so strip(패키징)에 쓰는 NDK. core-bridge 의 cargo ndk 와 같은 판이다(libs.versions.toml).
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        applicationId = "dev.talkloft.android"
        // D-75 「앱 구성」: D-72 의 NDK API 수준과 같은 26.
        minSdk = 26
        // 작업 A 때(2026-11)의 Google Play 요구 판.
        targetSdk = 36
        versionName = workspaceVersion
        versionCode = versionCodeOf(workspaceVersion)

        ndk {
            // D-72: arm64-v8a 와 에뮬레이터용 x86_64 만. 의존 aar(JNA)의 다른 ABI 라이브러리도 함께 뺀다.
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    // 릴리스 서명은 사람이 로컬에서 환경 변수로 준다(D-75 「배포와 서명」). CI 는 릴리스 서명을 하지 않는다.
    val keystorePath = providers.environmentVariable("TALKLOFT_ANDROID_KEYSTORE").orNull
    signingConfigs {
        if (keystorePath != null) {
            create("release") {
                storeFile = file(keystorePath)
                storePassword = providers.environmentVariable("TALKLOFT_ANDROID_KEYSTORE_PASSWORD").get()
                keyAlias = providers.environmentVariable("TALKLOFT_ANDROID_KEY_ALIAS").get()
                keyPassword = providers.environmentVariable("TALKLOFT_ANDROID_KEY_PASSWORD").get()
            }
        }
    }

    buildTypes {
        release {
            // 생성 바인딩이 JNA 로 이름을 찾아 부르므로 줄이기(R8)를 켜면 보존 규칙이 필요하다. 첫 판은 끈다.
            isMinifyEnabled = false
            if (keystorePath != null) signingConfig = signingConfigs.getByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    androidResources {
        // 앱별 언어(Android 13+) 목록을 values-* 에서 만든다. 기본 자원의 언어는 res/resources.properties.
        generateLocaleConfig = true
    }

    lint {
        abortOnError = true
        checkDependencies = true
        // D-75 「언어」: 빠진 번역은 CI 에서 막는다(D-70 의 tsc 자리).
        error += "MissingTranslation"
    }

    testOptions {
        unitTests.isIncludeAndroidResources = true
        unitTests.all {
            // Robolectric 의 SDK 36 환경이 JDK 의 FileDescriptor 내부를 만진다. JDK 17 이상은 모듈을 열어 줘야 한다.
            it.jvmArgs("--add-exports=java.base/jdk.internal.access=ALL-UNNAMED")
        }
    }
}

dependencies {
    implementation(project(":core-bridge"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    debugImplementation(libs.compose.ui.tooling)

    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.test.ext.junit)
    testImplementation(libs.kotlinx.coroutines.test)
}
