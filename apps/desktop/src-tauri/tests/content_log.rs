//! 내용 디버그 모드(logging.md 「내용 디버그 모드」): 켜져 있으면 받아쓴 내용은 `content-*.log` 에만 가고 일반 로그에는
//! 가지 않는다.
//!
//! 이 시험은 따로 된 시험 바이너리이고 시험이 하나뿐이며, 구독자를 전역으로 건다(실제 앱의 `logging::init` 과 같은 길).
//! 범위 구독자(`set_default`)는 그 스레드의 줄만 받아 블로킹 스레드(수정 로그 저장 등)의 줄을 보지 못하고, 그 스레드가
//! 먼저 지난 로그 자리는 tracing 의 호출 지점 관심 캐시에 「받는 구독자 없음」으로 굳어 이 스레드의 줄까지 빠질 수 있다
//! (단위 시험으로 두었을 때 8번 중 1번, logging.md 「시험」).

use std::collections::VecDeque;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use talkloft_app::dictation::{
    Context, Delivery, Dictation, EditOpKind, EditPurpose, HotkeyControl, LlmSource, NotStarted,
    Output, PendingReceipt, Ports, PreviewNote, PreviewSync, Recorder, Recording, SttSource,
    UiEvents,
};
use talkloft_app::events::{DictationFinished, EditSource, PillState, PillTranscriptChanged};
use talkloft_audio::LevelCallback;
use talkloft_config::config_file::{LoggingConfig, VadConfig};
use talkloft_config::{HotkeyAction, Platform, Profile};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, LlmCapabilities, LlmChain,
    LlmProvider, LlmRequest, LlmResult, ProviderError, Sensitive, SttCapabilities, SttChain,
    SttProvider, SttRequest, SttResult, TraceRecorder, async_trait,
};
use talkloft_platform::{
    CommandKind, FocusError, FocusedApp, HotkeyCommand, InsertOptions, ReceiptStatus,
};
use talkloft_runtime::logging::{self, LogKind, LogOptions, SystemClock};
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::{Assembly, AssemblyError, Secrets};
use talkloft_store::{Store, UtteranceId};

const CANARY: &str = "카나리아깃헙문장";
/// 받아쓴 발화. 다섯 단어라 프로필 기본 `skip_llm_max_words`(4)를 넘어 LLM 정리까지 간다.
const SPOKEN: &str = "카나리아깃헙문장 하나 둘 셋 넷";
/// LLM 응답. 받아쓴 것과 다른 카나리아를 넣어 정리 단계의 내용도 따로 찾는다.
const CLEANED: &str = "카나리아정리문장 하나 둘 셋 넷.";
/// 미리보기에서 고친 글.
const EDITED: &str = "카나리아편집문장.";
/// 패널에서 말한 지시. 글이 아니라 어디에도 남지 않는다 — 내용 로그와 기록 DB에도.
const INSTRUCTION: &str = "비밀지시 영어로 바꿔 줘";
/// 음성 수정으로 글이 된 것. 받아쓴 말은 [`SPOKEN`] 이고 정리 결과는 [`CLEANED`] 다.
const VOICED: &str = "카나리아편집문장. 카나리아정리문장 하나 둘 셋 넷.";

struct OneChunk(Mutex<VecDeque<AudioChunk>>, AtomicBool, tokio::sync::Notify);

#[async_trait]
impl AudioSource for OneChunk {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        loop {
            if let Some(chunk) = self.0.lock().unwrap().pop_front() {
                return Ok(Some(chunk));
            }
            let notified = self.2.notified();
            if self.1.load(Ordering::SeqCst) {
                return Ok(None);
            }
            notified.await;
        }
    }

    fn stop(&self) {
        self.1.store(true, Ordering::SeqCst);
        self.2.notify_waiters();
    }
}

impl Recording for OneChunk {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        self.stop();
        None
    }
}

struct Mic;

impl Recorder for Mic {
    fn replay(
        &self,
        _: &[f32],
        _: Option<String>,
        _: &VadConfig,
    ) -> Result<Arc<dyn AudioSource>, NotStarted> {
        unreachable!("this test does not retry")
    }

