# 영어 팩 (`en`)

영어로 말한 것을 받아쓰는 언어 팩이다([D-76](../../docs/adr/d-76-language-packs.md), 형식은 [언어 팩 설계](../../docs/guides/design/language-packs.md)). 지금 판은 `rev 1`, **`status: experimental`** 이다.

## 이 언어의 받아쓰기 특징

- 띄어 쓰는 언어라 붙는 꼴이 없다(`text.suffixes: none`). 사전 치환은 앞뒤가 단어 경계일 때만 바꾼다.
- 존댓말 같은 말투 등급이 없다(`text.formality: none`). 평가의 말투 등급 유지율·종결 어미 유지율은 「해당 없음」이고, 격식을 올리지 않았는지는 사람이 본다.
- 필러: um, uh, er, hmm, 그리고 군말로 쓴 like·you know·I mean. 자기 수정: wait, actually / scratch that / no, I mean / sorry, I meant.
- 혼용 칸이 없다. 영어 화자가 한국어 등을 섞는 경우는 기여로 연다(D-76 「한국어·영어 기준 팩의 범위」).

## 사전

용어 8개(`talkloft` 와 STT 가 자주 띄어 쓰거나 대소문자를 틀리는 개발 용어)와 치환 8줄이다. 치환은 모두 대소문자를 가리지 않는 정규식이고, STT 가 한 낱말을 둘로 받아쓴 꼴(`git hub`, `type script`, `use effect`, `next dot js`)을 되돌린다. 항목은 이 저장소 기여자가 썼고 다른 사전·말뭉치에서 옮긴 것이 없다(라이선스 MIT, 저장소와 같다).

## 평가

평가 세트는 [`eval/`](eval/)(카드 22장, `dev` 18·`holdout` 4)이다. 보고는 [`eval/reports/`](eval/reports/)에 `summary.md` 만 둔다.

- **합성 음성 기준이다.** 오디오는 사람 녹음이 아니라 macOS `say` 합성 음성(Samantha·Daniel, 180 wpm)으로 [`eval/make-audio.sh`](eval/make-audio.sh)가 매니페스트의 `verbatim` 을 읽어 만든다. 합성 음성은 필러·자기 수정·발음 변이가 사람보다 깨끗해 결과가 좋게 나온다. 그래서 `experimental` 로 두고, 사람 녹음 세트(영어 화자 기여)로 `stable` 을 정한다(D-76 사용자 결정 4).
- 평가 설정은 [`eval/config/`](eval/config/)다(새 설정 DB 처음 값에서 LLM 체인만 비움).

```sh
packs/en/eval/make-audio.sh ~/talkloft-eval/en          # 오디오 폴더는 저장소 밖
talkloft eval --manifest packs/en/eval/manifest.yaml --audio-dir ~/talkloft-eval/en \
  --config-dir packs/en/eval/config --pack packs/en
```

## 알려진 한계

- 평가가 합성 음성뿐이다(위).
- 첫 평가는 LLM 정리 없이 STT·사전 치환까지만 쟀다(그 기기에 LLM 키·로컬 모델이 없었다). LLM 정리의 답변·요약 실패·필러 지우기·자기 수정은 아직 재지 않았다 — 첫 보고의 「남은 것」.
- 출력 검사의 길이 비율 범위(스타일별 0.4~2.0, D-45)는 한국어로 정한 값이다. 영어에 맞는지는 LLM 정리를 돌린 평가로 본다(D-76 「확인할 것」).
- 이 판 전에 설치한 기기는 `ai_coding` 프로필에 `stt.language: ko` 가 저장돼 있어, 받아쓰기 언어를 영어로 골라도 그 프로필은 한국어로 받아쓴다. 앱이 지우지 않으므로 그 프로필에서 언어 칸을 고친다([D-80](../../docs/adr/d-80-ai-coding-stt-language-follows-the-pack.md)). 새 설치는 해당 없다.
