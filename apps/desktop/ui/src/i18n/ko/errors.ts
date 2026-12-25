// 명령 오류·모델 받기 실패·할 일 목록의 문구(`format.ts` 의 `commandErrorText`·`downloadFailureText`·`todoText`). 알림·준비
// 상태(`noticeText`·`notReadyText`)는 `notice.ts` 몫이다(D-70 작업 C).

import { common } from "./common.ts";

export const errors = {
  /** `CommandError` 의 `kind` 마다. 원문(경로·OS 오류)을 붙이는 것은 함수다. */
  command: {
    starting: "앱이 아직 시작 중이에요. 잠시 뒤 다시 해 주세요",
    start_failed: "앱이 시작하지 못했어요. 앱을 다시 켜 주세요",
    not_recovering: "설정을 읽지 못한 채 떴을 때만 할 수 있어요",
    dictation_busy: "받아쓰기가 끝난 뒤 다시 해 주세요",
    capture_busy: "이미 단축키를 기록하는 중이에요",
    captureAccessibility: "접근성 권한이 없어 키를 기록하지 못했어요",
    capture_failed: "키를 기록하지 못했어요",
    history_store: "기록을 읽거나 저장하지 못했어요",
    history_not_found: "그 기록을 찾지 못했어요",
    clipboard: "클립보드에 올리지 못했어요",
    stats_period: "기간이 올바르지 않아요. 끝일이 시작일보다 앞이 아닌지 보세요",
    empty_text: "고친 텍스트가 비었어요",
    onboarding_file: "안내 진행 상태를 저장하지 못했어요",
    settings_unreadable: "저장된 설정을 읽지 못했어요",
    settingsUnreadableWith: (messages: string) => `저장된 설정을 읽지 못했어요:\n${messages}`,
    settings_write: "설정을 저장하지 못했어요",
    /** 동기화 오류는 `problem` 으로 「동기화」 사전(`sync.problems`)의 문구를 고른다. 모르는 값이면 이것이다. */
    sync: "동기화하지 못했어요",
    settings_reset: (detail: string) => `설정을 처음 값으로 다시 만들지 못했어요: ${detail}`,
    change_not_found: "그 변경 기록이 없어요(최근 50개만 남아요)",
    change_unreadable: "그 변경 기록의 이전 값을 읽지 못했어요",
    expired: "그사이 미리보기가 바뀌었어요. 처음부터 다시 해 주세요",
    keychain: "보안 저장소(키체인)를 쓰지 못했어요",
    secret_name_reserved: common.secretNameReserved,
    input_devices: "입력 장치 목록을 읽지 못했어요",
    open_system_settings: "시스템 설정을 열지 못했어요",
    open_link: "브라우저로 열지 못했어요",
    external_model: "직접 고른 모델 파일은 받지 않아요",
    model_download_busy: "다른 모델을 받는 중이에요. 끝난 뒤 다시 눌러 주세요",
    picked_path: "고른 것을 파일 경로로 쓸 수 없어요",
    export_exists: (files: string) => `같은 이름 파일이 있어 아무것도 쓰지 않았어요: ${files}`,
    diagnostics_exists: "이미 같은 이름의 파일이 있어 덮어쓰지 않았어요. 다른 이름을 고르세요",
    diagnostics_unreadable: (detail: string) => `진단 정보에 넣을 것을 모으지 못했어요: ${detail}`,
    file_write: (detail: string) => `파일을 쓰지 못했어요: ${detail}`,
    preview_closed: "미리보기가 이미 닫혔어요",
    preview_result: "그 정리 결과가 없어요",
    preview_no_words: "다시 실행할 말이 없어요. 다시 말해 주세요",
    preview_busy: "다시 정리하거나 말로 고치는 중이에요. 끝난 뒤 다시 해 주세요",
    preview_profile: "그 번호의 프로필이 없어요",
    preview_command: "선택 텍스트를 고치는 미리보기에서는 할 수 없어요",
    playground_too_many_calls: (estimated: number, limit: number) =>
      `이번에 부를 호출이 ${estimated}회로 한 번에 허용하는 ${limit}회를 넘어요. 확인한 뒤 다시 돌려 주세요`,
    playground_values: "실험 값이 지금 설정과 맞지 않아요. 시작 프로필을 다시 골라 주세요",
    playground_engine: "정리나 음성 인식을 준비하지 못해 돌리지 않았어요. API 키와 모델을 확인해 주세요",
    playground_save: "실험 결과 파일을 쓰지 못해 돌리지 않았어요. 데이터 폴더의 쓰기 권한을 확인해 주세요",
    playground_recording_gone: "녹음이 없어요(받아쓰기가 시작됐거나 화면을 떠나 버렸어요). 다시 녹음해 주세요",
    notice_missing: "라이선스 고지 파일을 찾지 못했어요. 앱을 다시 설치해 주세요",
    update_not_ready: "받아 둔 업데이트가 없어요. 「업데이트 확인」을 먼저 눌러 주세요",
    internal: "앱 안에서 오류가 났어요. 문제 해결의 진단 정보로 알려 주세요",
  },
  /** `DownloadFailure` 의 `kind` 마다. */
  download: {
    no_space: (needed: string, available: string) => `디스크 공간이 모자라요(필요 ${needed}, 남은 공간 ${available})`,
    network: "서버에 연결하지 못했어요. 네트워크를 확인해 주세요",
    http: (status: number) => `서버가 오류로 답했어요(HTTP ${status})`,
    verification: "받은 파일이 카탈로그와 맞지 않아요. 다시 받아 주세요",
    busy: "다른 talkloft(CLI 등)가 이 모델을 받는 중이에요",
    io: (detail: string) => `파일을 쓰지 못했어요: ${detail}`,
    other: "모델을 받지 못했어요",
  },
  /** `TodoItem` 의 `kind` 마다(할 일 목록의 긴 문장. 홈의 짧은 이름은 `home.todoShort`). */
  todo: {
    settings_unreadable: (label: string) => `설정을 읽지 못해 받아쓰기를 시작하지 않았어요(${label})`,
    accessibility_missing: "접근성 권한이 없어요",
    microphone_denied: "마이크 권한이 꺼져 있어요",
    microphone_not_asked: "마이크 권한을 아직 묻지 않았어요",
    model_missing: (model: string) => `STT 모델(${model})을 받아야 해요`,
    model_downloading: (percent: number) => `STT 모델 받는 중 (${percent}%)`,
    model_loading: "STT 모델을 올리는 중이에요",
    model_failed: (problem: string) => `STT 모델을 쓸 수 없어요: ${problem}`,
    vad_model_missing:
      "음성 구간 모델(Silero VAD)이 없어 녹음할 수 없어요. 설정에서 vad.backend 를 earshot 으로 바꾸거나 TALKLOFT_SILERO_MODEL 로 모델 파일을 알려 주세요",
    sync_trouble: (problem: string) => `동기화가 이어서 실패해요: ${problem}`,
    hotkey_failed: (keys: string, action: string, reason: string) => `단축키 ${keys} (${action})를 등록하지 못했어요. ${reason}`,
    hotkeyStart: {
      not_yet: "단축키를 아직 등록하지 않았어요",
      accessibility: "접근성 권한이 없어 단축키를 등록하지 못했어요",
      failed: "단축키 감시를 시작하지 못했어요",
      stopped: "단축키 감시가 멈췄어요",
      settings_unreadable: "설정을 읽지 못해 단축키를 등록하지 않았어요",
    },
    hotkeyFailure: {
      invalid_keys: "키 이름을 읽을 수 없어요",
      refused: "다른 단축키와 겹치거나 다른 앱이 쓰고 있을 수 있어요",
    },
  },
  /** 기록 한 줄의 상태(`historyStatus`). */
  historyStatus: {
    inserted: "입력함",
    insertUnconfirmed: "붙여넣기 확인 안 됨",
    insertUnconfirmedHint: "앱이 붙여넣기를 받았는지 확인하지 못했어요. 안 들어갔으면 눌러서 텍스트를 가져가세요",
    insertFailed: "입력하지 못함",
    insertFailedHint: "키보드에서 입력하지 못한 받아쓰기예요. 눌러서 텍스트를 가져가세요",
    clipboardOnly: "클립보드에만",
    clipboardOnlyHint: "붙여넣지 않고 클립보드에만 남겼어요. 그 뒤에 다른 것을 복사했다면 눌러서 텍스트를 가져가세요",
    cancelled: "취소",
    empty: "들린 말 없음",
    failed: "실패",
    failedHint: "입력하지 못했어요. 받아쓴 것이 있으면 눌러서 볼 수 있어요",
  },
  /** 기록의 시각(`formatWhen`). */
  when: {
    yesterday: (time: string) => `어제 ${time}`,
    date: (month: number, day: number) => `${month}월 ${day}일`,
    withYear: (year: number, date: string) => `${year}년 ${date}`,
  },
  /** `save_correction` 결과(`saveMessage`). */
  correctionUnchanged: "바뀐 것이 없어 저장하지 않았어요.",
  correctionSaved: "저장했어요.",
};
