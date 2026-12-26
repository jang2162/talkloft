import java.security.MessageDigest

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
 * minor·patch 는 999 까지. 데스크톱의 시험 버전(`-preview.N`)은 그것이 될 정식 버전과 같은 수다 — Android 는 시험 버전을 내지
 * 않으므로 꼬리표끼리 순서를 셈하지 않는다. 그 밖의 꼬리표는 받지 않는다.
 */
fun versionCodeOf(version: String): Int {
    val m = Regex("""^(\d+)\.(\d+)\.(\d+)(?:-preview\.\d+)?$""").matchEntire(version)
        ?: error("versionCode 를 셈할 수 없는 판: $version (major.minor.patch 나 그 -preview.N 만)")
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
    // Kotlin 로그 lint 사용자 규칙(TalkloftSensitiveLog, D-75 「시험과 확인」 정적 층).
    lintChecks(project(":lint-rules"))
    implementation(project(":core-bridge"))
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.camerax.camera2)
    implementation(libs.camerax.lifecycle)
    implementation(libs.camerax.view)
    implementation(libs.zxing.core)
    implementation(libs.work.runtime)
    debugImplementation(libs.compose.ui.tooling)
    // createComposeRule 이 띄우는 빈 Activity. 디버그 빌드에만 들어간다.
    debugImplementation(libs.compose.ui.test.manifest)

    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.test.ext.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.work.testing)
    testImplementation(platform(libs.compose.bom))
    testImplementation(libs.compose.ui.test.junit4)
}

// ---- Robolectric 의 Android 환경 (android.md 「시험」) ----
//
// 그냥 두면 Robolectric 이 시험 도중에 이 파일들(합쳐 약 360 MB)을 ~/.m2 로 스스로 받는다. 재시도가 없고 CI 의 Gradle 캐시에도
// 들지 않아, 한 번의 네트워크 오류로 시험이 떨어진다. 그래서 다른 의존처럼 Gradle 이 받고, sha256 을 확인해 한 폴더에 모은다.
// `robolectric.dependency.dir` 가 있으면 Robolectric 은 네트워크를 쓰지 않는다. 시험이 새 SDK 를 쓰면(`@Config(sdk = …)`,
// targetSdk) 여기와 libs.versions.toml 에 더한다.
abstract class RobolectricSdksTask : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val jars: ConfigurableFileCollection

    /** 파일 이름 → sha256. */
    @get:Input abstract val sha256: MapProperty<String, String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun collect() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        val expected = sha256.get()
        for (jar in jars.files) {
            val digest = MessageDigest.getInstance("SHA-256")
            jar.inputStream().use { input ->
                val buffer = ByteArray(1 shl 20)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    digest.update(buffer, 0, read)
                }
            }
            val actual = digest.digest().joinToString("") { "%02x".format(it) }
            if (actual != expected[jar.name]) {
                throw GradleException("${jar.name} sha256 is $actual, expected ${expected[jar.name]} (robolectricSdks).")
            }
            jar.copyTo(out.resolve(jar.name))
        }
    }
}

/** 시험 JVM 에 폴더를 알린다. 절대 경로가 시험 작업의 캐시 키에 들지 않게 한다. */
class RobolectricSdksArgument(
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.RELATIVE)
    val dir: Provider<Directory>,
) : CommandLineArgumentProvider {
    override fun asArguments() = listOf("-Drobolectric.dependency.dir=${dir.get().asFile.absolutePath}")
}

// Maven Central 의 값(`<jar>.sha256`)과 받은 파일의 값이 같은 것을 확인했다.
val robolectricSdks = mapOf(
    libs.robolectric.sdk34 to "3fdac2d463f431c6b8d83b9d0ca739e795de75fffedee648c6761bd4bd864701",
    libs.robolectric.sdk36 to "16f1f751643d1d3d5592008846bbdfc1e57cff15e6ec303d26584de3b6ac25ec",
)

val collectRobolectricSdks = tasks.register<RobolectricSdksTask>("robolectricSdks") {
    group = "talkloft"
    description = "Verifies the Android runtimes Robolectric needs and puts them in one folder."
    outputDir.set(layout.buildDirectory.dir("robolectricSdks"))
}

robolectricSdks.entries.forEachIndexed { index, (library, hash) ->
    // 같은 모듈의 두 판이라 한 구성에 두면 높은 판 하나만 남는다.
    val sdk = configurations.create("robolectricSdk$index") {
        isCanBeConsumed = false
        isTransitive = false
    }
    dependencies.add(sdk.name, library)
    val fileName = library.get().let { "${it.name}-${it.version}.jar" }
    collectRobolectricSdks.configure {
        jars.from(sdk)
        sha256.put(fileName, hash)
    }
}

tasks.withType<Test>().configureEach {
    jvmArgumentProviders.add(RobolectricSdksArgument(collectRobolectricSdks.flatMap { it.outputDir }))
}

