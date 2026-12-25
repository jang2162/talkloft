import type { FieldErrorCode } from "../../bindings.ts";

// 칸 거절의 문장(`FieldError.code`, D-70 「백엔드는 문장 대신 구조를 넘긴다」). 셸의 `FieldErrorCode::message` 와 글자
// 그대로 같다 — 코드를 달기 전에 한국어 화면이 보던 문장이다. `hotkey_taken` 만 다르다: 셸은 키 경로를, 화면은 줄 이름을
// 말한다. 키는 `kind` 이고, 빠진 `kind` 는 아래 `satisfies` 가 잡는다.

type Kinds = { [K in FieldErrorCode["kind"]]: unknown };

const MODIFIERS = "수정 키(ctrl, option, cmd 등. shift만으로는 안 됩니다)";

export const fieldErrors = {
  keys_empty: "단축키를 입력하세요",
  keys_empty_part: "단축키의 `+` 사이가 비어 있습니다",
  keys_fn_unsupported: "`fn` 키는 macOS에서만 쓸 수 있습니다",
  keys_unknown: (notation: string) => `읽을 수 없는 단축키입니다: ${notation}`,
  typing_key: `${MODIFIERS} 없이는 F 키만 단축키로 쓸 수 있습니다. 다른 키는 앱에서 입력할 수 없게 되므로 수정 키와 함께 쓰세요`,
  mouse_button: `마우스 왼쪽과 오른쪽 버튼은 ${MODIFIERS} 없이 단축키로 쓸 수 없습니다`,
  panel_key_unreadable:
    "수정 키만 쓴 단축키, `fn`, 마우스 버튼은 패널 단축키로 쓸 수 없습니다. 패널이 인식하지 못하거나 다른 키를 누르는 동안 작동합니다",
  panel_typing_key: `${MODIFIERS} 없이는 F 키만 패널 단축키로 쓸 수 있습니다. 다른 키는 패널에서 글자로 입력됩니다`,
  panel_editor_key:
    "미리보기 편집기에서 사용하는 키(복사, 붙여넣기, 실행 취소, 입력, 프로필 번호 등)는 패널 단축키로 쓸 수 없습니다",
  hotkey_taken: (name: string) => `${name}에서 이미 사용하는 키입니다`,
  unknown_hotkey_mode: (value: string) => `알 수 없는 방식입니다: \`${value}\``,
  unknown_value: (value: string) => `알 수 없는 값입니다: \`${value}\``,
  input_device_empty: "장치 이름을 입력하세요",
  unknown_model: (model: string) => `카탈로그에 없는 모델입니다: \`${model}\``,
  unknown_quant: (model: string, quant: string) => `모델 \`${model}\`에 양자화 \`${quant}\`가 없습니다`,
  language_not_pickable: (value: string) => `화면에서 선택할 수 없는 언어입니다: \`${value}\``,
  term_empty: "용어를 입력하세요",
  match_empty: "찾을 말을 입력하세요",
  model_empty: "모델 이름을 입력하세요",
  url_empty: "주소를 입력하세요",
  url_invalid: "올바른 http(s) 주소를 입력하세요",
  typing_cpm_zero: "타이핑 속도는 1 이상이어야 합니다",
  unknown_ui_language: (value: string) => `알 수 없는 화면 언어입니다: \`${value}\``,
  path_not_absolute: "절대 경로만 사용할 수 있습니다",
  no_remote_server: "원격 서버의 주소와 모델을 먼저 저장하세요",
  profile_no_remote_server: "‘기본 설정’의 ‘음성 인식’에서 원격 서버를 먼저 저장하세요",
  not_remote_provider: (id: string) => `원격 음성 인식 제공자가 아닙니다: ${id}`,
  name_empty: "이름을 입력하세요",
  id_empty: "id를 입력하세요",
  id_taken: (id: string) => `이미 있거나 이 기기의 단축키 설정에 남아 있는 id입니다: \`${id}\` (대소문자 무시)`,
  copy_source_missing: "복제할 프로필이 없습니다",
  profile_missing: (id: string) => `프로필이 없습니다: \`${id}\``,
  profile_gone: "프로필이 없습니다. 다른 곳에서 삭제했을 수 있습니다",
  bundle_empty: "번들 ID를 입력하세요",
  app_exists: "이미 추가한 앱입니다",
  title_pattern_empty: "정규식을 입력하세요",
  title_pattern_exists: "이미 추가한 정규식입니다",
  paste_keys_empty: "붙여넣기 키를 입력하세요",
  pack_not_here: (id: string) => `이 기기에 없는 언어 팩입니다: \`${id}\``,
  mixed_not_in_pack: (value: string) => `언어 팩에서 지원하지 않는 섞어 쓰는 언어입니다: \`${value}\``,
  too_many_mixed: "섞어 쓰는 언어는 2개까지 선택할 수 있습니다",
  pack_item_gone: "팩에 없는 항목입니다. 팩이 변경되었을 수 있습니다",
  no_relay: "릴레이를 먼저 연결하세요",
  relay_id: "릴레이 ID는 영문 소문자, 숫자, `-`, `_`로 1~32자까지 쓸 수 있습니다",
  new_relay_id: (id: string) =>
    `가져온 설정이 없습니다. 파일에서 릴레이 ID \`pipeline.relays.${id}\`를 영문 소문자, 숫자, \`-\`, \`_\` 1~32자(예: \`home\`)로 변경한 뒤 다시 가져오세요`,
  relay_uri_scheme: "연결 링크는 `talkloft-relay:`로 시작해야 합니다",
  relay_uri_version: "연결 링크의 버전을 읽지 못했습니다",
  relay_uri_newer: "새 버전의 연결 링크입니다. 앱을 업데이트하세요",
  relay_uri_token: "연결 링크의 토큰을 읽지 못했습니다",
  relay_uri_address: "연결 링크의 릴레이 주소를 읽지 못했습니다",
  relay_address: "`http`는 이 기기와 사설망(Tailscale 포함)에서만 쓸 수 있습니다. 다른 주소는 `https`를 쓰세요",
} satisfies Kinds;
