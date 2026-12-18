# 데스크톱 설명 문구 정리 판단 기록

사용자가 요청한 두 가지(2026-12-18)를 고쳐 병합하며 내린 판정을 남긴다.

- 설정 창의 「AI 티 나는」 설명 문구를 걷는다.
- 「다른 화면 문구도 같이 고쳐줘」.

「정보」 화면과 첫 실행 안내 9단계 「업데이트」는 [0.1.1 출시 준비](2026-12-18-release-0.1.1.md)가 먼저 고쳤다. 이 작업은 그 밖의 데스크톱 화면을 같은 기준으로 고친다.

고친 곳은 다음과 같다.

- 데스크톱 화면 문구: `apps/desktop/ui/src/i18n/{ko,en}/` 의 `errors.ts`·`notice.ts`, `settings/` 의 `frame`·`home`·`keys`·`onboarding`·`playground`·`prefs`·`profiles`·`relay`·`stats`·`sync`·`transfer`·`troubleshoot`
- 화면 코드: `apps/desktop/ui/src/settings/` 의 `Cleanup.tsx`·`Sync.tsx`·`Troubleshoot.tsx`(라벨에서 뺀 경고·설명을 그 줄의 힌트로 둔다), `DictationLanguage.tsx`(주석)
- 시험: `settings/render.test.ts` 에 둘을 더하고, 옛 문구를 기대하던 시험의 기대 문구를 고쳤다
- Rust 주석과 생성물: 옛 라벨을 「」 로 가리키던 주석 여섯 곳(`apps/desktop/src-tauri/src/settings_screen.rs`, `settings_screen/{language,llm,profiles}.rs`, `crates/config/src/settings/edit.rs`, `crates/core/src/playground/bench.rs`)과 다시 만든 `bindings.ts`
- 문서: 설계 [설정](../../guides/design/config.md)·[플로팅 UI](../../guides/design/floating-ui.md)·[언어 팩](../../guides/design/language-packs.md)·[플레이그라운드](../../guides/design/playground.md)·[통계](../../guides/design/stats-dashboard.md), [사람 확인 목록](../../guides/manual-check.md), 사용 설명서 두 쌍([실행 위치 고르기](../../manual/en/how-to/choose-where-it-runs.md)·[받아쓰기 언어 바꾸기](../../manual/en/how-to/change-the-dictation-language.md), 한국어 [실행 위치 고르기](../../manual/ko/how-to/choose-where-it-runs.md)·[받아쓰기 언어 바꾸기](../../manual/ko/how-to/change-the-dictation-language.md)), [README](../../../README.md)·[README.ko](../../../README.ko.md), [CHANGELOG](../../../CHANGELOG.md)

Rust 의 동작 코드와 칸 거절 문장(`fieldErrors`)은 바꾸지 않았다. 결정 문서는 새로 쓰지 않았다. 실제 앱을 띄우지 않는 무음 트랙 작업이다([D-53](../../adr/d-53-two-track-roadmap.md) 「두 트랙이 부딪히지 않게」). 실제 앱 확인은 아래 「실제 앱에서 볼 것」으로 넘긴다.

## 무엇을 했나

### 기준과 문구 규칙

[0.1.1 출시 준비](2026-12-18-release-0.1.1.md) 「문구 정리」의 기준 넷을 그대로 썼다.

1. **라벨 되풀이:** 화면 제목·라벨이 이미 한 말을 문장으로 다시 한다.
2. **구현 세부·괄호 덧말:** 파일·설정 키 이름, 괄호 덧말, 동작 순서 서술.
3. **군더더기:** 한 구절이면 될 것을 두세 문장으로 풀거나, 「~만」 뒤에 「그 밖에는 … 않아요」 같은 안심 덧말을 붙인다.
4. **설계 용어:** 「업스트림」「트레이스」「몫」「약한 조각」「사용자 층」「폴백」처럼 설계 문서의 말이 화면에 새어 나온다.

