// 명령 오류·모델 받기 실패·할 일 목록의 문구(`format.ts` 의 `commandErrorText`·`downloadFailureText`·`todoText`). 알림·준비
// 상태(`noticeText`·`notReadyText`)는 `notice.ts` 몫이다(D-70 작업 C).

import { common } from "./common.ts";

export const errors = {
  /** `CommandError` 의 `kind` 마다. 원문(경로·OS 오류)을 붙이는 것은 함수다. */
  command: {
    starting: "앱을 시작하는 중입니다. 잠시 후 다시 시도하세요",
    start_failed: "앱을 시작하지 못했습니다. 앱을 다시 시작하세요",
    not_recovering: "설정을 읽지 못한 상태에서만 할 수 있습니다",
    dictation_busy: "받아쓰기가 끝난 뒤 다시 시도하세요",
    capture_busy: "이미 단축키를 기록하고 있습니다",
    captureAccessibility: "접근성 권한이 없어 키를 기록하지 못했습니다",
    capture_failed: "키를 기록하지 못했습니다",
    history_store: "기록을 읽거나 저장하지 못했습니다",
    history_not_found: "기록을 찾을 수 없습니다",
    clipboard: "클립보드에 복사하지 못했습니다",
    stats_period: "종료일은 시작일과 같거나 뒤여야 합니다",
    empty_text: "수정한 텍스트가 비어 있습니다",
    onboarding_file: "안내 진행 상태를 저장하지 못했습니다",
    settings_unreadable: "저장된 설정을 읽지 못했습니다",
    settingsUnreadableWith: (messages: string) => `저장된 설정을 읽지 못했습니다:\n${messages}`,
    settings_write: "설정을 저장하지 못했습니다",
    /** 동기화 오류는 `problem` 으로 「동기화」 사전(`sync.problems`)의 문구를 고른다. 모르는 값이면 이것이다. */
    sync: "동기화하지 못했습니다",
    settings_reset: (detail: string) => `설정을 초기화하지 못했습니다: ${detail}`,
    change_not_found: "변경 기록을 찾을 수 없습니다. 최근 50개만 보관합니다",
    change_unreadable: "변경 기록의 이전 값을 읽지 못했습니다",
    expired: "그동안 내용이 변경되었습니다. 처음부터 다시 시도하세요",
    keychain: "보안 저장소(키체인)에 접근하지 못했습니다",
    secret_name_reserved: common.secretNameReserved,
    input_devices: "입력 장치 목록을 읽지 못했습니다",
    open_system_settings: "시스템 설정을 열지 못했습니다",
    open_link: "브라우저에서 열지 못했습니다",
    external_model: "직접 선택한 모델 파일은 다운로드하지 않습니다",
    model_download_busy: "다른 모델을 다운로드하고 있습니다. 끝난 뒤 다시 시도하세요",
    picked_path: "선택한 항목을 파일 경로로 사용할 수 없습니다",
    export_exists: (files: string) => `이름이 같은 파일이 있어 저장하지 않았습니다: ${files}`,
    diagnostics_exists: "이름이 같은 파일이 있습니다. 다른 이름을 선택하세요",
    diagnostics_unreadable: (detail: string) => `진단 정보를 모으지 못했습니다: ${detail}`,
    file_write: (detail: string) => `파일을 저장하지 못했습니다: ${detail}`,
    preview_closed: "미리보기가 이미 닫혔습니다",
    preview_result: "정리 결과를 찾을 수 없습니다",
    preview_no_words: "다시 실행할 말이 없습니다. 다시 말하세요",
    preview_busy: "다시 정리하거나 음성으로 수정하는 중입니다. 끝난 뒤 다시 시도하세요",
    preview_profile: "이 번호의 프로필이 없습니다",
    preview_command: "선택 텍스트를 수정하는 미리보기에서는 할 수 없습니다",
    playground_too_many_calls: (estimated: number, limit: number) =>
      `이번 호출은 ${estimated}회로, 한도 ${limit}회를 넘습니다. 확인한 뒤 다시 실행하세요`,
    playground_values: "실험 값이 현재 설정과 맞지 않습니다. 시작 프로필을 다시 선택하세요",
    playground_engine: "정리나 음성 인식을 준비하지 못했습니다. API 키와 모델을 확인하세요",
    playground_save: "실험 결과 파일을 저장하지 못했습니다. 데이터 폴더의 쓰기 권한을 확인하세요",
    playground_recording_gone: "녹음이 없습니다. 받아쓰기를 시작했거나 화면을 나가면 녹음이 삭제됩니다. 다시 녹음하세요",
    notice_missing: "라이선스 고지 파일을 찾지 못했습니다. 앱을 다시 설치하세요",
    update_not_ready: "다운로드한 업데이트가 없습니다. ‘업데이트 확인’을 먼저 누르세요",
    internal: "앱에 문제가 생겼습니다. ‘문제 해결’에서 진단 정보를 내보내 알려 주세요",
  },
  /** `DownloadFailure` 의 `kind` 마다. */
  download: {
    no_space: (needed: string, available: string) => `디스크 공간이 부족합니다(필요 ${needed}, 남은 공간 ${available})`,
    network: "서버에 연결하지 못했습니다. 네트워크를 확인하세요",
    http: (status: number) => `서버 오류입니다(HTTP ${status})`,
    verification: "다운로드한 파일이 손상되었습니다. 다시 다운로드하세요",
    busy: "다른 talkloft(CLI 등)가 이 모델을 다운로드하고 있습니다",
    io: (detail: string) => `파일을 저장하지 못했습니다: ${detail}`,
    other: "모델을 다운로드하지 못했습니다",
  },
  /** `TodoItem` 의 `kind` 마다(할 일 목록의 긴 문장. 홈의 짧은 이름은 `home.todoShort`). */
  todo: {
    settings_unreadable: (label: string) => `설정을 읽지 못해 받아쓰기를 시작하지 않았습니다(${label})`,
    accessibility_missing: "접근성 권한이 없습니다",
    microphone_denied: "마이크 권한이 꺼져 있습니다",
    microphone_not_asked: "마이크 권한을 아직 요청하지 않았습니다",
    model_missing: (model: string) => `음성 인식 모델(${model})을 다운로드해야 합니다`,
    model_downloading: (percent: number) => `음성 인식 모델 다운로드 중 (${percent}%)`,
    model_loading: "음성 인식 모델 불러오는 중",
    model_failed: (problem: string) => `음성 인식 모델을 사용할 수 없습니다: ${problem}`,
    vad_model_missing:
      "음성 구간 모델(Silero VAD)이 없어 녹음할 수 없습니다. 설정의 vad.backend를 earshot으로 변경하거나 TALKLOFT_SILERO_MODEL에 모델 파일의 위치를 지정하세요",
    sync_trouble: (problem: string) => `동기화가 계속 실패합니다: ${problem}`,
    hotkey_failed: (keys: string, action: string, reason: string) => `단축키 ${keys}(${action})를 등록하지 못했습니다. ${reason}`,
    hotkeyStart: {
      not_yet: "단축키를 아직 등록하지 않았습니다",
      accessibility: "접근성 권한이 없어 단축키를 등록하지 못했습니다",
      failed: "단축키 감시를 시작하지 못했습니다",
      stopped: "단축키 감시가 중지되었습니다",
      settings_unreadable: "설정을 읽지 못해 단축키를 등록하지 않았습니다",
    },
    hotkeyFailure: {
      invalid_keys: "키 이름을 읽을 수 없습니다",
      refused: "다른 단축키와 겹치거나 다른 앱에서 사용 중일 수 있습니다",
    },
  },
  /** 기록 한 줄의 상태(`historyStatus`). */
  historyStatus: {
    inserted: "입력함",
    insertUnconfirmed: "붙여넣기 확인 안 됨",
    insertUnconfirmedHint: "앱에 붙여넣었는지 확인하지 못했습니다. 입력되지 않았으면 눌러서 텍스트를 복사하세요",
    insertFailed: "입력하지 못함",
    insertFailedHint: "키보드에서 입력하지 못했습니다. 눌러서 텍스트를 복사하세요",
    clipboardOnly: "클립보드에만",
    clipboardOnlyHint: "붙여넣지 않고 클립보드에만 복사했습니다. 그 뒤에 다른 것을 복사했다면 눌러서 텍스트를 복사하세요",
    cancelled: "취소",
    empty: "인식된 말 없음",
    failed: "실패",
    failedHint: "입력하지 못했습니다. 받아쓴 내용이 있으면 눌러서 볼 수 있습니다",
  },
  /** 기록의 시각(`formatWhen`). */
  when: {
    yesterday: (time: string) => `어제 ${time}`,
    date: (month: number, day: number) => `${month}월 ${day}일`,
    withYear: (year: number, date: string) => `${year}년 ${date}`,
  },
  /** `save_correction` 결과(`saveMessage`). */
  correctionUnchanged: "변경된 내용이 없어 저장하지 않았습니다.",
  correctionSaved: "저장했습니다.",
};
