# D-76 작업 D 판단 기록: 영어 팩과 평가

- 날짜: 2026-11-28. 브랜치 `feat/packs-en-d`(시작 커밋 `887a2af`). 무음 트랙(합성 음성은 `say -o` 로 파일에만 썼다).
- 원본: [D-76](../../adr/d-76-language-packs.md) 「한국어·영어 기준 팩의 범위」·「평가」·사용자 결정 4(합성 음성 카드 20장 남짓, `experimental`)·「구현 나누기」 D 줄. 설계: [언어 팩](../../guides/design/language-packs.md) 「영어 팩」(이 작업이 더함), [평가](../../guides/design/evaluation.md) 「지표」 언어 팩 문단.
- 앞 작업이 넘긴 것: [작업 B](2026-11-26-language-packs-b.md) 판단 8·9·10(`eval --pack`, 말투 방식, `PackSource::File`), [작업 C](2026-11-28-language-packs-c.md) 「남은 것」.

## 한 것

- **영어 팩 `packs/en/pack.yaml`**(rev 1, `experimental`, MIT): `stt.language: en`, 붙는 꼴·말투 `none`, 언어 자리 줄 다섯(한국어 팩 2~6째 줄과 같은 자리·역할), 고정 예시 넷(답하지 않는 질문·요청 둘), 스타일 예시 셋, 용어 8·치환 8(대소문자 무시 정규식)·치환 시험 10. 혼용 칸 없음. 한국어 팩과 함께 내장(`BUNDLED_SOURCES`, `id` 순). `talkloft packs check packs/en --license MIT` 통과, `packs test` 10/10.
- **`talkloft eval --pack <팩> [--mixed <코드,…>]`**, `eval score --pack <팩>`. 팩 원문 sha256·판·출처·혼용·방식을 `summary.md` 머리(「언어 팩」, 「STT 언어(프로필별)」 줄)와 `config.snapshot.yaml` 끝 `language_pack:`·`--json` 의 `run.language` 에 남긴다.
- **지표 범위(`talkloft_eval::Applicable`)**: 말투 방식 `none` 이면 말투 셋 「해당 없음」(분류기를 떼어 냄), `keep_korean` 없는 세트는 과잉 복원율 「해당 없음」, 붙는 꼴 `none` 이면 WER(`STT WER`·`최종 WER`, 기록). 값 칸 「해당 없음」·발화 수 0 은 「-」(재지 않음)와 다르다. 범주별 표도 같다.
- **평가 세트 `packs/en/eval/`**: 카드 22장(`cards.md`, dev 18·holdout 4), 정답 `manifest.yaml`, 합성 오디오 스크립트 `make-audio.sh`, 평가 설정 `config/`, 첫 보고 `reports/`(3개 + `README.md`). `packs/ko/eval/README.md`(한국어 세트는 `eval/` 을 가리킴), `packs/en/README.md`.
- **문서**: `language-packs.md`(상태, 「영어 팩」 절, 말투 방식 문단, 방식 표), `evaluation.md`(WER 행, 언어 팩 문단), `eval/README.md`(`--pack`).

## 브리프에 없던 판단