이 기준을 다음 화면에도 쓰도록 설계 [설정](../../guides/design/config.md) 「설정 창의 틀」에 「문구」 항목으로 남겼다. 규칙 문장의 원본은 그 항목이다. [플로팅 UI](../../guides/design/floating-ui.md) 「상태와 화면」은 녹음 알약·알림·미리보기 패널도 그 항목을 따른다고 가리킨다. 같은 절에 따로 있던 「구현 용어는 「자세히」 아래에 둔다」 항목은 새 항목에 합쳤다. 두 항목이 따로 있으면 예외(사용자가 직접 적는 값)를 한쪽만 말하게 된다.

### 바꾼 양

main 과 이 브랜치의 ko·en 사전을 불러 키마다 값을 견줘 셌고, `git diff` 의 더한 줄로 한 번 더 셌다.

| | 바꾼 문구 | 새 키 | 합 |
| --- | --- | --- | --- |
| ko | 67 | 5 | 72 |
| en | 63 | 5 | 68 |

- 키는 72개다. 지운 키는 없다.
- 영역별 키 수: 기본 설정(`prefs`) 13, 플레이그라운드 12, 동기화 10, 첫 실행 안내 8, 프로필 7, 통계 6, 릴레이·문제 해결 4씩, API 키·알림 2씩, 오류·시작 실패·홈·가져오기 1씩.
- en 이 넷 적은 것은 ko 만 걸린 문구가 있어서다(`playground.manyCallsBody`, `playground.save.manyCalls`, `prefs.cleanup.relayNoWarmUp`, 그리고 en 을 원래 문장으로 되돌린 `prefs.speech.footer`).
- 새 키 다섯은 라벨에서 뺀 설명·경고를 담는 힌트다: `prefs.cleanup.noLlmHint`, `sync.steps.mergeHint`·`replaceHint`, `sync.rotate.noRecoveryHint`, `troubleshoot.diagnostics.includeContentHint`.
- 조사 함수·문구 갈래·자리 표시자와 함수 인자 꼴은 그대로다. 그래서 `tsc` 가 ko·en 짝을 그대로 강제한다.

### 걷은 것과 남긴 것

- **걷은 것:** 라벨을 다시 말하는 문장, 설정 키 이름(`model_path`, `stt.providers`, `pipeline.relay`), 괄호 덧말, 「~만」 뒤의 「그 밖에는 … 않아요」 꼬리, 같은 화면의 다른 줄이 이미 하는 말, 설계 용어.
- **뜻을 그대로 둔 것:**
  - 데이터가 기기 밖으로 가는 문장(클라우드 STT·LLM 전송 표시, `sync.historyCost`, `onboarding.intro.apiHint` 의 「텍스트만」, `prefs.speech.checkHint`)
  - 되돌릴 수 없는 동작의 확인 문구
  - [D-71](../../adr/d-71-self-hosted-sync.md)·[D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)·[D-79](../../adr/d-79-sync-key-rotation-handover.md) 가 보이라고 정한 경고
- **건드리지 않은 것:** 2026-12-17·18 에 고친 문구(권한 안내, 설정 안전 알림의 확인 문구, D-86~88). 리뷰가 main 에서 `git blame` 으로 지운 줄 128개를 봤고, 모두 2026-12-01 까지 마지막으로 바뀐 줄이었다.
- **녹음 알약·미리보기·공통·기록·사전 문구:** 이미 짧은 라벨·상태 문구라 걸린 것이 없었다.

### 바꾼 라벨

사용자 요청이 「다른 화면 문구도」라 라벨도 문구로 다뤘다. 처음에는 라벨·단추·화면 이름을 두고 설명만 줄였다. 그 뒤 기준에 걸린 라벨 11개를 고쳤다.

