# D-81 Android 앱은 WorkManager 가 더하는 권한 가운데 `WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED` 를 남긴다

- 상태: 확정 (2026-11-28). 코디네이터 판단, 사용자가 바꿀 수 있음. [D-75](d-75-android-ime-app.md) 「개인정보」의 「권한 목록」을 보완한다.
- 원본: [D-72](d-72-android-ffi-boundary.md) 사용자 결정 4(켜져 있으면 WorkManager 15분 주기, 조건 「네트워크 연결됨」), [D-75 작업 E 판단 기록](../superpowers/reports/2026-11-28-android-sync-e.md) 「브리프에 없던 판단」 7, [Android 앱](../guides/design/android.md) 「매니페스트」.

D-75 「권한 목록」은 `RECORD_AUDIO`·`INTERNET`·`ACCESS_NETWORK_STATE`·`CAMERA`·`VIBRATE` 다섯을 적었다. 작업 E 가 D-72 사용자 결정 4 대로 WorkManager 를 들이자 합친 매니페스트에 WorkManager 라이브러리의 권한 셋(`WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED`·`FOREGROUND_SERVICE`)이 더해졌다. 셋 다 사람에게 묻는 권한(위험 권한)은 아니다.

## 결정

1. **`WAKE_LOCK` 을 남긴다.** WorkManager 가 작업을 돌리는 동안 깨움 잠금을 잡는 길이 있어, 빼면 그 길에서 `SecurityException` 이 날 수 있다.
2. **`RECEIVE_BOOT_COMPLETED` 를 남긴다.** 기기를 다시 켠 뒤 WorkManager 가 15분 주기 작업을 다시 거는 데 쓴다. 빼면 재부팅 뒤 앱이나 키보드를 쓰기 전까지 주기가 멈춘다 — D-72 사용자 결정 4 의 「오래 키보드를 열지 않은 휴대폰도 옛 사전으로 받아쓰지 않게」를 재부팅에서 깨뜨린다.
3. **`FOREGROUND_SERVICE` 는 뺀다**(매니페스트 `tools:node="remove"`). 이 앱은 포그라운드 작업(`setForeground`)을 쓰지 않고, D-75 「권한 목록」의 「포그라운드 서비스 권한은 첫 판에 없다」를 지킨다.
4. 그래서 Android 앱의 권한 목록은 D-75 의 다섯에 `WAKE_LOCK`·`RECEIVE_BOOT_COMPLETED` 를 더한 일곱이다(AndroidX core 가 더하는 앱 자신의 서명 권한 `DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION` 은 따로 센다). `ManifestTest` 가 합친 매니페스트로 이 목록을 고정한다.

## 고르지 않은 것

| 길 | 고르지 않은 까닭 |
| --- | --- |
| `RECEIVE_BOOT_COMPLETED` 도 뺌 | WorkManager 는 다음 프로세스 시작 때(`ForceStopRunnable`) 작업을 다시 걸므로 기본 키보드가 talkloft 면 부팅 뒤 첫 입력에서 되살아난다. 그러나 그 전까지 주기가 멈추고, 기기로 확인하지 않은 추론이다. 권한 하나를 덜려고 주기 동기화의 약속을 줄이지 않는다 |
| WorkManager 대신 `JobScheduler` 를 직접 씀 | 같은 권한이 필요하고(지속 작업은 `RECEIVE_BOOT_COMPLETED`) 재시도·조건·Doze 처리를 다시 쓴다. D-72 가 WorkManager 를 정했다 |
| 셋 다 남김 | 쓰지 않는 권한을 들고 있을 까닭이 없다 |

## 대가

- 권한 목록이 D-75 에 적은 것보다 둘 늘었다. 둘 다 설치 때 묻지 않는 일반 권한이지만, 앱 정보 화면과 Play 의 데이터 보안 양식(배포 결정은 다음으로 넘김)에는 보인다.
- 기기 확인(D-75 작업 F): 재부팅 뒤 앱·키보드를 쓰기 전에 주기 작업이 실제로 도는지는 사람이 본다(android.md 「릴리스 확인」).
