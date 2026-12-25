// 알림·준비 상태·클립보드 사유·모델 문제·선택 텍스트 명령 사유 문구(`format.ts` 의 `noticeText`·`notReadyText`·
// `modelProblemText`·`commandReasonText`, D-70 작업 C). 알약과 설정 창이 함께 쓴다. 표는 바인딩의 `kind`·코드 값을 키로 쓴다.

export const notice = {
  /** `ClipboardReason` 마다(클립보드에만 남긴 까닭). */
  clipboard: {
    focus_changed: "앱이 바뀌어 클립보드에만 복사했습니다",
    focus_unknown: "붙여넣을 앱을 찾지 못해 클립보드에만 복사했습니다",
    accessibility_denied: "접근성 권한이 없어 클립보드에만 복사했습니다",
    input_blocked: "관리자 권한 앱이라 클립보드에만 복사했습니다",
    paste_failed: "붙여넣지 못해 클립보드에만 복사했습니다",
    selection_changed: "선택이 변경되어 클립보드에만 복사했습니다",
    not_editable: "편집할 수 없는 곳이라 클립보드에만 복사했습니다",
  },
  /** `NotReadyReason` 마다(녹음을 시작하지 못한 까닭). */
  notReady: {
    model_missing: (model: string) => `음성 인식 모델(${model})이 없습니다`,
    model_downloading: "음성 인식 모델 다운로드 중입니다",
    model_loading: "음성 인식 모델을 불러오는 중입니다",
    model_failed: "음성 인식 모델을 사용할 수 없습니다",
    no_microphone: "마이크를 찾지 못했습니다",
    microphone_denied: "마이크 권한이 없습니다",
    microphone_failed: "마이크를 열지 못했습니다",
    vad_failed: "음성 구간 감지를 준비하지 못했습니다",
  },
  /** `ModelProblem` 마다(설정이 가리키는 STT 모델을 쓸 수 없는 까닭). */
  modelProblem: {
    unknown_provider: (provider: string) => `설정의 음성 인식 제공자(${provider})를 찾지 못했습니다`,
    no_model: "음성 인식 제공자 설정에 모델이 없습니다",
    unknown_model: (model: string) =>
      `카탈로그에 없는 모델입니다(${model}). 모델 파일을 직접 선택하세요`,
    unknown_quant: (model: string, quant: string) => `모델(${model})에 양자화 ${quant}가 없습니다`,
    not_downloaded: (model: string) => `음성 인식 모델(${model})이 없습니다`,
    missing_file: (path: string) => `모델 파일이 없습니다: ${path}`,
    unverified: "다운로드한 모델 파일을 확인하지 못했습니다. ‘다운로드’를 누르면 먼저 확인합니다",
    unreadable: "모델 파일을 읽지 못했습니다",
    load_failed: "모델을 불러오지 못했습니다",
  },
  /** `Notice` 마다. `clipboard_only`·`command` 는 위 표와 아래 `command` 가 문구를 만든다. */
  kinds: {
    insert_failed: "입력하지 못했습니다. 기록에서 다시 붙여넣을 수 있습니다",
    transcription_failed: "받아쓰지 못했습니다",
    nothing_heard: "인식된 말이 없습니다",
    not_ready: (reason: string) => `녹음할 수 없습니다: ${reason}`,
    no_history: "기록이 없습니다",
    no_retry_audio: "다시 처리할 녹음이 없습니다",
    preview_open: "미리보기를 먼저 종료하세요",
  },
  /** `CommandReason` 마다(선택 텍스트 명령 방식을 하지 않은 까닭, D-20·D-66). */
  command: {
    no_selection: "수정할 텍스트를 먼저 선택하세요",
    excluded: "이 앱에서는 선택 텍스트를 읽지 않습니다",
    refused: "비밀번호 칸에서는 선택 텍스트를 읽지 않습니다",
    too_long: (chars: number, max: number) =>
      `선택 텍스트가 너무 깁니다(${chars.toLocaleString("ko-KR")}자, 최대 ${max.toLocaleString("ko-KR")}자)`,
    llm_disabled: "이 프로필은 LLM이 꺼져 있습니다",
    rewrite_failed: "선택 텍스트를 다시 쓰지 못했습니다. 선택한 내용은 그대로입니다",
  },
  /** 통합 처리(D-74) 발화를 릴레이가 처리하지 못해 이 기기에서 처리했을 때(`RelayFallbackReason` 마다 앞말). */
  relayFallback: {
    reason: {
      timeout: "릴레이가 제때 응답하지 않아",
      unavailable: "릴레이에 연결되지 않아",
      auth: "릴레이가 토큰을 거절해",
      invalid_output: "릴레이의 응답이 올바르지 않아",
    },
    inserted: (reason: string) => `${reason} 이 기기에서 처리했습니다`,
    failed: (reason: string) => `${reason} 이 기기에서 처리했지만 받아쓰지 못했습니다`,
  },
  /** 릴레이 계정의 이번 달 한도를 넘었을 때(`LimitOutcome` 마다). 풀리는 날은 알약의 힌트 줄이다. */
  limit: {
    name: { audio: "음성", tokens: "정리" },
    outcome: {
      inserted: (limit: string) => `이번 달 ${limit} 한도를 초과해 릴레이 없이 처리했습니다`,
      not_transcribed: (limit: string) => `받아쓰지 못했습니다. 이번 달 릴레이의 ${limit} 한도를 초과했습니다`,
      not_rewritten: (limit: string) =>
        `선택 텍스트를 다시 쓰지 못했습니다. 이번 달 릴레이의 ${limit} 한도를 초과했습니다`,
    },
    resets: (date: string) => `${date}부터 다시 사용할 수 있습니다`,
  },
  /** 다음 녹음 중에 끝난 앞 발화의 알림(알약). */
  earlier: (text: string) => `이전 받아쓰기: ${text}`,
};