    fn start(&self, _: LevelCallback) -> Result<Arc<dyn Recording>, NotStarted> {
        let chunk = AudioChunk {
            pcm: Arc::from(vec![0.0_f32; 1600]),
            start_ms: 0,
            end_ms: 100,
            weak: None,
        };
        Ok(Arc::new(OneChunk(
            Mutex::new(VecDeque::from([chunk])),
            AtomicBool::new(false),
            tokio::sync::Notify::new(),
        )))
    }
}

/// 받아쓸 말. 시험이 발화마다 바꾼다.
static WORDS: Mutex<&str> = Mutex::new(SPOKEN);

struct Stt;

#[async_trait]
impl SttProvider for Stt {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities::default()
    }

    async fn transcribe(&self, _: SttRequest, _: CancelToken) -> Result<SttResult, ProviderError> {
        Ok(SttResult {
            text: Sensitive::new((*WORDS.lock().unwrap()).to_owned()),
            language: None,
            elapsed: std::time::Duration::ZERO,
            model: "fake".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
            vocabulary_echo_removed: false,
        })
    }
}

impl SttSource for Stt {
    fn chain(&self, _: &str) -> Result<Arc<SttChain>, NotStarted> {
        Ok(Arc::new(SttChain::new(vec![ChainEntry::new(
            Arc::new(Stt) as Arc<dyn SttProvider>,
            None,
        )])))
    }
}

/// 설정의 체인 첫 칸을 정리 결과를 내는 가짜 제공자로 바꾼다(실제 서버에 닿지 않게).
struct Llm;

/// 켜면 지시가 든 요청에 실패한다.
static REFUSE: AtomicBool = AtomicBool::new(false);
/// 지시로 고친 글.
const REWRITTEN: &str = "카나리아수정문장.";

#[async_trait]
impl LlmProvider for Llm {
    fn id(&self) -> &str {
        "anthropic-fast"
    }

    fn capabilities(&self) -> LlmCapabilities {
        LlmCapabilities::default()
    }

    fn request_params(&self, _: &LlmRequest) -> Option<serde_json::Value> {
        Some(serde_json::json!({}))
    }

    async fn complete(&self, req: LlmRequest, _: CancelToken) -> Result<LlmResult, ProviderError> {
        let edit = req
            .messages
            .iter()
            .any(|m| m.content.expose().contains(INSTRUCTION));
        if edit && REFUSE.load(Ordering::SeqCst) {
            return Err(ProviderError::unavailable("http 503"));
        }
        let text = if edit { REWRITTEN } else { CLEANED };
        Ok(LlmResult {
            text: Sensitive::new(text.to_owned()),
            model: "fake".into(),
            input_tokens: None,
            output_tokens: None,
            elapsed: std::time::Duration::ZERO,
        })
    }
}

impl LlmSource for Llm {
    fn chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        let chain = assembly.profile_llm_chain(profile)?;
        Ok(LlmChain::new(
            vec![ChainEntry::new(Arc::new(Llm) as Arc<dyn LlmProvider>, None)],
            chain.budget(),
        ))
    }

    fn edit_chain(
        &self,
        assembly: &Assembly,
        profile: Option<&Profile>,
    ) -> Result<LlmChain, AssemblyError> {
        self.chain(assembly, profile)
    }
}

struct Received;

impl PendingReceipt for Received {
    fn wait(self: Box<Self>) -> ReceiptStatus {
        ReceiptStatus::Received
    }
}

struct SameApp;

impl Output for SameApp {
    fn focused_app(&self) -> Result<FocusedApp, FocusError> {
        Ok(FocusedApp {
            app_id: Some("com.apple.TextEdit".into()),
            pid: Some(7),
            ..FocusedApp::default()
        })
    }

    fn insert(&self, _: &str, _: &FocusedApp, _: &InsertOptions, _: CancelToken) -> Delivery {
        Delivery::Pasted(Box::new(Received))
    }

    fn activate(&self, _: &FocusedApp) -> bool {
        true
    }
}

struct Quiet;

impl HotkeyControl for Quiet {
    fn set_busy(&self, _: talkloft_platform::HotkeyBusy) {}
    fn recording_ended(&self) {}
    fn chord(&self, _: Vec<talkloft_platform::HeldHotkey>) -> Option<std::time::Instant> {
        None
    }
}

