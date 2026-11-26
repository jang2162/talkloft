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

    defaultConfig {
        // D-72: ffi 의 NDK API 수준(링크 하한)과 같다. 26 아래로 내리지 않는다.
        minSdk = 26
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

dependencies {
    // 생성 바인딩이 JNA 로 libtalkloft_ffi.so 를 읽는다. Android 에서는 aar(libjnidispatch.so 포함)를 쓴다.
    api("${libs.jna.get()}@aar")
    api(libs.kotlinx.coroutines.android)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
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

    // ONNX Runtime 의 Android 라이브러리(libonnxruntime.so)를 둔 폴더. 꼴은 <abi>/libonnxruntime.so 다.
    // 가져오는 단계와 판은 D-72 작업 C 가 정한다. 비어 있으면 아무것도 넣지 않는다.
    @get:Optional @get:InputDirectory abstract val onnxRuntimeDir: DirectoryProperty

    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    // AGP 가 아는 NDK 폴더(sdkComponents.ndkDirectory). NDK 가 없으면 비어 있다 — 구성은 실패하지 않고,
    // 이 작업이 돌 때 까닭을 말하며 실패한다.
    @get:Internal abstract val ndkPath: Property<String>

    @TaskAction
    fun build() {
        val ndk = locateNdk()
        requireCargoNdk()
        val out = outputDir.get().asFile
        val args = mutableListOf("cargo", "ndk")
        abis.get().forEach { args += listOf("-t", it) }
        args += listOf("--platform", apiLevel.get().toString(), "-o", out.path, "build", "-p", "talkloft-ffi")
        if (release.get()) args += "--release"
        execOps.exec {
            workingDir = this@CargoNdkTask.workDir.get().asFile
            environment("ANDROID_NDK_HOME", ndk.path)
            commandLine(args)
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
                    "Install it with sdkmanager \"ndk;<version>\" (the version is pinned by D-72 work E) " +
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
                    "). Install the version pinned in mise.toml (D-72 work E) or turn the Rust build off " +
                    "(talkloft.rust=false). See docs/guides/design/android.md \"빌드\".",
            )
        }
    }

    private fun copyOnnxRuntime(out: File) {
        if (onnxRuntimeDir.isPresent) {
            fsOps.copy {
                from(onnxRuntimeDir)
                include(abis.get().map { "$it/libonnxruntime.so" })
                into(out)
            }
        }
    }
}

val rustEnabled = providers.gradleProperty("talkloft.rust").map { it.toBoolean() }.getOrElse(false)
val onnxRuntimeDirProp = providers.gradleProperty("talkloft.onnxruntimeDir")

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
            onnxRuntimeDirProp.orNull?.let { onnxRuntimeDir.set(file(it)) }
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