1. **`--pack` 은 설정을 고치지 않고 평가 환경에서 조립한다.** 설정 값(`Settings`)에 팩을 넣어 가져온 팩처럼 쓰면 출처가 `imported` 가 되고 프로필마다의 `language` 덮어쓰기를 문서 단위로 지워야 한다. 그래서 CLI 의 `PackRun`(합친 사전·치환기)이 `Assembly::stt_settings`·`cleaner` 와 같은 조립을 그 언어 층으로 한다 — STT 요청은 앱의 값에서 언어·용어·팩 판 세 칸만 바꾼다. 출처는 `file`(`PackSource::File`, 내장 팩 `id` 로 주면 `bundled`)이다. host 의 조립을 바꾸지 않았다(경계).
2. **`--pack` 은 모든 프로필에 같은 팩·혼용 언어를 쓴다.** 「그 실행에만 주 언어 팩으로 씀」을 프로필 고르기보다 앞세웠다. 평가 치환기가 원래 프로필을 받지 않는(`PipelineEnv::replacer`) 것과도 맞는다.
3. **STT 언어는 사용자의 `stt.language` 가 팩보다 앞선다(앱과 같다).** 바꾸지 않고 팩과 다른 프로필을 경고하고 머리 줄에 남긴다. 평가 세트가 맞는 언어로 돌았는지 보고에서 바로 보이게 하려는 것이다.
4. **WER 판정은 붙는 꼴 방식 `none` 으로 한다.** 팩에 「띄어 쓰는 언어」 칸이 없다. 붙는 꼴이 없는 언어는 공백 단위가 낱말이고, 한국어는 띄어쓰기 정답이 하나가 아니라 공백을 지운 CER 만 본다(evaluation.md). 띄어 쓰지 않는 언어(일본어·중국어) 팩이 오면 다시 본다 — D-76 「확인할 것」의 `skip_llm_max_words` 항목과 같은 때.
5. **WER 정규화는 문장부호를 지우되 경계로 쓰지 않는다**(`don't` → `dont`, `Next.js` → `nextjs` 한 낱말). CER 과 같은 정규화에서 공백만 남긴 것이라 두 지표를 같은 기준으로 읽는다.
6. **한국어 실행은 그대로다.** 팩을 주지 않으면 `Applicable::default()`(말투·과잉 복원율, WER 없음)이고 `items.jsonl` 에 WER 칸이 없다(`skip_serializing_if`). `summary.md` 에는 WER 두 행이 「해당 없음」으로 더해진다(표 꼴을 언어와 무관하게 하나로 두었다). 기존 시그니처(`score_outputs`, `*::from_items`)는 남기고 범위를 받는 `*_in` 을 더했다.
7. **과잉 복원율의 「해당 없음」은 고른 split 의 매니페스트에서 정한다**(어느 발화에도 `keep_korean` 이 없을 때). 「매니페스트에 그 칸이 있을 때만」을 발화마다가 아니라 세트 단위로 읽었다 — 세트 안에서 그 칸이 빈 발화는 지금처럼 발화 수에서 빠진다.
8. **`eval compare` 는 범위를 모른다**(`items.jsonl` 만 읽음). WER 은 잰 발화가 있으면 내고, 말투 「해당 없음」은 「-」로 보인다.
9. **합성 오디오는 매니페스트의 `verbatim` 을 읽는다.** 카드(의도)와 따로 대본을 두면 정답과 어긋날 수 있다. 사람이 녹음할 때는 카드만 보고 말하고 `verbatim` 을 고친다(`cards.md` 머리). `make-audio.sh` 는 YAML 파서를 깔지 않으려고 `- id:` 와 한 줄 큰따옴표 `verbatim:` 만 읽는다(매니페스트 머리에 그 약속을 적었다).
10. **음성은 Samantha(en_US)·Daniel(en_GB) 을 번갈아, 180 wpm, 앞 300 ms·뒤 200 ms 무음.** 한 음성만 쓰면 그 음성에만 맞는 결과가 된다. `say` 는 같은 입력에서도 파일 길이가 조금 다를 수 있었다(22개 중 2개, 50~120 ms) — `duration_ms` 는 보고에 쓴 오디오의 값이고 `voices.tsv` 가 오디오 폴더에 남는다.
11. **평가 설정 `packs/en/eval/config/` 를 커밋했다.** 새 설정 DB 처음 값에서 LLM 체인만 비웠다. 다시 돌리는 사람이 같은 조건을 얻게 한다. 처음에는 `ai_coding` 의 `stt.language: ko` 도 여기서 뺐는데, D-80 이 기본값에서 그 줄을 빼 평가 설정은 기본값과 그 줄이 같아졌다(첫 보고는 그 줄을 뺀 설정으로 돌았으므로 결과가 같다).
12. **영어 팩에 스타일 뒤 줄은 두지 않았다.** 한국어 팩의 `style_rules.polished`(존댓말 유지)는 영어에 해당이 없고, 「격식 유지」는 언어 자리 첫 줄에 있다.

## 첫 평가

`packs/en/eval/reports/README.md` 에 조건과 관찰을 적었다. 요약: dev(18, fast) STT CER 0.8%·STT WER 5.8%·용어 정확도 STT 65.4% → 치환 후 69.2%, realtime 꼬리 지연 p90 294 ms(LLM 없음). 모델 `qwen3-asr-1.7b` Q8_0(GPU). 걸린 시간 dev fast 6초·holdout fast 2초·dev realtime 103초. **LLM 정리는 돌리지 않았다**(키·로컬 모델 없음). 받아쓴 글에 용어 목록 덤프(D-43)는 없었다.

## 시험과 구분력

| 시험 | 본 것 | 되돌린 코드 → 결과 |
| --- | --- | --- |
| config `tests/packs.rs` `bundled_english_pack_is_the_d76_english_pack`, `bundled_pack_validates_against_the_committed_schema`(en 포함) | 내장 영어 팩의 값·순서 | `BUNDLED_SOURCES` 에서 en 을 뺌 → 둘 다 실패 |
| CLI `a_pack_run_dictates_every_profile_with_that_pack` | 치환·STT 언어·용어·팩 판·정리 프롬프트 언어 자리(한국어 줄 없음, 답변 금지 줄 앞) | STT 세 칸을 바꾸지 않음 → 실패, 정리기에 기본 층(ko) → 실패, en 내장 뺌 → 실패 |
| eval `tests/languages.rs` 넷 | WER 정규화·합산, 해당 없음 행·칸, 머리 줄, 한국어 `items.jsonl` 에 WER 없음 | 분류기를 떼지 않음 → 1 실패, 「해당 없음」 끔 → 3 실패, WER 늘 잼 → 1 실패, 공백도 지움 → 3 실패 |