impl UiEvents for Quiet {
    fn pill(&self, _: PillState) {}
    fn pill_sequence(&self, _: Vec<PillState>) {}
    fn levels(&self, _: Vec<f32>) {}
    fn finished(&self, _: DictationFinished) {}
    fn open_editor(&self, _: UtteranceId, _: EditSource) {}
    fn transcript_changed(&self, _: PillTranscriptChanged) {}
    fn preview(&self, _: Option<UtteranceId>) {}
}

async fn until(check: impl Fn() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("it did not happen in time");
}

#[tokio::test]
async fn content_debug_mode_writes_text_only_to_the_content_log() {
    let logs = tempfile::tempdir().unwrap();
    let mut options = LogOptions::new(LogKind::App, logs.path(), &LoggingConfig::default());
    options.content_debug_until = Some("2999-01-01T00:00:00Z".into());
    let (dispatch, logging) = logging::build(options, Arc::new(SystemClock)).unwrap();
    tracing::dispatcher::set_global_default(dispatch).unwrap();

    // 새 설정 DB의 처음 값과 같은 설정.
    let config = Arc::new(
        talkloft_config::settings::initial_settings(Platform::MacOs)
            .to_config_set(Platform::MacOs)
            .unwrap()
            .value,
    );
    let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
    let assembly = Arc::new(Assembly::build(config, &secrets).unwrap());
    let data = tempfile::tempdir().unwrap();
    let store = Store::open(data.path().join("history.db")).unwrap();
    let device = store.register_device("test").unwrap();
    let store = Arc::new(Mutex::new(store));
    let dictation = Dictation::new(
        Context {
            platform: Platform::MacOs,
            assembly: Arc::new(move || Arc::clone(&assembly)),
            store: Arc::clone(&store),
            device_id: device.id,
            traces: TraceRecorder::new(Arc::clone(&store), device.id),
            content: Some(logging.content()),
            // 보관은 꺼져 있다(처음 값) — 이 폴더에는 아무것도 쓰이지 않는다.
            recent_audio: talkloft_runtime::recent_audio::RecentAudio::in_data_dir(logs.path()),
            data_dir: logs.path().to_owned(),
        },
        Ports {
            recorder: Arc::new(Mic),
            stt: Arc::new(Stt),
            llm: Arc::new(Llm),
            output: Arc::new(SameApp),
            hotkeys: Arc::new(Quiet),
            ui: Arc::new(Quiet),
        },
    );
    let press = |kind| HotkeyCommand {
        action: HotkeyAction::Record,
        kind,
        at: std::time::Instant::now(),
        held: false,
    };
    dictation.handle(&press(CommandKind::Start));
    // 녹음 중 `Tab` 으로 미리보기에 보내 패널에서 글을 고치고, 말로 덧붙인 뒤 입력한다. 화면이 보낸 글과 음성 수정의 결과도
    // 일반 로그에 가면 안 된다.
    dictation.handle(&HotkeyCommand {
        action: HotkeyAction::Preview,
        kind: CommandKind::Trigger,
        at: std::time::Instant::now(),
        held: false,
    });
    let processing = dictation.handle(&press(CommandKind::Stop)).unwrap();
    let mut opened = false;
    for _ in 0..400 {
        if dictation.preview_view().is_ok() {
            opened = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(opened, "preview did not open");
    let utterance_id = dictation.preview_view().unwrap().utterance_id;
    let sync = |revision, text: &str, ops, locked, seq| {
        let end = u32::try_from(text.encode_utf16().count()).unwrap();
        PreviewSync {
            utterance_id: utterance_id.clone(),
            revision,
            text: text.into(),
            from: end,
            to: end,
            head: end,
            result: 0,
            ops,
            locked,
            seq,
        }
    };
    let edited = vec![EditOpKind::Edit];
    dictation
        .preview_sync(sync(1, EDITED, edited.clone(), false, 0))
        .unwrap();
    dictation.handle(&press(CommandKind::Start));
    dictation
        .preview_sync(sync(2, EDITED, edited, true, 0))
        .unwrap();
    dictation.handle(&press(CommandKind::Stop));
    let mut outcome = None;
    for _ in 0..400 {
        outcome = dictation.preview_view().unwrap().outcome;
        if outcome.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let outcome = outcome.expect("the voice edit finishes");
    // 실수로 찍어도 내용이 나오지 않는다.
    let ops = vec![EditOpKind::Edit, EditOpKind::Append];
    let last = sync(3, VOICED, ops.clone(), false, 1);
    tracing::info!(?outcome, ?last, view = ?dictation.preview_view(), "preview types in a log line");
    dictation.preview_sync(last).unwrap();

    // 말로 시켜서 고친다: 한 번은 실패해 알아들은 말이 알림에 있고, 같은 말로 다시 해서 글이 바뀐다.
    *WORDS.lock().unwrap() = INSTRUCTION;
    REFUSE.store(true, Ordering::SeqCst);
    dictation.preview_voice_start(EditPurpose::All).unwrap();
    dictation
        .preview_sync(sync(4, VOICED, ops.clone(), true, 1))
        .unwrap();
    dictation.preview_voice_stop();
    let failed = || {
        let note = dictation.preview_view().unwrap().note;
        matches!(note, Some(PreviewNote::VoiceFailed { .. }))
    };
    until(failed).await;
    let view = dictation.preview_view().unwrap();
    assert_eq!(view.text, VOICED);
    tracing::info!(?view.note, "a failed edit in a log line");
    REFUSE.store(false, Ordering::SeqCst);
    dictation.preview_voice_retry(EditPurpose::All).unwrap();
    dictation
        .preview_sync(sync(5, VOICED, ops.clone(), true, 1))
        .unwrap();
    until(|| dictation.preview_view().unwrap().busy.is_none()).await;
    assert_eq!(dictation.preview_view().unwrap().text, REWRITTEN);
    let ops = [ops, vec![EditOpKind::EditAll]].concat();
    let last = sync(6, REWRITTEN, ops, false, 2);
    dictation.preview_submit(last, false, None).unwrap();
    let done = processing.await.unwrap();
    assert_eq!(done.status, talkloft_store::UtteranceStatus::Inserted);
    // 고친 결과는 수정 로그에 남았다(그 로그 줄은 블로킹 스레드에서 난다 — 아래 `correction saved`).
    let corrected = store.lock().unwrap().latest_correction(&done.id).unwrap();
    assert_eq!(corrected.unwrap().corrected_text.expose(), REWRITTEN);
    drop(dictation);
    // 쓰는 스레드를 닫아 남은 줄을 파일에 흘린다. 전역 구독자는 프로세스 끝까지 남는다.
    drop(logging);

    let (mut content, mut general) = (String::new(), String::new());
    for entry in fs::read_dir(logs.path()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = fs::read_to_string(&path).unwrap();
        if name.starts_with("content-") {
            content.push_str(&text);
        } else if name.starts_with("app-") {
            general.push_str(&text);
        }
    }
    for label in ["\"stt\"", "\"replaced\"", "\"llm_raw\"", "\"final\""] {
        assert!(content.contains(label), "{label} missing: {content}");
    }
    assert!(content.contains(CANARY), "{content}");
    // 정리 결과가 입력됐다(LLM 단계를 지났다).
    assert!(content.contains(CLEANED), "{content}");
    assert!(general.contains("llm chain finished"), "{general}");
    // 일반 로그는 이 발화를 처음부터 끝까지 적었다(비어 있으면 아래 단언이 아무것도 보지 않는다).
    assert!(general.contains("dictation started"), "{general}");
    assert!(general.contains("dictation finished"), "{general}");
    assert!(general.contains("preview closed"), "{general}");
    assert!(general.contains("voice edit retried"), "{general}");
    // 블로킹 스레드의 줄도 잡혔다(범위 구독자였을 때는 빠졌다).
    assert!(general.contains("correction saved"), "{general}");
    assert!(
        !general.contains("카나리아"),
        "text leaked into the general log: {general}"
    );
    // 지시는 일반 로그, 내용 로그, 기록 DB(WAL 까지) 어디에도 없다. DB에 고친 글은 있다 — 찾는 방법이 맞다.
    let mut db = Vec::new();
    for entry in fs::read_dir(data.path()).unwrap() {
        db.extend(fs::read(entry.unwrap().path()).unwrap());
    }
    let holds = |bytes: &[u8], text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(holds(&db, REWRITTEN));
    for (place, bytes) in [
        ("general log", general.as_bytes()),
        ("content log", content.as_bytes()),
        ("history", &db),
    ] {
        assert!(
            !holds(bytes, "비밀지시"),
            "the instruction is in the {place}"
        );
    }
}
