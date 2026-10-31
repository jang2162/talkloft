# 순서 1(앱에서 LLM 정리) 수동 확인 기록

- 날: 2026-11-01
- 대상: main `2e3df5d`(순서 1 병합 `5037479` 뒤 ruler 설정 커밋 하나)을 `scripts/macos-dev-build.sh`로 빌드하고 앞서 쓰던 앱과 같은 인증서(`Developer ID Application: byeonghyun jang`)로 서명한 개발 빌드
- 관련: [D-47](../../adr/d-47-feature-first-roadmap.md) 순서 1, [D-48](../../adr/d-48-llm-settings-screen.md), [설정](../../guides/design/config.md) 「설정 화면: 정리 방식(LLM)」, [첫 실행 안내](../../guides/design/onboarding.md) 「정리 방식(LLM)」

사용자가 앞 다섯 항목(아래 「본 것」)을 본 뒤 나머지 확인을 넘기고 순서 2(앱별 프로필)로 가기로 했다. 넘긴 항목은 아래 「넘긴 것」에 남긴다.

## 확인 전 설정

D-27에 따라 이 기기의 설정은 새 기본값(D-44·D-06·D-07)으로 바뀌지 않았다. 확인 전 `talkloft settings export` 결과:

- `stt.default: local`(기본값), `local`의 모델은 whisper-large-v3-turbo. Qwen3-ASR-1.7B는 따로 둔 제공자 `local-qwen`에만 있었다.
- `llm.chain: [anthropic-fast, local]`(「API 먼저」).
- `anthropic-fast.model`이 설계 예시의 자리표시 `<빠른 소형 등급 모델>`이었다. 이대로면 API 정리는 매번 실패하고 로컬로 넘어간다.
- `local`은 `http://localhost:11434/v1`(Ollama)·`qwen3:8b`였다. 이 맥에는 Ollama가 없고 LM Studio만 있다.
- 기기 메모리는 48GB라 24GB 경고는 뜨지 않는 쪽만 볼 수 있다.

## 본 것

사용자가 화면에서 보고 「확인 완료」로 답했다. 화면으로 본 것 가운데 저장된 값은 `settings export`로 다시 봤다.

| # | 항목 | 결과 |
| --- | --- | --- |
| 1 | 기본 설정 → STT 모델을 Qwen3-ASR-1.7B로 | 통과. `stt.providers.local.model: Qwen3-ASR-1.7B`(카탈로그 ID 표기. 런타임은 대소문자를 가리지 않고 비교한다), `quant: q8_0` 그대로 |
| 2 | 「정리 방식」 처음 모습(방식 「API 먼저」, 프로필 줄, 전송 안내, 48GB라 24GB 경고 없음) | 통과(사용자 답) |
| 3 | 서버 꺼짐에서 「찾기」 → 찾지 못함과 설치 안내 링크, 링크가 브라우저로 열림 | 통과(사용자 답) |
| 4 | LM Studio를 켜고 「찾기」 → 주소 저장, 모델 목록 | 주소는 통과: `llm.providers.local.base_url: http://localhost:1234/v1`. **모델은 확인 뒤에도 `qwen3:8b` 그대로였다.** 목록에서 골랐는데 저장되지 않은 것인지, 고르지 않은 것인지는 사용자 답을 받지 못했다(아래 「남은 것」) |
| 5 | API 모델 빈 값 거부, 「기본 모델로」 | 통과. `llm.providers.anthropic-fast.model: claude-haiku-5-5` |

## 넘긴 것

- 「정리 방식」: 방식 바꾸기 저장과 쓰지 않는 칸 흐림, 전송 안내 조건, 서버가 꺼지면 모델 칸이 글칸으로 바뀌는 것.
- 첫 실행 안내 다시 실행 6단계: 로컬 서버 고르기, 실제 Anthropic 키로 「키 저장하고 확인」(잘못된 키·네트워크 끊김 포함), 「지금 키로 API만 쓰기」, LLM 없이, 같은 값이면 「그대로 뒀어요」.
- 받아쓰기: 5단어 넘는 발화의 알약 「정리 중 · 제공자」와 정리된 문장 입력(지연), 키 없음·서버 꺼짐 폴백(3.5초 안에 원문), 4단어 이하 건너뛰기, 정리 중 취소, `retry_last` 다시 정리, 긴 제공자 이름 말줄임(라이트·다크).

## 남은 것

- 4번의 로컬 모델 저장: 「찾기」로 LM Studio를 고른 뒤 목록에서 모델을 골랐을 때 `llm.providers.local.model`이 바뀌는지 다시 본다. 확인 시점에 LM Studio 목록에는 `gemma-4-e4b-it-mlx`가 있었다. 이 값이 `qwen3:8b`로 남아 있으면 로컬 정리는 LM Studio에서 없는 모델 오류로 실패하고 원문이 입력된다.
- 위 「넘긴 것」은 순서 2의 수동 확인 때 함께 보거나, 사용자가 따로 정한다.