| 자리 | ko | en |
| --- | --- | --- |
| `profiles.cleanup.follow` | 설정 화면의 방식 따름 → **기본 설정 따름** | → **Use General settings** |
| `prefs.cleanup.local` | 자체 서버 (이 기기나 내 서버) → **자체 서버** | → **Own server** |
| `prefs.cleanup.methods.no_llm` | LLM 없이 (사전 치환까지) → **LLM 없이** | → **No LLM** |
| `prefs.dictation.autoDetect` | 언어 자동 감지 (STT) → **언어 자동 감지** | → **Detect language automatically** |
| `stats.quality.rateFallback` | 정리 실패(폴백) → **정리 실패** | → **Cleanup failed** |
| `sync.scopes.prompts` | 프롬프트 사용자 층 → **프롬프트** | → **Prompts** |
| `playground.fields.weak_dbfs`, `playground.stt.weakLabel` | 약한 조각 / 약한 조각 문턱(dBFS) → **조용한 구간 / 조용한 구간 문턱(dBFS)** | → **Quiet segments / Quiet segment threshold (dBFS)** |
| `sync.steps.merge`·`replace` | 괄호 설명을 빼 **합치기 / 서버 값으로 바꾸기** | → **Merge / Replace with the server's values** |
| `sync.rotate.noRecovery` | 긴 경고를 빼 **복구 암호문구 없이 바꾸기** | → **Change without a recovery passphrase** |
| `profiles.head.more` | 더 보기: 복제, 기본 프로필, 아이콘, 지우기 → **프로필 더 보기** | → **More profile actions** |
| `troubleshoot.diagnostics.includeContent` | 괄호 경고를 빼 **내용 디버그 로그도 넣기** | → **Also include content debug logs** |

- `profiles.cleanup.follow` 는 화면 이름부터 틀렸다. 실제 화면은 「기본 설정」이다.
- **라벨에서 뺀 경고·설명은 지우지 않고 그 줄의 힌트로 옮겼다.** 경고 글자는 옛 라벨과 같다. 복구 암호문구 경고와 내용 로그 경고는 힌트에 `id` 를 주고 체크 칸의 `aria-describedby` 로 이어, 화면 읽기 프로그램이 체크 칸에서 경고까지 읽는다.
- `profiles.head.more` 는 ⋯ 단추의 접근성 이름이다. 단추에 `aria-haspopup="menu"` 가 있어 메뉴를 연다는 것은 따로 읽히고, 항목 이름은 메뉴를 열면 읽힌다. 그래서 「무엇의 더 보기인지」만 남겼다.
- 플레이그라운드의 「조각 N개」·「약한 조각 N개 버림」도 「구간 N개」·「조용한 구간 N개 버림」으로 맞췄다. 사용 설명서는 같은 오디오 단위를 「조각」/「chunk」라 부른다([데이터가 가는 곳](../../manual/ko/data-and-privacy.md)). 두 말을 맞출지는 정하지 않았다(아래 「시험이 못 잡는 틈」).

**라벨을 글자 그대로 가리키던 곳을 함께 고쳤다:**

- 사용 설명서 두 쌍: 「LLM 없이」 표의 굵은 라벨, 「언어 자동 감지」.
- README 둘의 시작하기 줄. 첫 실행 안내의 그 선택지는 원래부터 「LLM 없이」였어서 README 가 이미 어긋나 있었다.
- 설계 문서: [설정](../../guides/design/config.md)(「기본 설정 따름」, 「설정 화면: 정리 방식(LLM)」 표의 방식 칸, 「1단계 설정 화면」 표의 언어 칸), [언어 팩](../../guides/design/language-packs.md) 표, [통계](../../guides/design/stats-dashboard.md) 타일 목록, [플레이그라운드](../../guides/design/playground.md) 「데스크톱 화면」 표.
- [사람 확인 목록](../../guides/manual-check.md)의 플레이그라운드·프로필·마이크 단계 줄.
- 옛 문구·라벨을 기대하던 시험의 기대 문구. 시험은 지우지 않았다.
- 판단 기록과 결정 문서는 그때의 기록이라 고치지 않았다. 설계 문서에 남은 「약한 조각」「프롬프트 사용자 층」은 [D-67](../../adr/d-67-drop-weak-chunks.md) 등의 개념어로 쓰인 자리라 라벨 인용이 아니다.

