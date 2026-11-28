import java.io.ByteArrayOutputStream
import javax.inject.Inject

plugins {
    alias(libs.plugins.android.library)
}

// 저장소 루트(apps/android 의 두 단계 위). cargo 는 여기서 돈다.
val repoRoot: File = rootDir.parentFile.parentFile

android {
    namespace = "dev.talkloft.android.bridge"
    compileSdk {
        version = release(36) { minorApiLevel = 1 }
    }

    // cargo ndk 가 쓰는 NDK(libs.versions.toml). AGP 가 이 판의 SDK 자리를 sdkComponents.ndkDirectory 로 알려 준다.
    ndkVersion = libs.versions.ndk.get()

    defaultConfig {
        // D-72: ffi 의 NDK API 수준(링크 하한)과 같다. 26 아래로 내리지 않는다.
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            // D-72 의 생성 바인딩(패키지 dev.talkloft.ffi)을 복사하지 않고 그 자리를 그대로 소스로 쓴다.
            // 바인딩은 crates/ffi 가 만들고 커밋한다(scripts/gen-ffi-bindings.sh). 이 모듈은 고치지 않는다.
            kotlin.directories += repoRoot.resolve("crates/ffi/bindings/kotlin").path
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = false
    }
}

// rustls-platform-verifier 의 Kotlin 구성 요소 판 = Cargo.lock 의 rustls-platform-verifier-android 판(crate README
// 「Gradle Setup」). 다르면 Rust 가 JNI 로 찾는 클래스·메서드가 어긋나 기기에서 TLS 검증이 실패한다. 손으로 고정하지 않고
// 잠금 파일에서 읽어 cargo update 와 함께 움직이게 한다. 구성 캐시가 파일 내용을 입력으로 알도록 ValueSource 로 읽는다.
abstract class CargoLockVersion : ValueSource<String, CargoLockVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
        val crateName: Property<String>
    }

    override fun obtain(): String {
        val lock = parameters.lockFile.get().asFile
        val name = parameters.crateName.get()
        val lines = lock.readLines()
        val entries = lines.indices.filter { lines[it].trim() == "name = \"$name\"" }
        // 판이 둘이면(다른 의존이 다른 판의 검증기를 끌어옴) 어느 쪽이 reqwest 가 쓰는 것인지 여기서 알 수 없다.
        // 하나를 조용히 고르지 않고 멈춘다 — Cargo.toml 의 rustls-platform-verifier 주석이 말하는 「검증기가 둘」이다.
        if (entries.size > 1) throw GradleException("$name appears ${entries.size} times in $lock; expected one version")
        val version = entries.firstOrNull()?.let { at ->
            lines.drop(at + 1).firstOrNull { it.trim().startsWith("version = ") }?.substringAfter('"')?.substringBefore('"')
        }
        return version ?: throw GradleException("$name not found in $lock")
    }
}

val rustlsPlatformVerifierVersion = providers.of(CargoLockVersion::class) {
    parameters.lockFile.set(repoRoot.resolve("Cargo.lock"))
    parameters.crateName.set("rustls-platform-verifier-android")
}

dependencies {
    // Kotlin 로그 lint 사용자 규칙(TalkloftSensitiveLog, D-75 「시험과 확인」 정적 층).
    lintChecks(project(":lint-rules"))
    // 생성 바인딩이 JNA 로 libtalkloft_ffi.so 를 읽는다. Android 에서는 aar(libjnidispatch.so 포함)를 쓴다.
    api("${libs.jna.get()}@aar")
    api(libs.kotlinx.coroutines.android)
    // Rust TLS 검증기의 Kotlin 짝(PlatformTls). 판은 위 Cargo.lock 에서.
    implementation(libs.rustls.platform.verifier) {
        version { strictly(rustlsPlatformVerifierVersion.get()) }
    }

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    // 호스트 JVM 시험용 JNA. aar 에는 Android 용 libjnidispatch 만 있어 macOS·Linux JVM 에서 JNA 가 뜨지 않는다.
    // jar 는 호스트 OS 용 libjnidispatch 를 담는다(실제 ffi 시험, 아래 talkloft.hostFfiDir).
    testImplementation(libs.jna)
}

