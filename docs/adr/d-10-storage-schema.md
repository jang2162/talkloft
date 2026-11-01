# D-10 로컬 저장소 스키마

- 상태: 확정 (2026-10-09), [D-17](d-17-playground.md)에서 보완 (2026-10-10). [D-27](d-27-settings-store.md)(설정 DB는 다른 파일), [D-29](d-29-llm-params-guard.md)(`llm_skipped_reason` `disabled`), [D-30](d-30-recording-pipeline.md)(`status` `empty`)·[D-52](d-52-preview-cancel-keeps-result.md)(미리보기에서 취소한 발화의 `final_text`)에서 보완
- 설계: [docs/guides/design/storage.md](../guides/design/storage.md)

## 결정

- SQLite 파일 하나에 `device`, `utterance`(받아쓰기 기록), `correction`(수정 로그) 세 테이블을 둔다.
- 2단계 동기화를 위해 ID는 ULID, 모든 행에 `created_at`·`updated_at`·`device_id`, 삭제는 톰스톤(`deleted_at`)으로 한다.
- 발화마다 원문(`raw_text`), 치환 후(`replaced_text`), 입력 결과(`final_text`)와 처리 제공자, 폴백 사유, 단계별 지연, 토큰 수를 남긴다. 평가와 비용 확인에 쓴다.
- 수정은 기록 화면 편집과 `fix_last` 단축키로만 모은다.
- 오디오는 저장하지 않는다. 로컬 DB는 암호화하지 않고 OS 디스크 암호화에 맡긴다.

## 검토한 대안

| 대안 | 채택하지 않은 이유 |
| --- | --- |
| Handy처럼 자동 증가 정수 ID | 기기 간 동기화에서 ID가 겹침 |
| 조각을 별도 테이블로 저장 | 조각을 따로 조회할 일이 없고, 평가용으로는 JSON 열로 충분함 |
| 붙여 넣은 앱에서 사용자가 고친 내용을 읽어 수정 로그로 수집 | 대상 앱마다 접근 방법이 다르고 접근성 권한 범위가 넓어짐 |

## D-17에 의한 보완

- 트레이스 열과 `prompt_version`·`prompt_proposal` 테이블을 1단계 스키마에 추가한다.
- 오디오 미저장 원칙의 예외로, 사용자가 켠 경우에만 최근 오디오를 짧게 보관한다(기본 꺼짐, 최근 20개, 24시간).

## 세부 판단

- `fix_last` 단축키는 MVP 1단계에 넣는다. 기록 화면의 편집 창을 그대로 여는 것이라 추가 비용이 작고, 수정 로그가 1단계부터 쌓여야 개인화(7단계)의 재료가 생긴다.
- `retention_days` 기본값은 무기한(NULL)이다. 텍스트만 저장해 크기가 작고, 수정 로그와 평가에 오래된 기록도 쓰인다.
