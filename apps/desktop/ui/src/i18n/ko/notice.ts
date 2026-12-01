// 알림·준비 상태·클립보드 사유·모델 문제·선택 텍스트 명령 사유 문구(`format.ts` 의 `noticeText`·`notReadyText`·
// `modelProblemText`·`commandReasonText`, D-70 작업 C). 알약과 설정 창이 함께 쓴다. 표는 바인딩의 `kind`·코드 값을 키로 쓴다.

export const notice = {
  /** `ClipboardReason` 마다(클립보드에만 남긴 까닭). */
  clipboard: {
    focus_changed: "다른 앱으로 옮겨 가서 클립보드에만 남겼어요",
    focus_unknown: "붙여넣을 앱을 알 수 없어 클립보드에만 남겼어요",
    accessibility_denied: "접근성 권한이 없어 클립보드에만 남겼어요",
    input_blocked: "관리자 권한 앱이라 클립보드에만 남겼어요",
    paste_failed: "붙여넣지 못해 클립보드에만 남겼어요",
    selection_changed: "선택이 바뀌어 바꾸지 않고 클립보드에만 남겼어요",
    not_editable: "편집할 수 없는 곳이라 바꾸지 않고 클립보드에만 남겼어요",
  },
  /** `NotReadyReason` 마다(녹음을 시작하지 못한 까닭). */
  notReady: {
    model_missing: (model: string) => `STT 모델(${model})을 아직 받지 않았어요`,
    model_downloading: "STT 모델을 받는 중이에요",
    model_loading: "STT 모델을 올리는 중이에요",
    model_failed: "STT 모델을 쓸 수 없어요",
    no_microphone: "마이크를 찾지 못했어요",
    microphone_denied: "마이크 권한이 없어요",
    microphone_failed: "마이크를 열지 못했어요",
    vad_failed: "음성 구간 감지를 준비하지 못했어요",
  },
  /** `ModelProblem` 마다(설정이 가리키는 STT 모델을 쓸 수 없는 까닭). */
  modelProblem: {
    unknown_provider: (provider: string) => `설정의 STT 제공자(${provider})가 stt.providers 에 없어요`,
    no_model: "STT 제공자 설정에 모델이 없어요",
    unknown_model: (model: string) =>
      `카탈로그에 없는 모델이에요(${model}). 카탈로그 밖 모델은 모델 파일을 직접 골라 주세요`,
    unknown_quant: (model: string, quant: string) => `모델(${model})에 양자화 ${quant}가 없어요`,
    not_downloaded: (model: string) => `STT 모델(${model})을 아직 받지 않았어요`,
    missing_file: (path: string) => `모델 파일이 없어요: ${path}`,
    unverified: "받은 모델 파일을 확인하지 못했어요. 받기를 누르면 먼저 확인해요",
    unreadable: "모델 파일을 읽지 못했어요",
    load_failed: "모델을 올리지 못했어요",
  },
  /** `Notice` 마다. `clipboard_only`·`command` 는 위 표와 아래 `command` 가 문구를 만든다. */
  kinds: {
    insert_failed: "입력하지 못했어요. 기록에서 다시 붙여넣을 수 있어요",
    transcription_failed: "받아쓰지 못했어요",
    nothing_heard: "들린 말이 없어요",
    not_ready: (reason: string) => `녹음할 수 없어요: ${reason}`,
    no_history: "아직 기록이 없어요",
    no_retry_audio: "다시 처리할 녹음이 없어요",
    preview_open: "미리보기를 먼저 끝내 주세요",
  },
  /** `CommandReason` 마다(선택 텍스트 명령 방식을 하지 않은 까닭, D-20·D-66). */
  command: {
    no_selection: "고칠 텍스트를 먼저 선택해 주세요",
    excluded: "이 앱에서는 선택 텍스트를 읽지 않아요",
    refused: "비밀번호 칸에서는 선택 텍스트를 읽지 않아요",
    too_long: (chars: number, max: number) =>
      `선택 텍스트가 너무 길어요(${chars.toLocaleString("ko-KR")}자, 최대 ${max.toLocaleString("ko-KR")}자)`,
    llm_disabled: "이 프로필은 LLM 이 꺼져 있어요",
    rewrite_failed: "선택 텍스트를 다시 쓰지 못했어요. 선택은 그대로예요",
  },
  /** 통합 처리(D-74) 발화를 릴레이가 처리하지 못해 이 기기에서 처리했을 때(`RelayFallbackReason` 마다 앞말). */
  relayFallback: {
    reason: {
      timeout: "릴레이가 제때 답하지 않아",
      unavailable: "릴레이에 닿지 않아",
      auth: "릴레이가 이 기기의 토큰을 받지 않아",
      invalid_output: "릴레이의 답이 맞지 않아",
    },
    inserted: (reason: string) => `${reason} 이 기기에서 처리했어요`,
    failed: (reason: string) => `${reason} 이 기기에서 처리했지만 받아쓰지 못했어요`,
  },
  /** 다음 녹음 중에 끝난 앞 발화의 알림(알약). */
  earlier: (text: string) => `앞 받아쓰기: ${text}`,
};