// ---- 라이선스 고지를 APK 자산으로 (D-75 「배포와 서명」, android.md 「릴리스 확인」) ----
//
// 「정보」 화면은 저장소의 THIRD_PARTY_NOTICES.md 를 그대로 보인다 — 한 원본에서 복사하므로 둘이 갈리지 않는다. ONNX Runtime 의
// LICENSE·ThirdPartyNotices.txt 원문은 app/src/main/assets/notices/ 에 커밋했다(AAR 에 없어 같은 판 PyPI 배포본에서 꺼냄,
// sha256 은 THIRD_PARTY_NOTICES.md 「ONNX Runtime」과 CodecTest 가 맞춘다).
abstract class NoticesAssetTask : DefaultTask() {
    @get:InputFile abstract val notices: RegularFileProperty
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.resolve("notices").mkdirs()
        notices.get().asFile.copyTo(out.resolve("notices/THIRD_PARTY_NOTICES.md"))
    }
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val task = tasks.register<NoticesAssetTask>("noticesAsset$name") {
            group = "talkloft"
            description = "Puts THIRD_PARTY_NOTICES.md into the ${variant.name} assets."
            notices.set(repoRoot.resolve("THIRD_PARTY_NOTICES.md"))
            outputDir.set(layout.buildDirectory.dir("noticesAssets/${variant.name}"))
        }
        variant.sources.assets?.addGeneratedSourceDirectory(task, NoticesAssetTask::outputDir)
    }
}

// ---- Silero VAD 모델을 APK 자산으로 (D-72 작업 C 「남은 것」, D-75 작업 B) ----
//
// 받아쓰기 세션의 조각 나누기는 Silero(vad.backend: silero, Android 기본)다. 모델 파일은 저장소에 커밋하지 않는다(models.md).
// -Ptalkloft.rust=true 일 때만 scripts/fetch-silero-vad.sh 로 받은 파일(기본 target/silero/silero_vad_v4.onnx,
// -Ptalkloft.sileroModel=<경로> 로 바꿈)을 sha256 으로 확인해 자산 `silero_vad_v4.onnx` 로 넣는다. 앱은 처음 열 때 그것을
// noBackupFilesDir 에 풀고 setVadModel 로 알린다(VadModel). 꺼진 빌드에는 모델이 없고, 받아쓰기는 vad_failed 로 막힌다 —
// 그 빌드에는 core 라이브러리도 없다.
abstract class SileroAssetTask : DefaultTask() {
    @get:InputFile abstract val model: RegularFileProperty
    @get:Input abstract val sha256: Property<String>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        val source = model.get().asFile
        val digest = MessageDigest.getInstance("SHA-256").digest(source.readBytes()).joinToString("") { "%02x".format(it) }
        if (digest != sha256.get()) {
            throw GradleException("$source sha256 is $digest, expected ${sha256.get()} (scripts/fetch-silero-vad.sh).")
        }
        val out = outputDir.get().asFile
        out.deleteRecursively()
        out.mkdirs()
        source.copyTo(out.resolve("silero_vad_v4.onnx"))
    }
}

val rustEnabled = providers.gradleProperty("talkloft.rust").map { it.toBoolean() }.getOrElse(false)

// 고정 sha256 의 단일 원본은 fetch 스크립트의 SILERO_SHA256 줄이다.
val sileroSha256: String =
    repoRoot.resolve("scripts/fetch-silero-vad.sh").readLines()
        .map { it.trim() }
        .firstOrNull { it.startsWith("readonly SILERO_SHA256=") }
        ?.substringAfter("=")?.trim('"')
        ?: throw GradleException("scripts/fetch-silero-vad.sh has no SILERO_SHA256 line.")

androidComponents {
    onVariants { variant ->
        if (!rustEnabled) return@onVariants
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val modelFile = providers.gradleProperty("talkloft.sileroModel").orNull?.let { repoRoot.resolve(it) }
            ?: repoRoot.resolve("target/silero/silero_vad_v4.onnx")
        if (!modelFile.isFile) {
            throw GradleException(
                "-Ptalkloft.rust=true needs the Silero VAD model at $modelFile. Run " +
                    "scripts/fetch-silero-vad.sh --dest target/silero/silero_vad_v4.onnx or pass " +
                    "-Ptalkloft.sileroModel=<path>. See docs/guides/design/android.md \"빌드\".",
            )
        }
        val task = tasks.register<SileroAssetTask>("sileroAsset$name") {
            group = "talkloft"
            description = "Puts the Silero VAD model into the ${variant.name} assets."
            model.set(modelFile)
            sha256.set(sileroSha256)
            outputDir.set(layout.buildDirectory.dir("sileroAssets/${variant.name}"))
        }
        variant.sources.assets?.addGeneratedSourceDirectory(task, SileroAssetTask::outputDir)
    }
}
