# 로컬 저장소 스키마 (D-10)

- 상태: 확정 (2026-10-09). D-17~D-20의 후속 기능용 열 추가 (2026-10-10)
- 관련 결정: [D-10](../decisions/D-10-storage-schema.md), [D-09](config.md)

기록과 수정 로그는 SQLite 파일 하나(`data/talkloft.db`)에 둔다. 설정·사전·프로필은 YAML(D-09)이 원본이고 DB에는 넣지 않는다. 2단계 동기화를 위해 처음부터 다음 네 가지를 지킨다.

- 모든 행의 ID는 ULID 문자열이다. 자동 증가 정수는 기기 간에 겹치므로 쓰지 않는다. ULID는 시간순 정렬도 된다.
- 모든 행에 `created_at`, `updated_at`(UTC 밀리초)과 `device_id`를 둔다.
- 삭제는 `deleted_at`을 채우는 방식(톰스톤)으로 하고, 실제 행 삭제는 보존 기간 정리 때만 한다.
- 오디오는 저장하지 않는다(`keep_audio` 디버그 설정과, 사용자가 켠 최근 오디오 보관(D-17) 제외).
- 플레이그라운드(D-17)에서 보정 과정을 재현할 수 있도록 트레이스 열(STT 매개변수, 사전 치환 내역, LLM 시도·프롬프트 버전·원본 응답·출력 검사, 말투 변화)과 `prompt_version`·`prompt_proposal` 테이블을 1단계부터 둔다. 목록은 [플레이그라운드의 "저장소 변경"](playground.md#저장소-변경-d-10-확장)에 있다.

## 테이블

```mermaid
erDiagram
    device ||--o{ utterance : records
    utterance ||--o{ correction : "corrected by"
    utterance {
        text id PK "ULID"
        int created_at
        text app_id
        text profile_id
        text raw_text
        text replaced_text
        text final_text
        text status
    }
    correction {
        text id PK "ULID"
        text utterance_id FK
        text corrected_text
        text source
    }
    device {
        text id PK "ULID"
        text name
    }
```

### `device`

이 기기를 나타내는 행 하나. 첫 실행 때 만든다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `name` | TEXT | 호스트 이름 |
| `created_at` | INTEGER | UTC 밀리초 |

### `utterance` (받아쓰기 기록)

발화 하나당 한 행. 키를 뗀 뒤 처리가 끝나면(입력, 취소, 실패 모두) 기록한다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `device_id` | TEXT | `device.id` |
| `created_at`, `updated_at`, `deleted_at` | INTEGER | UTC 밀리초, `deleted_at`은 NULL 가능 |
| `app_id` | TEXT | macOS 번들 ID 또는 Windows 실행 파일 이름 |
| `profile_id` | TEXT | `profiles.yaml`의 `id` |
| `language` | TEXT | STT가 쓴 언어 |
| `raw_text` | TEXT | 조각별 STT 결과를 이어 붙인 원문 |
| `replaced_text` | TEXT | 사전 치환 후 텍스트 |
| `final_text` | TEXT | 실제로 입력한 텍스트. 취소·실패면 NULL |
| `status` | TEXT | `inserted`, `insert_unconfirmed`(붙여넣기 영수증 없음), `clipboard_only`(포커스 변경 등으로 클립보드에만 남김), `cancelled`, `failed` |
| `stt_provider`, `stt_model` | TEXT | 처리한 제공자와 모델 |
| `llm_provider`, `llm_model` | TEXT | `raw`로 끝났거나 LLM을 건너뛰면 NULL |
| `llm_skipped_reason` | TEXT | `short_utterance`, `fallback_timeout`, `fallback_unavailable`, `fallback_auth`, `fallback_invalid_output` 등 |
| `input_device` | TEXT | 녹음에 쓴 입력 장치 이름. 마이크별 품질 비교용 |
| `mode` | TEXT | `dictate`, `dictate_with_context`, `command` (D-20) |
| `selected_text`, `selected_text_len`, `selected_text_hash`, `selection_source`, `selection_editable` | TEXT, INTEGER | 선택 텍스트 맥락과, 선택이 있던 곳이 편집 가능했는지 (D-20) |
| `output_mode` | TEXT | `auto`, `preview` (D-19) |
| `preview_ms` | INTEGER | 미리보기를 연 뒤 입력·취소까지 걸린 시간 (D-19, D-18) |
| `preview_edit_count` | INTEGER | 미리보기에서 바꾼 조각 수 (D-19) |
| `audio_ms` | INTEGER | 녹음 길이 |
| `latency_ms` | INTEGER | 키를 뗀 뒤 입력까지. 미리보기 방식이면 미리보기가 뜰 때까지 (D-19) |
| `stt_tail_ms`, `llm_ms` | INTEGER | 키를 뗀 뒤 마지막 조각 전사 시간, LLM 시간 |
| `chunk_count` | INTEGER | VAD 조각 수 |
| `llm_input_tokens`, `llm_output_tokens` | INTEGER | API 사용량 확인용 |
| `chunks_json` | TEXT | 조각별 `{start_ms, end_ms, text, stt_ms}` 배열. 평가·디버깅용 |

인덱스: `created_at`, `(profile_id, created_at)`, `(app_id, created_at)`.

### `correction` (수정 로그)

"원문 → 내가 원한 결과" 쌍. 개인화(사전 갱신, few-shot)의 재료다.

| 열 | 형식 | 설명 |
| --- | --- | --- |
| `id` | TEXT PK | ULID |
| `utterance_id` | TEXT FK | `utterance.id` |
| `device_id` | TEXT | |
| `created_at`, `updated_at`, `deleted_at` | INTEGER | |
| `corrected_text` | TEXT | 사용자가 고친 최종 텍스트 |
| `source` | TEXT | `history_edit`(기록 화면에서 수정), `fix_last`(단축키로 연 편집 창에서 수정), `preview_edit`(입력 전 미리보기에서 수정, D-19) |
| `edit_ops_json` | TEXT | 미리보기에서 조각별로 한 조작(직접 편집, 원문 되돌리기, 다시 말하기, 삭제). D-19 |
| `use_as_example` | INTEGER | 1이면 few-shot 예시 후보 |

- 쌍의 "원문"은 `utterance.raw_text`(STT 원문)와 `utterance.final_text`(LLM 결과) 둘 다 남아 있으므로 따로 복사하지 않는다. 사전 갱신은 `raw_text`와 `corrected_text`를, LLM few-shot은 `replaced_text`와 `corrected_text`를 비교한다.
- 한 발화에 수정이 여러 번이면 행을 추가한다(추가 전용). 가장 최근 행이 유효하다.

## 수정을 어떻게 수집하나

다른 앱에 붙여 넣은 뒤 사용자가 그 앱에서 고친 내용은 읽어 올 수 없다. MVP는 아래 두 경로로만 모은다.

1. 기록 화면: 최근 발화 목록에서 결과를 고쳐 저장한다.
2. `fix_last` 단축키: 마지막 발화를 같은 편집 창으로 바로 연다. 기록 화면의 편집 기능을 그대로 쓰므로 MVP 1단계에 함께 넣는다.

## 운영

- 마이그레이션은 Handy와 같은 `rusqlite_migration`으로 하고 `user_version`으로 버전을 관리한다.
- WAL 모드로 연다. 기록은 발화 처리 경로를 막지 않도록 백그라운드 작업으로 쓴다.
- `retention_days`가 정해져 있으면 하루 한 번 기간이 지난 행을 실제로 지운다. 수정 로그가 달린 발화는 지우지 않는다.
- 로컬 DB는 암호화하지 않는다. OS 디스크 암호화(FileVault, BitLocker)에 맡긴다. 2단계 동기화의 종단간 암호화는 동기화 계층에서 한다.
- 기록 검색이 필요해지면 `final_text`에 FTS5 인덱스를 추가한다. MVP에는 넣지 않는다.