// ---- 호스트 ffi JVM 시험 (D-72 사용자 결정 5, android.md 「시험」) ----
//
// -Ptalkloft.hostFfiDir=<폴더> 를 주면 단위 시험 JVM 이 그 폴더의 호스트용 libtalkloft_ffi(.dylib/.so)를 JNA 로 읽고,
// 실제 ffi 를 부르는 시험(RealFfiTest)이 「반드시 돈다」로 바뀐다(라이브러리를 못 읽으면 실패). 주지 않으면 그 시험은
// 건너뛴다(Ignored). 폴더는 저장소 루트 기준 상대 경로도 된다(예: target/debug).
val hostFfiDir = providers.gradleProperty("talkloft.hostFfiDir")

tasks.withType<Test>().configureEach {
    systemProperty("talkloft.repoRoot", repoRoot.path)
    val dir = hostFfiDir.orNull?.let { repoRoot.resolve(it) }
    if (dir != null) {
        systemProperty("jna.library.path", dir.path)
        systemProperty("talkloft.hostFfi", "required")
        // 라이브러리가 바뀌어도 Gradle 이 시험을 「최신」으로 건너뛰지 않게 한다.
        inputs.dir(dir).withPropertyName("hostFfiDir").optional()
        outputs.upToDateWhen { false }
    }
}

// ---- Rust ffi 이어 붙이기 (D-72 「Android 빌드」, D-75 「앱 구성」) ----
//
// -Ptalkloft.rust=true 일 때만 변형마다 cargo ndk 작업을 등록하고 그 출력을 jniLibs 로 더한다.
// 기본은 끔이다(gradle.properties 의 까닭). 꺼져 있으면 APK 에 libtalkloft_ffi.so 가 없고, 앱은 실제 파사드를
// 열 때 「core 없음」으로 떨어진다(TalkloftLoader).

abstract class CargoNdkTask @Inject constructor(
    private val execOps: ExecOperations,
    private val fsOps: FileSystemOperations,
) : DefaultTask() {
    @get:Input abstract val release: Property<Boolean>
    @get:Input abstract val abis: ListProperty<String>
    @get:Input abstract val apiLevel: Property<Int>
    @get:Internal abstract val workDir: DirectoryProperty

    // ONNX Runtime 의 Android 라이브러리(libonnxruntime.so)를 둔 폴더. 꼴은 <abi>/libonnxruntime.so 다
    // (scripts/fetch-onnxruntime-android.sh 가 만든다, D-72 작업 C). ffi 가 Silero VAD(ort)를 들이므로 두 ABI 모두 이
    // .so 에 동적으로 링크하고(ORT_LIB_LOCATION, ABI 마다 따로 빌드) APK 에 함께 넣는다. 없으면 빌드가 실패한다.
    @get:InputDirectory abstract val onnxRuntimeDir: DirectoryProperty

    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    // AGP 가 아는 NDK 폴더(sdkComponents.ndkDirectory). NDK 가 없으면 비어 있다 — 구성은 실패하지 않고,
    // 이 작업이 돌 때 까닭을 말하며 실패한다.
    @get:Internal abstract val ndkPath: Property<String>

    @TaskAction
    fun build() {
        val ndk = locateNdk()
        requireCargoNdk()
        val out = outputDir.get().asFile
        val ort = onnxRuntimeDir.get().asFile
        // ORT_LIB_LOCATION 은 대상 하나에 하나라 ABI 마다 따로 부른다.
        abis.get().forEach { abi ->
            val args = mutableListOf("cargo", "ndk", "-t", abi)
            args += listOf("--platform", apiLevel.get().toString(), "-o", out.path, "build", "-p", "talkloft-ffi")
            if (release.get()) args += "--release"
            execOps.exec {
                workingDir = this@CargoNdkTask.workDir.get().asFile
                environment("ANDROID_NDK_HOME", ndk.path)
                environment("ORT_LIB_LOCATION", ort.resolve(abi).path)
                environment("ORT_PREFER_DYNAMIC_LINK", "1")
                commandLine(args)
            }
        }
        copyOnnxRuntime(out)
    }

    private fun locateNdk(): File {
        val fromAgp = ndkPath.orNull?.let(::File)
        val fromEnv = System.getenv("ANDROID_NDK_HOME")?.let(::File)
        return listOfNotNull(fromAgp, fromEnv).firstOrNull { it.isDirectory }
            ?: throw GradleException(
                "-Ptalkloft.rust=true needs the Android NDK, but none was found " +
                    "(AGP sdkComponents.ndkDirectory=${fromAgp ?: "unset"}, ANDROID_NDK_HOME=${fromEnv ?: "unset"}). " +
                    "Install it with sdkmanager \"ndk;<version>\" (the version is `ndk` in gradle/libs.versions.toml) " +
                    "or set ANDROID_NDK_HOME. See docs/guides/design/android.md \"빌드\".",
            )
    }

    private fun requireCargoNdk() {
        val result = runCatching {
            execOps.exec {
                commandLine("cargo", "ndk", "--version")
                isIgnoreExitValue = true
                standardOutput = ByteArrayOutputStream()
                errorOutput = ByteArrayOutputStream()
            }.exitValue
        }.getOrNull()
        if (result != 0) {
            throw GradleException(
                "-Ptalkloft.rust=true needs cargo-ndk (`cargo ndk --version` " +
                    (if (result == null) "could not run cargo" else "exited with $result") +
                    "). Install the version pinned in mise.toml (`mise install`) or turn the Rust build off " +
                    "(talkloft.rust=false). See docs/guides/design/android.md \"빌드\".",
            )
        }
    }

    private fun copyOnnxRuntime(out: File) {
        fsOps.copy {
            from(onnxRuntimeDir)
            include(abis.get().map { "$it/libonnxruntime.so" })
            into(out)
        }
    }
}