영어 원본과 한국어를 함께 고친 번역본 셋(README.ko, 한국어 쪽 두 쌍)의 번역 표시는 `@ v0.1.1` 로 올렸다. [0.1.1 출시 준비](2026-12-18-release-0.1.1.md) 「판과 번역 표시」와 같은 판단이다. CHANGELOG 0.1.1 의 `Changed` 에는 「설명이 짧고 평이해졌고, **No LLM**·**Detect language automatically** 같은 라벨 몇 개의 이름이 바뀌었으며, 라벨에 붙어 있던 경고는 그 아래 힌트로 나온다」는 한 줄을 더했다.

### 되살린 뜻

처음 줄인 문구를 「사용자가 할 일이나 사실이 사라졌는가」로 다시 훑어 13곳을 되살렸다.

| 자리 | 사라진 것 | 지금 문구(ko) |
| --- | --- | --- |
| `prefs.input.footer`·`speech.footer`·`cleanup.footer` | 「가져오기·내보내기」에서는 값을 고칠 수 없다. 내보내 YAML 을 고친 뒤 가져와야 한다 | … 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요. |
| `keys.emptyAfter` | 키를 적은 뒤 가져와야 나온다 | 제공자 설정에 `api_key: keychain:이름` 을 적어 가져오면 여기에 나와요. |
| `prefs.cleanup.noKeyRef` | 뜻이 달랐다. 옛 뜻은 「제공자 설정에 연결된 키가 없다」인데 줄인 문구는 「키가 필요 없다」로 읽혔다 | 이 제공자 설정에 연결된 키가 없어요. |
| `prefs.cleanup.serverUrlHint` | 같은 망·Tailscale 의 서버도 쓸 수 있다 | … 같은 망·Tailscale 의 서버는 주소를 직접 적어요. |
| `stats.typing.hint` | 앱은 타이핑 속도를 재지 않는다. 어디서 재는지 | 타자 연습 사이트에서 잰 값을 넣으면 더 맞아요. |
| `troubleshoot.contentDebug.aboutAfter` | 24시간의 기준이 꺼진 때다 | … 꺼진 뒤 24시간이 지나면 지워져요. |
| `playground.stt.dimmed` | 칸이 흐린 까닭 | 이 입력에서는 이 단계가 결과를 바꾸지 않아요. … |
| `onboarding.model.smaller` | 고르면 그 모델을 내려받는다 | … 고르면 그 모델을 받아요. |
| `sync.link.hint` | 클립보드가 아직 그 코드일 때만 지운다 | … 1분 뒤 아직 이 코드면 지워요. |
| `sync.recovery.hint` | 암호문구를 바꿔도 동기화 키는 그대로다(잃은 기기를 막지 못한다) | … 동기화 키와 서버의 값은 그대로예요. |
| `relay.status.notInUse` | 쓰이지 않는 까닭 | 설정에서 이 릴레이를 고르지 않아 쓰이지 않아요. 다시 연결하면 이 릴레이를 써요. |

`relay.status.notInUse` 는 아래 「리뷰에서 고친 것」에서 한 번 더 고친 문장이다.

## 병합 판정과 검증 개수

- **리뷰 판정은 「고친 뒤 병합」이었다.** 막음은 없었고, 고칠 것 넷과 작은 것 여섯이 나왔다. 모두 고쳤고, 리뷰가 짚지 않은 옛 라벨 한 곳도 함께 고쳤다(아래 「리뷰에서 고친 것」).
- **실행 개수:**
  - `apps/desktop/ui` `pnpm test`: 440개 실행, 440 통과, 0 실패, 건너뜀 0. main 의 438개에 새 시험 둘을 더한 수다.
  - `pnpm typecheck`(`tsc`)·`pnpm lint`(`oxlint --deny-warnings`): exit 0. 이 패키지에는 포매터가 없다.
  - `cargo fmt --all --check`·`cargo clippy --workspace --all-targets -- -D warnings`: exit 0, 경고 0. 주석을 고친 Rust 파일을 `touch` 해 캐시를 깨고 돌렸다.
  - `cargo run -p talkloft-app --example export_bindings` 뒤 `git status` 가 깨끗하다. `bindings.ts` 의 차이는 주석 세 줄뿐이다.
  - `cargo test` 와 Android 빌드는 돌리지 않았다. Rust 는 주석만 바뀌었고 Android 는 건드리지 않았다.
