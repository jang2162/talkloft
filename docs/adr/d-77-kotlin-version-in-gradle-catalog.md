# D-77 JVM 바인딩 시험의 Kotlin 판은 Gradle 판 목록이 정한다

- 상태: 확정 (2026-11-26). 사용자 결정: [D-72](d-72-android-ffi-boundary.md) 결정 5 를 보완한다 — Kotlin 판은 `apps/android/gradle/libs.versions.toml` 이 정본이고 `mise.toml` 에는 JDK 만 둔다.
- 원본: D-72 「사용자 결정」 5(「JDK·Kotlin 을 개발 도구(`mise.toml`)에 더하고, 생성된 Kotlin 바인딩을 JVM 에서 호스트 라이브러리로 부르는 시험을 CI 에 둠」)와 「구현 나누기」 E 줄, [D-72 작업 E 판단 기록](../superpowers/reports/2026-11-26-android-build-e.md) 「브리프·문서에 없던 판단」, 그 리뷰의 「고칠 것 2」.
- 설계: [Android 앱](../guides/design/android.md) 「판」·「빌드」, [저장소와 크레이트 구조](../guides/design/workspace.md) 「테스트와 CI」의 「FFI 바인딩」 줄

## 결정

- JVM 바인딩 시험(`apps/android` `:core-bridge` 의 `RealFfiTest`)과 Android 앱을 컴파일하는 Kotlin 의 판은 **`apps/android/gradle/libs.versions.toml` 의 `kotlin` 하나**가 정한다(2026-11-26: 2.4.21). Android Gradle 플러그인에 든 Kotlin 이 그 판으로 돈다.
- `mise.toml` 에는 JDK(`java`)만 둔다. Kotlin 컴파일러(`kotlin`)는 두지 않는다.
- D-72 결정 5 의 나머지(JDK 를 개발 도구로 고정, JVM 바인딩 시험을 CI 에 둠)는 그대로다. 그 시험은 CI `ffi-bindings` 잡이 돈다.

## 근거

- **Gradle 빌드는 mise 의 Kotlin 을 쓰지 않는다.** 시험은 Gradle 단위 시험으로 돌고, 컴파일러는 Gradle 이 판 목록대로 받아 온다. `mise.toml` 에 `kotlin` 을 두어도 어떤 빌드·시험도 그것을 부르지 않는다.
- **두 곳에 적으면 어긋난다.** 판 목록과 `mise.toml` 이 모두 Kotlin 판을 말하면, 한쪽만 올린 변경이 조용히 지나가고 사람은 어느 쪽이 실제로 쓰이는지 알 수 없다. 정본을 하나로 두면 결정 5 의 뜻(사람과 CI 가 같은 판)이 판 목록 하나로 지켜진다.
- D-75 작업 A 가 같은 까닭으로 `mise.toml` 에 Kotlin 을 더하지 않았고, D-72 작업 E 가 그것을 이어받았다.

## 대가

- `mise install` 만으로는 명령줄에서 `kotlinc` 를 쓸 수 없다. 저장소 안의 Kotlin 은 모두 Gradle 로 빌드하므로 지금은 쓸 곳이 없다.
- 개발 도구의 판이 두 파일(`mise.toml` 의 JDK·cargo-ndk 등, `libs.versions.toml` 의 Kotlin·AGP·NDK)로 나뉜다. 각 파일의 주석이 다른 쪽을 가리킨다.

## 확인할 것

- Gradle 밖에서 Kotlin 을 직접 컴파일하는 일(스크립트, 다른 Kotlin 프로젝트)이 생기면, 그 도구가 판 목록과 같은 판을 쓰도록 이 결정을 다시 본다.
- Kotlin 판을 올릴 때는 `libs.versions.toml` 의 `kotlin` 한 줄과 Compose 컴파일러 플러그인(같은 판을 참조)만 바꾼다. `mise.toml` 은 바꾸지 않는다.