val rustEnabled = providers.gradleProperty("talkloft.rust").map { it.toBoolean() }.getOrElse(false)
val onnxRuntimeDirProp = providers.gradleProperty("talkloft.onnxruntimeDir")

// ONNX Runtime 판의 단일 원본. 스크립트가 source 하는 파일의 `ORT_VERSION=` 줄을 읽는다.
val onnxRuntimeVersion: String =
    repoRoot.resolve("scripts/onnxruntime-android.env").readLines()
        .map { it.trim() }
        .firstOrNull { it.startsWith("ORT_VERSION=") }
        ?.removePrefix("ORT_VERSION=")
        ?.takeIf { it.isNotEmpty() }
        ?: throw GradleException("scripts/onnxruntime-android.env has no ORT_VERSION= line.")

androidComponents {
    onVariants { variant ->
        if (!rustEnabled) return@onVariants
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val task = tasks.register<CargoNdkTask>("cargoNdk$name") {
            group = "talkloft"
            description = "Builds talkloft-ffi with cargo ndk for the ${variant.name} variant."
            release.set(variant.buildType == "release")
            // D-72: arm64-v8a 가 기본, x86_64 는 에뮬레이터용. 32비트는 두지 않는다.
            abis.set(listOf("arm64-v8a", "x86_64"))
            apiLevel.set(26)
            workDir.set(repoRoot)
            // 기본은 scripts/fetch-onnxruntime-android.sh 의 기본 자리(판은 scripts/onnxruntime-android.env)다. 어느 ABI 든
            // .so 가 없으면 그 스크립트를 돌리라고 말하며 실패한다. sha256 은 여기서 다시 보지 않는다 — 기본 자리는 fetch 가
            // 확인한 AAR 에서 꺼낸 것이고, -Ptalkloft.onnxruntimeDir 는 고정 sha256 과 다른 빌드를 쓰려는 덮어쓰기 자리다.
            val ortDir = onnxRuntimeDirProp.orNull?.let { file(it) }
                ?: repoRoot.resolve("target/onnxruntime-android/$onnxRuntimeVersion")
            val missing = abis.get().filterNot { ortDir.resolve("$it/libonnxruntime.so").isFile }
            if (missing.isNotEmpty()) {
                throw GradleException(
                    "-Ptalkloft.rust=true needs the ONNX Runtime Android libraries in $ortDir " +
                        "(missing ${missing.joinToString { "$it/libonnxruntime.so" }}). Run " +
                        "scripts/fetch-onnxruntime-android.sh or pass -Ptalkloft.onnxruntimeDir=<folder>. " +
                        "See docs/guides/design/ffi.md \"ONNX Runtime\".",
                )
            }
            onnxRuntimeDir.set(ortDir)
            outputDir.set(layout.buildDirectory.dir("rustJniLibs/${variant.name}"))
            // AGP 의 공급자는 NDK 가 없으면 읽을 때 예외를 낸다(구성 캐시가 값을 쓸 때도). 잡아서 「없음」으로 둔다.
            val agpNdk = androidComponents.sdkComponents.ndkDirectory
            ndkPath.set(providers.provider { runCatching { agpNdk.get().asFile.path }.getOrNull() })
            // cargo 가 스스로 증분 빌드한다. Rust 소스 전체를 Gradle 입력으로 적지 않는다.
            outputs.upToDateWhen { false }
        }
        variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoNdkTask::outputDir)
    }
}