- **구분력:** `Sync.tsx` 의 `aria-describedby` 를 지우고 `Cleanup.tsx` 의 「LLM 없이」 힌트 갈래를 빼 `pnpm test` 를 돌렸다. 440개 중 정확히 새 시험 둘이 실패했고, 되돌린 뒤 다시 모두 통과했다. 문구만 바꾼 곳은 기대 문구를 고친 시험이 옛 문구로 실패하는 것을 처음 실행에서 봤다.
- **길이:** main 과 키마다 견줘 값이 길어진 것은 14개(ko 7·en 7)다. 새 키 다섯은 세지 않았다.
  - `keys.emptyAfter` ko·en: 할 일 「가져오면」을 더했다.
  - 플레이그라운드 「조용한 구간」 ko 넷·en 다섯: 설계 용어 「약한 조각」을 쉬운 말로 바꿨다. ko 는 1자씩 늘었다.
  - ko `playground.stt.dimmed`(64→65자): 칸이 흐린 까닭과 「음성 인식부터」를 되살렸다.
  - `stats.quality.rates` ko·en: 「폴백」을 범례와 같은 「정리 실패」로 바꿨다.
  - 가장 많이 는 것은 en `keys.emptyAfter`(47→61자)다. 잘릴 자리가 아닌 빈 상태 문장이다.

## 판단

### 사실 문장은 기준에 걸려도 남겼다

아래 문장은 기준 2·3 의 꼴이지만, 사용자가 직접 적어야 하는 값이거나 다른 곳에서 알 수 없는 사실이라 남겼다. 설계 [설정](../../guides/design/config.md) 「설정 창의 틀」의 「문구」 항목도 이 예외를 적는다. 더 줄일지는 사용자가 정한다.

| 자리 | 남긴 것 | 까닭 |
| --- | --- | --- |
| `keys.emptyBefore`…`emptyAfter` | `api_key: keychain:이름` | 키가 없는 사람이 할 일을 알려 주는 유일한 문장이다 |
| `errors.todo.vad_model_missing` | `vad.backend` 를 `earshot` 으로, `TALKLOFT_SILERO_MODEL` | 녹음을 되살릴 유일한 방법이다 |
| `frame.unreadable.reset*` | `settings.db.unreadable-날짜-시각`, `talkloft settings export --db …` | 옛 설정을 되찾는 방법이다 |
| `troubleshoot.contentDebug.aboutFile` | `logs/content-날짜.log` | 민감 데이터가 남는 자리다 |
| `relay.connect.hint`, `relay.disconnect.serverToken`, `sync.devices.relayNote` | `talkloft-relay token create/revoke …` | 사용자가 서버에서 할 일이고, 해제 안내는 D-74 「대가」가 정했다 |
| `prefs.speech.checkHint` | 받아쓴 내용과 사전은 싣지 않아요 | 연결 확인이 무엇을 보내는지의 사실이다 |
| `stats.cost.pricesKeysAfter` | 실패한 시도의 토큰은 기록되지 않아 적게 나올 수 있어요 | 비용이 적게 보이는 까닭이다 |
| `onboarding.llm.check.not_configured`, `onboarding.llm.noProvider*` | `anthropic-fast` 제공자 | 그 제공자를 가져와야 한다는 할 일과 이어져 있다 |
| `errors.command.playground_recording_gone` | 괄호 안의 까닭 | 녹음이 사라진 까닭이다 |

### 범위 밖으로 둔 것

