<!-- source: README.md @ v0.1.0 -->
<p align="center"><a href="README.md">English</a> | <b>한국어</b></p>

<h1 align="center">Talkloft</h1>

<p align="center">말하면 다듬어진 글이 커서 자리에 들어갑니다. 어디서 처리할지는 직접 고릅니다: 내 기기, 내 서버, 또는 내 API 키.</p>

<!--
스크린샷 자리(docs/guideline/public-docs/01-images.md). 출시 전에 앱 이름이 바뀔 수 있어 아직 찍지 않았다.
이름이 정해지면 한국어 화면을 찍어 docs/manual/images/ko/ 에 두고 이 주석을 아래로 바꾼다.

<p align="center">
  <img src="docs/manual/images/ko/preview-panel.png" width="700" alt="정리된 한국어 문장과 바뀐 낱말 하나를 표시한 미리보기 패널, 아래에 입력·고치기 키">
</p>

찍을 화면 목록: docs/superpowers/reports/2026-12-03-readme.md 「스크린샷」.
-->

## 소개

한국어로 생각하는 개발자는 흔히 한국어와 영어 개발 용어를 섞어 말합니다: 「main 브랜치에 push 하고 PR 올려 줘」. 일반 받아쓰기 도구는 영어 용어를 망가뜨리거나 말투를 바꿔 버립니다. Talkloft 는 말을 받아쓰고, 내 사전으로 용어를 고치고, 내 낱말과 말투를 지키라고 지시한 언어 모델로 글을 정리합니다. 그다음 결과를 지금 앞에 있는 앱에 입력합니다.

기본값으로는 모든 처리가 내 Mac 에서 일어납니다. 음성 인식이나 정리를 내 서버로 옮기거나, 내 키로 클라우드 API 에 맡길 수도 있습니다. Talkloft 는 Apple Silicon Mac 에서 영어가 섞인 한국어로 프롬프트·메시지·문서를 쓰는 사람을 위한 앱입니다.

## 주요 기능

- 어느 앱에든 받아씁니다: 단축키를 누르거나 탭하고 말하면, 정리된 글이 커서 자리에 입력됩니다.
- 목소리를 Mac 밖으로 내보내지 않습니다: 음성 인식은 기기에서 돌고, 정리는 Ollama·LM Studio 의 로컬 모델로 할 수 있습니다.
- 프로필로 앱마다 다르게 씁니다: 프로필마다 단축키, 말투, 음성 인식, 정리 설정을 따로 둡니다.
- 미리보기 패널에서 문장 단위로 확인하고, 문장을 고치거나 다시 말한 뒤 입력합니다.
- 선택 텍스트를 답장의 맥락으로 쓰거나, 바꿀 내용을 말해 선택 영역을 다시 씁니다.
- 플레이그라운드에서 정리를 다듬어 프로필로 저장하고, 통계 화면에서 사용량·아낀 시간·비용을 봅니다.
- 내 서버를 붙입니다: 원격·클라우드 음성 인식(Deepgram, ElevenLabs), 종단간 암호화하는 자체 동기화 서버, 자체 모델 릴레이.

내장 언어 팩은 한국어(안정, 영어 용어 섞임)와 영어(실험)입니다. 앱 화면은 한국어와 영어로 볼 수 있습니다.

## 설치

요구 사항:

- Apple Silicon(M1 이상) Mac. Intel Mac 은 지원하지 않습니다.
- macOS 13.4 이상.
- 메모리 16 GB 이상. 같은 Mac 에서 정리 모델까지 돌리려면 24 GB 이상을 권장합니다.
- 기본 음성 인식 모델(Qwen3-ASR-1.7B)을 받을 디스크 여유 공간 약 2.2 GB.

Talkloft 는 macOS 용만 출시합니다. Windows·iOS·Android 버전은 계획 중이며 아직 없습니다.

1. [최신 릴리스](https://github.com/jang2162/talkloft/releases/latest)에서 `Talkloft_<version>_aarch64.dmg` 를 받습니다.
2. `.dmg` 파일을 열고 **Talkloft** 를 **응용 프로그램** 폴더로 끌어 놓습니다.
3. **응용 프로그램** 폴더에서 Talkloft 를 엽니다.

릴리스는 Developer ID 인증서로 서명하고 Apple 의 공증을 받았으므로 macOS 가 경고 없이 엽니다. 릴리스마다 `.sha256` 파일도 있습니다. 받은 파일을 확인하려면 두 파일이 있는 폴더에서 아래 명령을 실행하세요.

```bash
shasum -a 256 -c Talkloft_<version>_aarch64.dmg.sha256
```

확인에 성공하면 파일 이름 뒤에 `OK` 가 출력됩니다.

## 빠른 시작

1. Talkloft 를 엽니다. **시작하기** 창이 여덟 단계를 차례로 안내합니다. **마이크** 와 **접근성** 접근을 허용하고, 음성 인식 모델을 받고, 정리 방식을 고르세요. 정리 방식이 없으면 Talkloft 는 사전 치환만 적용한 받아쓴 글을 입력합니다.
2. 아무 텍스트 칸이나 엽니다. 예를 들어 텍스트 편집기의 새 문서를 엽니다. 오른쪽 <kbd>Option</kbd> 키를 누른 채 말하고 키를 뗍니다.
3. 텍스트 커서 아래에 작은 녹음 알약이 뜨고 **받아쓰는 중**, 이어서 **정리 중** 을 보입니다. 그다음 정리된 글이 텍스트 칸에 입력됩니다.

길게 말할 때는 오른쪽 <kbd>Option</kbd> 키를 한 번 탭해 시작하고 다시 탭해 끝냅니다. 각 설정 단계는 [시작하기 문서](docs/manual/ko/getting-started.md)에 있습니다.

## 문서

- [시작하기](docs/manual/ko/getting-started.md)
- [데이터가 가는 곳](docs/manual/ko/data-and-privacy.md)
- [음성 인식과 정리를 어디서 돌릴지 고르기](docs/manual/ko/how-to/choose-where-it-runs.md)
- [앱마다 프로필 설정하기](docs/manual/ko/how-to/set-up-profiles.md)
- [입력하기 전에 글 확인하기](docs/manual/ko/how-to/review-before-typing.md)
- [선택 텍스트 쓰기](docs/manual/ko/how-to/use-selected-text.md)
- [플레이그라운드에서 정리 다듬기](docs/manual/ko/how-to/tune-cleanup-in-the-playground.md)
- [받아쓰기 언어 바꾸기](docs/manual/ko/how-to/change-the-dictation-language.md)
- [내 서버로 설정 동기화하기](docs/manual/ko/how-to/self-host-sync.md)
- [모델 릴레이 띄우기](docs/manual/ko/how-to/self-host-relay.md)
- [문제 해결](docs/manual/ko/troubleshooting.md)

## 기여하기

이슈와 풀 리퀘스트를 환영합니다. 개발 환경, CI 가 돌리는 확인, 언어 팩 기여 방법은 [CONTRIBUTING.md](CONTRIBUTING.md)(영어)에 있습니다.

## 라이선스

MIT License. 자세한 내용은 [LICENSE](LICENSE) 를 보세요. 다른 프로젝트에서 가져온 코드와 모델은 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 에 있습니다.
