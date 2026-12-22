# 프로젝트 참조 문서

아래 작업을 할 때는 **시작하기 전에** 그 파일을 읽는다. 작업 영역별 설계 문서는 [구현 안내](docs/guides/implementation-guide.md) 「문서 지도」에 있다.

| 언제 | 읽을 파일 |
| --- | --- |
| 실제 앱에서 소리로 확인할 때(스피커로 튼 `say -v Yuna` 를 내장 마이크로 받아도 된다), 또는 다른 세션이 그 확인을 하는 동안 작업할 때 | `docs/adr/d-53-two-track-roadmap.md` |
| 받아쓰기 결과가 이상해 STT 단계부터 다시 돌려 볼 때(`history.keep_recent_audio`, `replay --from stt`) | `docs/guides/design/playground.md` |
| 실제 앱을 확인하거나(에이전트가 소리·합성 키로 확인할 때 포함), 그 절차를 고칠 때 | `docs/guides/manual-check.md` |
| 서명, 출시 스크립트, `release.yml`, 자동 업데이트를 고치거나 새 판을 낼 때 | `docs/guides/design/distribution.md` |
| Android 앱을 고칠 때 | `docs/guides/design/android.md` |
| Rust 와 Kotlin 의 경계(`crates/ffi`)를 고칠 때 | `docs/guides/design/ffi.md` |
| 평가를 돌리거나 평가 세트를 고칠 때 | `eval/README.md` |
| 받아쓰기 언어 팩을 고치거나 더할 때 | `packs/README.md` |