- **Android `strings.xml`(`values`·`values-ko`) 의 같은 라벨:** 「LLM 없이 (사전 치환까지)」, 「프롬프트 사용자 층」, 괄호 설명이 붙은 합치기·바꾸기, 경고가 붙은 「복구 암호문구 없이 바꾸기」가 그대로다. 이번 출시는 macOS 만이라 고치지 않았다. 두 앱의 라벨이 이제 다르다.
- **칸 거절 문장(`fieldErrors.ts`·`fieldErrors.shell.json`):** 한국어 사전이 셸 `FieldErrorCode::message` 와 글자 그대로 같아야 한다. 양쪽을 맞추는 시험이 ko 사전과 셸 쪽에 하나씩 있다. 그 문장의 대부분은 `talkloft_platform`·`talkloft_config`·`talkloft_llm`·`talkloft_runtime` 에서 오고 CLI·로그도 쓴다. 고치려면 셸 문장과 고정 목록을 함께 고치는 별도 작업이다. 후보는 `keys_unknown`, `url_invalid`(`base_url`), `match_empty`·`id_empty`(키 이름), `id_taken`(괄호 덧말), `typing_key`(세 문장), `profile_no_remote_server`(「설정 화면의 음성 인식(STT) 방식」, 실제 이름은 「기본 설정」 › 「음성 인식」)다. [화면 언어 D 판단 기록](2026-11-26-ui-languages-d.md)도 같은 후보를 적었다. 영어 사전은 이미 평이하다.
- **CLI 와 Rust 문장:** 진단 zip 안의 글과 `thiserror` 오류 문장은 로그·대체용이라 손대지 않았다. 데스크톱 Rust 에서 사용자가 보는 글은 트레이 메뉴·대화상자 제목뿐이고 모두 짧은 라벨이다.

### 어긋난 채 둔 것

- `transfer.changes.hint` 는 변경 기록의 출처로 넷만 들고 동기화(D-71)를 빼지만, 설계 [설정](../../guides/design/config.md)은 다섯을 든다. 문구를 줄이는 범위가 아니라 고치지 않았다.
- 설계 [설정](../../guides/design/config.md)의 「준비 운전을 보내지 않는다」 「첫 조각이 늦어진다」는 화면 문구(「미리 깨우지 않아요」 「첫 결과가 늦어져요」)의 뜻을 설계 문체로 적은 자리라 글자를 맞추지 않았다.

## 리뷰에서 고친 것

- **고칠 것: `relay.status.notInUse` 가 틀린 까닭을 말할 수 있었다.** 「설정이 다른 릴레이를 가리킨다」고 했지만, 쓰던 릴레이를 끊었거나 `relays` 만 있는 YAML 을 가져오면 설정은 아무 릴레이도 가리키지 않는다. 화면이 받는 값은 `in_use` 하나라 두 경우를 가를 수 없다. 그래서 문구를 나누지 않고 두 경우 모두 맞는 문장(「설정에서 이 릴레이를 고르지 않아 …」/"the settings don't select this relay")으로 바꿨다.
- **고칠 것: 힌트로 옮긴 경고가 체크 칸의 접근성 이름에서 빠졌다.** 옛 경고는 `<label>` 안이라 체크 칸과 함께 읽혔다. 두 힌트를 `useId` 의 `id` 와 `aria-describedby` 로 체크 칸에 이었다. `Profiles.tsx` 가 이미 쓰는 방식이다.
- **고칠 것: 「이 세 곳을 그리는 시험은 없다」는 앞선 보고가 틀렸다.** `settings/render.test.ts` 가 `renderToStaticMarkup` 으로 `CleanupTab`·`SyncScreen` 을 두 언어로 그린다([D-70](../../adr/d-70-desktop-ui-languages.md)). 그 방법으로 시험 둘을 더했다.
  - 「LLM 없이」를 고르면 「사전 치환까지만 해요.」/"Only dictionary replacements are applied." 가 나오고, 다른 방식에는 없다.
  - 연결된 동기화 화면의 처음 그림(체크 안 함)에서, 「복구 암호문구 없이 바꾸기」 체크 칸의 `aria-describedby` 가 가리키는 힌트가 경고 글자 전체다(ko·en).
