import type { FieldErrorCode } from "../../bindings.ts";

// 칸 거절의 문장(`FieldError.code`, D-70 「백엔드는 문장 대신 구조를 넘긴다」). 셸의 `FieldErrorCode::message` 와 글자
// 그대로 같다 — 코드를 달기 전에 한국어 화면이 보던 문장이다. `hotkey_taken` 만 다르다: 셸은 키 경로를, 화면은 줄 이름을
// 말한다. 키는 `kind` 이고, 빠진 `kind` 는 아래 `satisfies` 가 잡는다.

type Kinds = { [K in FieldErrorCode["kind"]]: unknown };

const MODIFIERS = "수정 키(ctrl·option·cmd 등. shift 만으로는 안 된다)";

export const fieldErrors = {
  keys_empty: "단축키 표기가 비었다",
  keys_empty_part: "`+`로 나눈 단축키 표기에 빈 칸이 있다",
  keys_fn_unsupported: "`fn` 키는 macOS에서만 쓸 수 있다",
  keys_unknown: (notation: string) => `handy-keys가 읽지 못하는 단축키 표기다: ${notation}`,
  typing_key: `${MODIFIERS} 없이 누르는 키는 F 키만 늘 등록되는 단축키로 쓸 수 있다. 그 키를 어느 앱에서도 칠 수 없게 되기 때문이다. 수정 키와 함께 쓴다`,
  mouse_button: `마우스 왼쪽·오른쪽 단추는 ${MODIFIERS} 없이 늘 등록되는 단축키로 쓸 수 없다`,
  panel_key_unreadable:
    "패널 단축키에는 수정 키만 쓴 것, `fn`, 마우스 단추를 쓸 수 없다. 패널이 알아볼 수 없거나 다른 키를 누르는 도중에 눌리기 때문이다",
  panel_typing_key: `${MODIFIERS} 없이 누르는 키는 F 키만 패널 단축키로 쓸 수 있다. 패널에서는 그 키가 글자 입력이기 때문이다`,
  panel_editor_key: "미리보기 에디터가 쓰는 키(복사·붙여넣기·되돌리기·입력·프로필 번호 등)는 패널 단축키로 쓸 수 없다",
  hotkey_taken: (name: string) => `${name}에서 이미 쓰는 키예요`,
  unknown_hotkey_mode: (value: string) => `모르는 방식 \`${value}\``,
  unknown_value: (value: string) => `모르는 값 \`${value}\``,
  input_device_empty: "장치 이름이 비었다",
  unknown_model: (model: string) => `모델 \`${model}\` 은 카탈로그에 없다`,
  unknown_quant: (model: string, quant: string) => `모델 \`${model}\` 에 양자화 \`${quant}\` 가 없다`,
  language_not_pickable: (value: string) => `화면에서 고를 수 없는 언어 \`${value}\``,
  term_empty: "빈 용어는 더하지 않는다",
  match_empty: "`match` 가 비었다",
  model_empty: "모델 이름이 비었다",
  url_empty: "주소가 비었다",
  url_invalid: "base_url 이 올바른 http(s) 주소가 아니다",
  typing_cpm_zero: "타이핑 속도는 1 이상이어야 한다",
  unknown_ui_language: (value: string) => `모르는 화면 언어 \`${value}\``,
  path_not_absolute: "절대 경로만 쓴다",
  no_remote_server: "원격 서버 주소와 모델을 먼저 저장한다",
  profile_no_remote_server: "설정 화면의 음성 인식(STT) 방식에서 원격 서버를 먼저 저장한다",
  not_remote_provider: (id: string) => `원격 STT 제공자가 아니다: ${id}`,
  name_empty: "이름이 비었다",
  id_empty: "`id` 가 비었다",
  id_taken: (id: string) => `\`${id}\` 는 이미 있는 프로필이나 남은 이 기기 단축키 덮어쓰기와 겹친다(대소문자 무시)`,
  copy_source_missing: "복제할 프로필이 없다",
  profile_missing: (id: string) => `\`${id}\` 프로필이 없다`,
  profile_gone: "고치려는 프로필이 없다(다른 곳에서 지웠을 수 있다)",
  bundle_empty: "번들 ID 가 비었다",
  app_exists: "이미 있는 앱이다",
  title_pattern_empty: "정규식이 비었다",
  title_pattern_exists: "이미 있는 정규식이다",
  paste_keys_empty: "붙여넣기 키가 비었다",
  pack_not_here: (id: string) => `언어 팩 \`${id}\` 이 이 기기에 없다`,
  mixed_not_in_pack: (value: string) => `주 언어 팩에 섞어 쓰는 언어 \`${value}\` 칸이 없다`,
  too_many_mixed: "섞어 쓰는 언어는 2개까지다",
  pack_item_gone: "팩에 그 항목이 없다(팩이 바뀌었을 수 있다)",
  no_relay: "릴레이를 먼저 연결한다",
  relay_id: "릴레이 ID 는 영문 소문자·숫자·`-`·`_` 로 1~32자다",
  new_relay_id: (id: string) =>
    `가져올 설정의 릴레이 ID 가 꼴 밖이라 아무것도 가져오지 않았다: \`pipeline.relays.${id}\`. 가져올 파일에서 그 ID 를 영문 소문자·숫자·\`-\`·\`_\` 1~32자(예: \`home\`)로 바꿔 다시 가져온다`,
  relay_uri_scheme: "연결 링크는 `talkloft-relay:` 로 시작한다",
  relay_uri_version: "연결 링크의 판 번호를 읽지 못했다",
  relay_uri_newer: "이 앱보다 새 판의 연결 링크다(앱을 올린다)",
  relay_uri_token: "연결 링크의 토큰을 읽지 못했다",
  relay_uri_address: "연결 링크의 릴레이 주소를 읽지 못했다",
  relay_address: "`http` 릴레이 주소는 루프백·사설망(Tailscale 포함)만 쓴다. 다른 주소는 `https` 여야 한다",
} satisfies Kinds;
