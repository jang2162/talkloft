# D-52 미리보기에서 취소한 발화의 결과

- 상태: 확정 (2026-11-02). 코디네이터 판단. [D-10](d-10-storage-schema.md)·[D-16](d-16-hotkeys-profiles.md) 보완, [D-19](d-19-floating-ui.md) 「`Esc` 취소. 결과는 기록에 남고, `paste_last`로 나중에 붙여넣을 수 있음」과 [storage](../guides/design/storage.md)(취소면 `final_text` NULL)가 갈린 것을 맞춘다. [D-51](d-51-preview-editing-scope.md)의 A 작업에서 나왔다. [D-61](d-61-preview-reclean-and-respeak.md)에서 보완(다시 정리한 발화의 `final_text`·LLM 기록은 마지막 정리의 것). [D-92](d-92-preview-editor-voice-edits.md)에서 보완(결과가 나와 패널이나 입력 차례를 기다리던 발화는 취소해도 `final_text` 를 남김, 다시 정리를 되돌렸으면 되돌아간 정리의 것).
- 설계: [docs/guides/design/storage.md](../guides/design/storage.md) 「`utterance`」, [docs/guides/design/hotkeys-profiles.md](../guides/design/hotkeys-profiles.md) 「전역 단축키 목록」, [docs/guides/design/floating-ui.md](../guides/design/floating-ui.md) 「미리보기 패널」

## 결정

- 미리보기 패널에서 `Esc`로 취소한 발화는 `status = cancelled`이고, `final_text`에는 패널에 띄운 정리 결과를 남긴다. 패널에서 고쳤으면 수정 로그(`correction`, `source = preview_edit`)도 남긴다.
- 녹음 중 취소와 패널을 열기 전(처리 중) 취소는 지금처럼 `final_text`가 NULL이다.
- `paste_last`·`fix_last`의 「마지막 결과」는 `final_text`가 있는 취소 발화도 고른다. 텍스트는 그 발화의 가장 최근 수정, 없으면 `final_text`다.

## 근거

- 미리보기의 취소는 사용자가 결과를 보고 넣지 않기로 한 것이지 버린 것이 아니다(D-19). 나중에 `paste_last`로 붙일 수 있어야 한다.
- `final_text`가 있으면 기존 「마지막 결과」 조회(`final_text`가 있는 가장 최근 발화)가 그대로 잡는다. 새 열이나 새 상태 값이 필요 없다.

## 대가

- 통계(D-18)에서 취소 수를 셀 때 이 발화도 취소로 센다. `final_text`가 있는 취소 발화를 「미리보기에서 취소」로 따로 가르려면 `output_mode = preview`와 함께 본다.

## 확인할 것

- 수동 확인 「미리보기 (조작)」: `Esc` 뒤 `paste_last`가 패널에 있던 결과(고쳤으면 고친 것)를 붙인다.
