# D-32 macOS 개발 빌드 식별자와 Silero VAD 모델 파일

- 상태: 확정 (2026-10-15). [D-25](d-25-distribution.md)와 [D-22](d-22-models.md)를 보완한다.
- 설계: [docs/guides/design/distribution.md](../guides/design/distribution.md) 「지금: 권한이 풀리지 않게 하기」, [docs/guides/design/models.md](../guides/design/models.md) 「카탈로그」

## 결정

- macOS 개발 빌드는 `scripts/macos-dev-build.sh`로 만든다. 앱 번들 식별자는 `dev.talkloft.desktop`, CLI 서명 식별자는 `dev.talkloft.cli`로 고정한다. 스크립트는 CLI를 번들 안 `Contents/MacOS/talkloft`에 넣는다.
- Silero VAD 모델 파일(`silero_vad_v4.onnx`)은 앱 번들 빌드가 `scripts/fetch-silero-vad.sh`로 고정 주소에서 받아 sha256을 확인한 뒤 앱 리소스에 넣는다. 번들 빌드(번들 전용 Tauri 설정 `tauri.bundle.conf.json`)만 이 파일을 요구한다. 개발자와 시험은 같은 스크립트로 받아 환경 변수 `TALKLOFT_SILERO_MODEL`로 준다.
- 모델 파일은 저장소에 넣지 않는다. 출처와 sha256은 `THIRD_PARTY_NOTICES.md`에 적는다.

## 근거

- 번들 식별자와 서명 식별자는 macOS 접근성 권한(TCC)과 키체인 허락 판정에 들어간다. 나중에 바꾸면 이미 준 권한이 풀린다.
- 파일이 없으면 기본 설정(`vad.backend: silero`)으로는 녹음을 열지 못한다. 받는 길이 하나여야 앱 빌드와 개발자가 같은 파일을 쓴다.
- 저장소에 바이너리를 두면 이력에 영원히 남는다. 고정 주소와 sha256으로 같은 파일을 보장할 수 있다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| 개발 빌드 식별자를 다른 이름으로 | 지금 값으로 이미 권한을 받은 기기가 있고, 바꿀 이유가 없다 |
| Silero 모델 파일을 저장소에 커밋한다(MIT, 약 1.8 MB) | 위 근거 셋째 |
| 개발 기본값을 `vad.backend: earshot`으로 | 앱과 평가(D-13)가 다른 VAD를 쓰게 된다 |