**리뷰 뒤 더한 것:** 설정 창의 받아쓰기 언어 목록은 안정 팩을 실험 팩보다 먼저 보인다(그 안에서는 `id` 순, `settings_screen::language::dictation_view`) — `id` 순 그대로면 실험 「영어」가 기본 「한국어」 위에 왔다. 시험 `switching_the_dictation_pack_drops_mixed_languages_the_new_pack_lacks` 가 `[ko, en]`, 가져온 안정 팩 `ja` 를 더한 뒤 `[ja, ko, en]` 을 본다. CLI `packs list` 와 검증의 순서는 `id` 순 그대로다. host `sync/tests.rs` 의 「내장 팩은 아직 `ko` 하나라」 주석을 고쳤다. 기본 `profiles.yaml` 은 D-80 대로 바꿨다.

내장 팩이 둘이 되어 「내장 팩은 `ko` 하나」를 가정한 시험 넷을 고쳤다: CLI `tests/packs.rs` `list_and_show_read_the_bundled_packs`, config `tests/imported_packs.rs` `an_imported_pack_with_a_bundled_id_replaces_it_on_this_device_until_removed`, 데스크톱 `settings_screen::tests` 둘(첫 칸 대신 `id` 로 찾음). 한국어 바이트 동일 시험(`korean_pack_assembly_is_byte_identical_to_phase1` 등)은 고치지 않고 그대로 통과한다.

## 남은 것

1. **(D-80 으로 정함)** 새 설정 DB 의 `ai_coding` 프로필이 `stt.language: ko` 를 적어 두었다(`crates/config/defaults/profiles.yaml`). 사용자가 받아쓰기 언어를 영어로 골라도 그 프로필은 한국어로 받아쓴다(사용자 값이 팩보다 앞선다, D-76). 1단계에서 넣은 줄이고 이 작업의 경계(packs·eval) 밖이라 고치지 않았다. 고치려면 그 줄을 지우는 판(새 설치만 바뀜, 한국어 결과는 같음 — 팩이 `ko`)과, 이미 그 값이 저장된 설정 DB 를 어떻게 할지(설정 DB 처음 값 넣기가 내장 기본값과 같은 값을 거르지만 프로필 `stt.language: ko` 는 내장 기본값이 아니라 저장돼 있을 수 있다)를 정해야 한다 — 설정 창의 받아쓰기 언어 칸(작업 C)이 그 프로필을 알리지 않는다. → 리뷰 뒤 [D-80](../../adr/d-80-ai-coding-stt-language-follows-the-pack.md)(코디네이터 판단): 기본 `profiles.yaml` 에서 그 줄을 빼고, 기존 설정 DB 는 손대지 않고 알리지도 않는다.
2. **LLM 정리를 넣은 영어 평가.** 키나 로컬 모델 서버가 있는 기기에서 `packs/en/eval/config/config.yaml`·`profiles.yaml` 의 체인을 채워 돌린다. 답변·요약 실패, 필러·자기 수정, 출력 검사 길이 비율(D-76 「확인할 것」)을 그때 본다.
3. **말투 방식을 앱 흐름(트레이스·미리보기의 말투 비교)에 넘기기.** 영어 문장은 `ko_speech_levels` 에서 모두 판단 불가라 거짓 표시는 없지만, 방식 이름대로 고르게 하는 일은 host·데스크톱 몫이다.
4. **사람 녹음 세트**(영어 화자 기여)로 `stable` 판정.
5. **옛 판 기기의 보류 문구가 어긋난다.** 영어 팩 전의 앱(내장 팩 `ko` 하나)이 다른 기기에서 `language.primary: en` 을 받으면 작업 F 의 보류 사유 `missing_language_packs`(`en`)로 사전 몫을 보류하고 「그 팩을 이 기기에 가져오면 적용돼요」 꼴로 알린다. `en` 은 내장 팩이라 맞는 길은 가져오기가 아니라 앱 업데이트다. 옛 판 앱의 문구는 이미 나간 것이라 이 판에서 고칠 수 없고, 다음에 내장 팩을 더할 때를 위해 「받은 값이 이 앱이 모르는 `id` 이면 가져오기와 앱 업데이트 둘 다 안내」로 문구를 바꿀지 작업 F 의 문구 자리에서 정한다.
6. 사람이 확인할 것(음성 트랙): 설정 창 받아쓰기 언어 목록에 「영어 · rev 1 · 실험」이 보이는지, 영어 팩을 고른 프로필로 실제 앱에서 영어 발화가 정리·붙여넣기까지 되는지(D-76 「구현 나누기」 끝 항목).
