pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        // rustls-platform-verifier 의 Kotlin 구성 요소(aar)는 Maven Central 에 없고 그 저장소의 maven-archive 가지에만 있다
        // (crate README 「Gradle Setup」). 이 저장소에서는 그 묶음 하나만 받는다.
        maven {
            url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
            content { includeModule("org.rustls", "rustls-platform-verifier") }
        }
    }
}

rootProject.name = "talkloft-android"

include(":app")
include(":core-bridge")
include(":lint-rules")