- **고칠 것: 통계 품질 그래프 제목에 「폴백」이 남았다.** 범례와 같은 말로 「날짜별 수정·말투 변화·정리 실패 비율」/"Correction, tone change and cleanup failure rates per day" 로 바꿨다.
- **작은 것 여섯:**
  - ko `transfer.changes.undoBlocked` 에 결론 「되돌릴 수 없어요.」를 되살렸다(en 은 「Can't undo:」로 남아 있었다).
  - ko `playground.stt.dimmed` 에 주어 「이 단계가」와 「음성 인식부터」를 넣었다.
  - en `prefs.speech.useRelayHint` 를 「Writes … into this server」로 되돌려, 단추가 설정을 덮어쓴다는 것을 남겼다.
  - 옛 라벨을 「」 로 가리키던 주석 넷(「언어 자동 감지(STT)」 셋, 「LLM 없이(사전 치환까지)」 하나)을 고치고 `bindings.ts` 를 다시 만들었다.
  - 문구 규칙이 「조각」을 설계 문서에만 쓰는 낱말로 들었지만 사용 설명서가 쓴다. 예를 「약한 조각」으로 바꿨다.
  - [사람 확인 목록](../../guides/manual-check.md) 플레이그라운드 줄의 「조각 수」를 화면과 같은 「구간 수」로 맞췄다.
- **리뷰 밖에서 함께 고친 것:** 설계 [설정](../../guides/design/config.md) 「설정 화면: 정리 방식(LLM)」 표의 방식 칸에 「LLM 없이(사전 치환까지)」가 남아 있었다. 앞서 「설계 문서에는 0건」이라고 셌을 때 놓친 자리다.

## 시험이 못 잡는 틈

- **첫 동기화의 합치기·바꾸기 힌트와 진단의 내용 로그 힌트.** 둘 다 효과(`useEffect`)나 단추로 받은 미리보기가 있어야 그려진다. 그래서 `renderToStaticMarkup` 의 처음 그림에 나오지 않는다. [설정 화면 데이터 안전 판단 기록](2026-12-17-settings-safety.md)의 요소 트리 방법도 훅이 없는 컴포넌트에만 쓴다. 미리보기를 받아 그리는 부분을 훅 없는 작은 컴포넌트로 떼면 시험할 수 있지만 떼지 않았다. 내용 로그 힌트와 그 `aria-describedby` 는 사람 확인 목록 「진단 정보 내보내기」 줄에 넣었다.
- **「복구 암호문구 없이 바꾸기」를 체크한 상태.** 체크 상태는 `useState` 라 처음 그림으로 그릴 수 없다. 힌트에 조건이 없다는 것은 코드로만 본다.
- **⋯ 단추의 접근성 이름과 메뉴 팝업 읽기.** 시험은 문구 값만 본다.
- **문구의 품질과 줄바꿈.** 시험은 정한 문장이 있는지만 본다. 새 문구가 앞뒤 글과 자연스럽게 이어지는지는 보지 않는다. 플레이그라운드 ② 노드의 「조용한 구간 문턱(dBFS)」(ko 15자, en 30자)이 노드 폭에서 줄바꿈되는지도 보지 않는다.
- **「구간」과 「조각」.** 플레이그라운드는 「구간」, 사용 설명서는 「조각」/「chunk」라 부른다. 맞추지 않았고 [용어집](../../manual/glossary.md)에도 대응이 없다. 「조각」으로 되돌릴지는 사용자가 정한다.
- **Android 와 데스크톱의 라벨이 다르다.** 위 「범위 밖으로 둔 것」.

## 실제 앱에서 볼 것

무음 트랙이다. 출시 빌드나 `pnpm tauri dev` 로 띄운 앱에서, 홈 「화면 언어」를 한국어로 한 번, English 로 한 번 바꿔 차례로 본다. **통과:** 줄인 힌트 자리에 글이 잘리거나 빈 줄이 남지 않고, 문장이 앞뒤 글(굵은 글·코드 조각)과 이어진다.

1. **홈:** 「화면 언어」 힌트가 한 문장이다.
2. **기본 설정 › 입력:** 「언어 자동 감지」가 괄호 없이 보이고 힌트는 「끄면 받아쓰기 언어로 받아요」다. 꼬리말이 「… 「가져오기·내보내기」에서 내보내 고친 뒤 가져와요.」다.
3. **기본 설정 › 음성 인식:** 원격 「내 서버」를 고르면 종류 줄과 「주소·모델」 줄의 힌트가 서로 다르다(뒤는 「주소는 버전 경로(/v1)까지 적어요.」). 릴레이가 연결돼 있으면 「릴레이 주소 쓰기」 힌트가 「이 서버 칸에 써요」/"Writes … into this server" 다.
4. **기본 설정 › 정리:**
   - 「LLM 없이」를 고르면 「정리 방식」 줄 아래에 「사전 치환까지만 해요.」가 보이고, 다른 방식으로 바꾸면 사라진다.
   - 「자체 서버」 묶음 제목이 괄호 없이 보인다.
   - 키가 연결되지 않은 제공자에서 「이 제공자 설정에 연결된 키가 없어요.」가 보인다.
5. **API 키:** 머리 소개가 두 문장이다. 키가 없으면 「… 적어 가져오면 여기에 나와요.」다.
6. **프로필:**
   - 정리 탭 선택지가 「기본 설정 따름」이다.
   - ⋯ 단추에 VoiceOver 를 대면 「프로필 더 보기」(en: More profile actions)와 메뉴 팝업이 읽힌다.
   - 음성 인식 탭에서 기본과 다른 모델을 고르면 「첫 결과가 늦어져요」다.
7. **통계:** 품질 그래프의 제목이 「날짜별 수정·말투 변화·정리 실패 비율」이고 범례가 「정리 실패」다. 절약한 시간 정보의 타이핑 속도 힌트가 「타자 연습 사이트에서 잰 값 …」이다.
8. **플레이그라운드:**
   - ①이 「녹음 N초 · 구간 M개 (조용한 구간 K개 버림)」 꼴이다.
   - ② 칸 이름이 「조용한 구간」·「조용한 구간 문턱(dBFS)」이고, 노드 폭에서 어색하게 줄바꿈되지 않는다.
   - 텍스트 입력일 때 ② 흐린 칸 설명이 「이 입력에서는 이 단계가 결과를 바꾸지 않아요. …」다.
9. **문제 해결:** 「내용 디버그 모드」 설명의 파일 이름 코드 앞뒤가 이어진다. 「포함할 파일 보기」(내용 로그가 있을 때)에서 「내용 디버그 로그도 넣기」 체크 칸 아래에 「받아쓴 내용이 들어 있어요.」가 보이고, VoiceOver 로 체크 칸에 가면 그 문장을 설명으로 읽는다.
10. **가져오기·내보내기:** 되돌릴 수 없는 기록의 「되돌리기」를 누르면 「되돌릴 수 없어요. …」로 시작한다(만들기 어려우면 건너뛴다).
11. **동기화(서버가 있으면):**
    - 첫 동기화에서 서버에 값이 있으면 「합치기」·「서버 값으로 바꾸기」 아래 힌트 목록 첫 줄이 「같은 항목은 나중에 고친 값을 써요.」·「이 기기 값은 변경 기록에 남아요.」다.
    - 「동기화 키 바꾸기」에서 「복구 암호문구 없이 바꾸기」 체크 칸 바로 아래에 경고가 체크와 상관없이 보이고, VoiceOver 가 체크 칸에서 그 경고를 읽는다.
    - 「복구 암호문구 바꾸기」 힌트가 「… 동기화 키와 서버의 값은 그대로예요.」로 끝난다. 동기화 몫 목록의 이름이 「프롬프트」다.
12. **릴레이(있으면):** 쓰지 않는 릴레이에 「설정에서 이 릴레이를 고르지 않아 쓰이지 않아요. …」가 보인다. 「보내는 것」에 확인 전 「서버 목록은 「연결 확인」 뒤에 보여요.」, 확인 뒤 「이 목록은 릴레이가 알려 준 것이에요.」가 보인다.
13. **첫 실행 안내(홈 「설정 도우미 다시 실행」):** 1단계 API 줄, 2단계 머리, 3단계에서 마이크를 막았을 때의 문장, 4단계 「더 작은 모델 … 고르면 그 모델을 받아요」(저사양 기기에서만), 5단계 머리, 6단계 「LLM 없이」 선택지와 API 키 아래 문장이 짧고 이어진다.
