# 평가 세트

설계: [docs/guides/design/evaluation.md](../docs/guides/design/evaluation.md)

## 파일

| 파일 | 내용 |
| --- | --- |
| [`cards.md`](cards.md) | 녹음할 때 보는 의도 카드 50장 |
| [`manifest.yaml`](manifest.yaml) | 발화별 정답과 메타데이터 |
| `reports/` | 결정에 쓴 실행 요약 |

오디오(WAV)는 저장소에 넣지 않는다. 별도 개인 저장 공간에 두고 `TALKLOFT_EVAL_AUDIO` 환경 변수로 경로를 지정한다.

## 녹음

1. 평소 작업 자리에서 맥북 프로 내장 마이크로 녹음한다(기준). 독에 USB 마이크가 연결돼 있으면 동시에 녹음해 참고용으로 둔다. 맥북 덮개는 연 상태로 둔다(닫으면 내장 마이크가 꺼진다).
2. `cards.md`의 카드를 하나씩 보고, 문장을 미리 만들지 말고 평소처럼 말한다. 필러나 말 바꾸기가 나와도 다시 녹음하지 않는다.
3. 파일 이름은 카드 ID + 마이크로 한다(`code-001.builtin.wav`, 선택으로 `code-001.usb.wav`). 형식은 16 kHz 모노 16비트 PCM WAV.
4. 앞뒤 무음은 자르지 않는다.

## 정답 작성

녹음을 들으며 `manifest.yaml`에 발화마다 적는다.

- `verbatim`: 말한 그대로. 필러, 반복, 고치기 전 표현 모두 포함. 영어 용어는 영어 철자로 적는다(말한 "리액트" → `React`).
- `expected`: 그 프로필 스타일로 실제로 입력되길 원하는 최종 텍스트.
- `terms`: 정확한 철자와 대소문자로 나와야 하는 영어 용어.
- `keep_korean`: 한글로 남아야 하는 외래어(서버, 로그인 등).
- `duration_ms`: 오디오 길이.
