# 영어 팩 평가 보고

각 파일은 `talkloft eval` 이 쓴 `summary.md` 그대로다(발화 ID·범주·수치만, 받아쓴 글 없음). `items.jsonl`·오디오는 넣지 않는다.

## 2026-11-28 첫 평가 (en rev 1, 합성 음성)

**합성 음성 기준이다.** 사람 녹음이 아니라 macOS `say` 로 매니페스트의 `verbatim` 을 읽은 오디오라 결과가 사람보다 좋게 나온다(D-76 사용자 결정 4). `stable` 판정에 쓰지 않는다.

| 파일 | split · 모드 | 발화 | 걸린 시간 |
| --- | --- | --- | --- |
| [20261128-en-dev-fast.md](20261128-en-dev-fast.md) | dev · fast | 18 | 6초(모델 올리기 포함, 캐시 적중 0) |
| [20261128-en-holdout-fast.md](20261128-en-holdout-fast.md) | holdout · fast | 4 | 2초 |
| [20261128-en-dev-realtime.md](20261128-en-dev-realtime.md) | dev · realtime | 18 | 103초(실제 속도 재생) |

- 오디오: `packs/en/eval/make-audio.sh`, 음성 Samantha(en_US)·Daniel(en_GB) 번갈아, 180 wpm, 앞 무음 300 ms·뒤 200 ms, 16 kHz 모노 16비트 PCM, macOS 27.2.1. `say` 는 같은 글·음성에서도 파일 길이가 조금 다를 수 있다(이 판에서 22개 중 2개가 50~120 ms) — `duration_ms` 는 이 보고에 쓴 오디오의 값이다.
- STT: 이 기기 기본 모델 `qwen3-asr-1.7b`(Q8_0, transcribe-cpp, GPU), 프로필 셋 모두 STT 언어 `en`. VAD Silero(pause 400 ms, max chunk 12000 ms).
- **LLM 정리는 돌리지 않았다.** 이 기기에 LLM 키(키체인을 읽지 않는 무음 트랙)와 로컬 모델 서버가 없어 평가 설정([`../config/`](../config/))의 LLM 체인을 비웠다. 그래서 최종 텍스트 = 사전 치환 결과이고, 최종 CER·WER 은 필러·자기 수정이 그대로 남은 값이다. 「답변·요약 확인 후보」의 en-fix 셋은 답변이 아니라 자기 수정을 지우지 않은 것(LLM 이 없다)이다.
- 실행 기기: Apple M5 Pro. 실행한 코드: 브랜치 `feat/packs-en-d` 커밋 `e6d4bba`.

관찰(dev, fast):

- STT CER 0.8%, STT WER 5.8%. 합성 음성이라 낮다.
- 영어 용어 정확도는 STT 65.4% → 치환 후 69.2%(14발화). 놓친 것은 대부분 대소문자·띄어쓰기다: 여러 낱말 용어(`React Testing Library`, `App Router`, `EXPLAIN ANALYZE`)를 소문자로, 식별자를 띄어서(`fetch user profile`, `invalidate queries`) 받아썼다. 팩 치환이 `use effect → useEffect` 를 되돌렸다. 철자가 틀린 것도 있다(`kubectl` → `Kubect`, `CrashLoopBackOff` → `crash loop. Back off`, holdout `TanStack Query` → `ten stack query`, `ECS` → `X`). LLM 정리와 사전 확장이 할 몫이다.
- 꼬리 지연(realtime, LLM 없음) p50 262 ms · p90 294 ms.
- 용어 목록 덤프(D-43): 받아쓴 글에 팩 용어 목록(`talkloft, GitHub, …`)이 나온 발화가 없다(D-76 「확인할 것」 영어 팩 용어 목록의 덤프).
