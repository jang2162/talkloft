//! 가짜 단축키 이벤트·STT·붙여넣기로 받아쓰기 흐름 전체를 돌린다. 마이크·키보드·클립보드는 건드리지 않는다.

use std::collections::VecDeque;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use talkloft_config::profiles::FocusChange;
use talkloft_config::{HotkeyAction, Platform};
use talkloft_core::{
    AudioChunk, AudioError, AudioSource, CancelToken, ChainEntry, ProviderError, Sensitive,
    SttCapabilities, SttChain, SttProvider, SttRequest, SttResult, TraceRecorder, async_trait,
};
use talkloft_platform::insert::{InsertPlan, plan_insert};
use talkloft_platform::{
    ClipboardOnlyReason, CommandKind, FocusError, FocusedApp, HotkeyCommand, InsertOptions,
    ReceiptStatus, WindowTitle,
};
use talkloft_runtime::Assembly;
use talkloft_runtime::secrets::MemorySecretStore;
use talkloft_runtime::{Secrets, settings};
use talkloft_store::{Store, UtteranceStatus};
use tokio::sync::Notify;

use super::*;
use crate::events::{EditSource, Notice, PillState, ProfilePick};
use crate::history;

// --- 가짜 마이크 ---------------------------------------------------------------------------

/// 조각을 차례로 내고, `stop` 뒤에는 `None` 으로 끝난다. `stop` 전에 조각이 떨어지면 기다린다.
struct FakeSource {
    chunks: Mutex<VecDeque<AudioChunk>>,
    stopped: AtomicBool,
    wake: Notify,
}

impl FakeSource {
    fn new(n: usize) -> Arc<Self> {
        let chunks = (0..n as u64)
            .map(|i| AudioChunk {
                pcm: Arc::from(vec![0.0_f32; 1600]),
                start_ms: i * 100,
                end_ms: i * 100 + 100,
            })
            .collect();
        Arc::new(Self {
            chunks: Mutex::new(chunks),
            stopped: AtomicBool::new(false),
            wake: Notify::new(),
        })
    }
}

#[async_trait]
impl AudioSource for FakeSource {
    fn input_device(&self) -> Option<String> {
        Some("Fake Mic".into())
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        loop {
            if let Some(chunk) = self.chunks.lock().unwrap().pop_front() {
                return Ok(Some(chunk));
            }
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(None);
            }
            let notified = self.wake.notified();
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(None);
            }
            notified.await;
        }
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.notify_waiters();
    }
}

#[derive(Default)]
struct FakeRecorder {
    sources: Mutex<Vec<Arc<FakeSource>>>,
    fail: AtomicBool,
}

impl Recorder for FakeRecorder {
    fn start(&self, _levels: LevelCallback) -> Result<Arc<dyn AudioSource>, String> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("no microphone".into());
        }
        let source = FakeSource::new(2);
        self.sources.lock().unwrap().push(Arc::clone(&source));
        Ok(source)
    }
}

impl FakeRecorder {
    fn last(&self) -> Arc<FakeSource> {
        Arc::clone(self.sources.lock().unwrap().last().expect("a recording"))
    }
}

// --- 가짜 STT -----------------------------------------------------------------------------

/// 조각마다 `words` 를 차례로 돌려준다. `delay` 만큼 걸린다.
struct FakeStt {
    words: Mutex<VecDeque<String>>,
    delay: Duration,
}

#[async_trait]
impl SttProvider for FakeStt {
    fn id(&self) -> &str {
        "local"
    }

    fn capabilities(&self) -> SttCapabilities {
        SttCapabilities::default()
    }

    async fn transcribe(
        &self,
        _req: SttRequest,
        cancel: CancelToken,
    ) -> Result<SttResult, ProviderError> {
        tokio::select! {
            _ = cancel.cancelled() => return Err(ProviderError::Cancelled),
            _ = tokio::time::sleep(self.delay) => {}
        }
        let text = self.words.lock().unwrap().pop_front().unwrap_or_default();
        Ok(SttResult {
            text: Sensitive::new(text),
            language: Some("ko".into()),
            elapsed: self.delay,
            model: "fake-model".into(),
            revision: None,
            quant: None,
            sha256_prefix: None,
            device: None,
        })
    }
}

struct FakeSttSource {
    words: Vec<&'static str>,
    delay: Duration,
    ready: AtomicBool,
    asked: Mutex<Vec<String>>,
}

impl FakeSttSource {
    fn new(words: &[&'static str]) -> Self {
        Self {
            words: words.to_vec(),
            delay: Duration::from_millis(5),
            ready: AtomicBool::new(true),
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl SttSource for FakeSttSource {
    fn chain(&self, provider: &str) -> Result<Arc<SttChain>, String> {
        self.asked.lock().unwrap().push(provider.to_owned());
        if !self.ready.load(Ordering::SeqCst) {
            return Err("model not downloaded".into());
        }
        let stt = Arc::new(FakeStt {
            words: Mutex::new(self.words.iter().map(|w| (*w).to_owned()).collect()),
            delay: self.delay,
        });
        Ok(Arc::new(SttChain::new(vec![ChainEntry::new(
            stt as Arc<dyn SttProvider>,
            None,
        )])))
    }
}

// --- 가짜 포커스·붙여넣기 ------------------------------------------------------------------

/// 붙여넣을지는 platform 의 판단(`plan_insert`)을 그대로 쓴다. 실제 클립보드·키 입력만 기록으로 바꾼다.
struct FakeOutput {
    /// `focused_app` 이 차례로 돌려줄 값. 마지막 값은 계속 쓴다.
    focus: Mutex<VecDeque<Result<FocusedApp, FocusError>>>,
    receipt: Mutex<ReceiptStatus>,
    pasted: Mutex<Vec<(String, InsertOptions)>>,
    clipboard: Mutex<Vec<String>>,
    /// 입력을 시작한 뒤(실제로는 앞 붙여넣기 거래를 기다리는 동안) 한 번 돈다.
    while_waiting: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl FakeOutput {
    fn new(focus: Vec<FocusedApp>) -> Self {
        Self {
            focus: Mutex::new(focus.into_iter().map(Ok).collect()),
            receipt: Mutex::new(ReceiptStatus::Received),
            pasted: Mutex::new(Vec::new()),
            clipboard: Mutex::new(Vec::new()),
            while_waiting: Mutex::new(None),
        }
    }

    fn pasted_texts(&self) -> Vec<String> {
        self.pasted
            .lock()
            .unwrap()
            .iter()
            .map(|(t, _)| t.clone())
            .collect()
    }
}

struct FixedReceipt(ReceiptStatus);

impl PendingReceipt for FixedReceipt {
    fn wait(self: Box<Self>) -> ReceiptStatus {
        self.0
    }
}

impl Output for FakeOutput {
    fn focused_app(&self) -> Result<FocusedApp, FocusError> {
        let mut focus = self.focus.lock().unwrap();
        if focus.len() > 1 {
            focus.pop_front().unwrap()
        } else {
            focus
                .front()
                .cloned()
                .unwrap_or(Err(FocusError::NoForegroundApp))
        }
    }

    /// platform `TextInserter` 처럼 기다린 뒤 클립보드를 건드리기 전에 취소를 다시 본다.
    fn insert(
        &self,
        text: &str,
        started_in: &FocusedApp,
        options: &InsertOptions,
        cancel: CancelToken,
    ) -> Delivery {
        if let Some(waiting) = self.while_waiting.lock().unwrap().take() {
            waiting();
        }
        if cancel.is_cancelled() {
            return Delivery::Cancelled;
        }
        let now = self.focused_app();
        match plan_insert(started_in, now.as_ref(), options.on_focus_change, true) {
            InsertPlan::Paste => {
                self.pasted
                    .lock()
                    .unwrap()
                    .push((text.to_owned(), *options));
                Delivery::Pasted(Box::new(FixedReceipt(*self.receipt.lock().unwrap())))
            }
            InsertPlan::ClipboardOnly(reason) => {
                self.clipboard.lock().unwrap().push(text.to_owned());
                Delivery::ClipboardOnly(reason)
            }
        }
    }
}

#[derive(Default)]
struct FakeHotkeys {
    busy: Mutex<Vec<bool>>,
    ended: AtomicUsize,
}

impl HotkeyControl for FakeHotkeys {
    fn set_busy(&self, busy: bool) {
        self.busy.lock().unwrap().push(busy);
    }

    fn recording_ended(&self) {
        self.ended.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeUi {
    pills: Mutex<Vec<PillState>>,
    finished: Mutex<Vec<DictationFinished>>,
    editors: Mutex<Vec<(UtteranceId, EditSource)>>,
}

impl UiEvents for FakeUi {
    fn pill(&self, state: PillState) {
        self.pills.lock().unwrap().push(state);
    }

    fn levels(&self, _levels: Vec<f32>) {}

    fn finished(&self, finished: DictationFinished) {
        self.finished.lock().unwrap().push(finished);
    }

    fn open_editor(&self, id: UtteranceId, source: EditSource) {
        self.editors.lock().unwrap().push((id, source));
    }
}

// --- 조립 ---------------------------------------------------------------------------------

fn slack() -> FocusedApp {
    app("com.tinyspeck.slackmacgap", 101)
}

fn mail() -> FocusedApp {
    app("com.apple.mail", 202)
}

fn app(id: &str, pid: u32) -> FocusedApp {
    FocusedApp {
        app_id: Some(id.into()),
        window_title: Some(WindowTitle::new("general")),
        pid: Some(pid),
        window: None,
        input_blocked: false,
    }
}

struct Rig {
    dictation: Arc<Dictation>,
    recorder: Arc<FakeRecorder>,
    stt: Arc<FakeSttSource>,
    output: Arc<FakeOutput>,
    hotkeys: Arc<FakeHotkeys>,
    ui: Arc<FakeUi>,
    store: Arc<Mutex<Store>>,
    _dir: tempfile::TempDir,
}

const DICTIONARY: &str = "version: 1\nreplacements:\n  - { match: 깃헙, to: GitHub }\n";

fn rig(stt: FakeSttSource, output: FakeOutput) -> Rig {
    rig_with(stt, output, |_| {})
}

/// 기본 설정 파일(설계 예시 프로필 세 개)에 사전 하나를 더한 설정 폴더로 조립한다. `edit` 로 파일을 더 고친다.
fn rig_with(stt: FakeSttSource, output: FakeOutput, edit: impl FnOnce(&std::path::Path)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    talkloft_config::create_default_files(dir.path(), Platform::MacOs).unwrap();
    fs::write(dir.path().join("dictionary.yaml"), DICTIONARY).unwrap();
    edit(dir.path());
    let config = settings::load_config(dir.path(), Platform::MacOs)
        .unwrap()
        .set;
    let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
    let assembly = Arc::new(Assembly::build(config, &secrets).unwrap());
    let store = Store::open_in_memory().unwrap();
    let device = store.register_device("test").unwrap();
    let store = Arc::new(Mutex::new(store));
    let recorder = Arc::new(FakeRecorder::default());
    let stt = Arc::new(stt);
    let output = Arc::new(output);
    let hotkeys = Arc::new(FakeHotkeys::default());
    let ui = Arc::new(FakeUi::default());
    let dictation = Dictation::new(
        Context {
            platform: Platform::MacOs,
            assembly: Arc::new(move || Arc::clone(&assembly)),
            store: Arc::clone(&store),
            device_id: device.id,
            traces: TraceRecorder::new(Arc::clone(&store), device.id),
            content: None,
        },
        Ports {
            recorder: recorder.clone(),
            stt: stt.clone(),
            output: output.clone(),
            hotkeys: hotkeys.clone(),
            ui: ui.clone(),
        },
    );
    Rig {
        dictation,
        recorder,
        stt,
        output,
        hotkeys,
        ui,
        store,
        _dir: dir,
    }
}

fn command(action: HotkeyAction, kind: CommandKind) -> HotkeyCommand {
    HotkeyCommand {
        action,
        kind,
        at: std::time::Instant::now(),
    }
}

fn record(kind: CommandKind) -> HotkeyCommand {
    command(HotkeyAction::Record, kind)
}

impl Rig {
    /// 녹음 단축키를 누르고 떼서 발화 하나를 끝까지 처리한다.
    async fn dictate(&self) -> Processed {
        assert!(self.dictation.handle(&record(CommandKind::Start)).is_none());
        assert!(
            self.dictation.is_recording(),
            "recording should have started"
        );
        self.dictation
            .handle(&record(CommandKind::Stop))
            .expect("stop starts processing")
            .await
            .unwrap()
    }

    fn row(&self, id: &UtteranceId) -> talkloft_store::Utterance {
        self.store
            .lock()
            .unwrap()
            .get_utterance(id)
            .unwrap()
            .unwrap()
    }
}

fn final_text(row: &talkloft_store::Utterance) -> Option<String> {
    row.fields
        .final_text
        .as_ref()
        .map(|t| t.expose().to_owned())
}

// --- 시험 ---------------------------------------------------------------------------------

#[tokio::test]
async fn recording_is_transcribed_replaced_and_pasted_into_the_starting_app() {
    let rig = rig(
        FakeSttSource::new(&["깃헙에", "올렸어"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::Inserted);
    assert_eq!(rig.output.pasted_texts(), vec!["GitHub에 올렸어"]);
    assert!(rig.output.clipboard.lock().unwrap().is_empty());

    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Inserted);
    assert_eq!(final_text(&row).as_deref(), Some("GitHub에 올렸어"));
    assert_eq!(
        row.fields.raw_text.as_ref().map(|t| t.expose()),
        Some("깃헙에 올렸어")
    );
    assert_eq!(
        row.fields.app_id.as_deref(),
        Some("com.tinyspeck.slackmacgap")
    );
    // Slack 은 설계 예시의 `messenger` 프로필 match 에 든다.
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    assert_eq!(row.fields.input_device.as_deref(), Some("Fake Mic"));
    assert!(row.fields.latency_ms.is_some());
    // 1단계는 LLM 을 부르지 않는다.
    assert_eq!(row.fields.llm_provider, None);

    assert_eq!(*rig.hotkeys.busy.lock().unwrap(), vec![true, false]);
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(&pills[..], [PillState::Recording { profile: Some(p), .. }, PillState::Processing { .. }, PillState::Hidden] if p.id == "messenger" && p.source == ProfilePick::AppMatch),
        "{pills:?}"
    );
    let finished = rig.ui.finished.lock().unwrap().clone();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].utterance_id, done.id.to_string());
    assert_eq!(finished[0].status, "inserted");
}

#[tokio::test]
async fn focus_change_leaves_the_text_on_the_clipboard_only() {
    // 녹음 시작 때 Slack, 붙여넣기 직전에 메일이 앞에 있다.
    let rig = rig(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), mail()]),
    );
    let done = rig.dictate().await;

    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
    assert_eq!(*rig.output.clipboard.lock().unwrap(), vec!["보낼게"]);
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::ClipboardOnly);
    // 클립보드에 남겼으면 결과는 기록에 있다(paste_last 로 다시 쓸 수 있게).
    assert_eq!(final_text(&row).as_deref(), Some("보낼게"));
    // 프로필은 녹음을 시작할 때의 앱으로 정한다.
    assert_eq!(row.fields.profile_id.as_deref(), Some("messenger"));
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert_eq!(
        pills.last(),
        Some(&PillState::Notice {
            notice: Notice::ClipboardOnly {
                reason: ClipboardReason::FocusChanged
            }
        })
    );
}

#[tokio::test]
async fn profile_with_on_focus_change_paste_pastes_into_the_new_app() {
    let rig = rig_with(
        FakeSttSource::new(&["보낼게"]),
        FakeOutput::new(vec![slack(), mail()]),
        |dir| {
            let path = dir.join("profiles.yaml");
            let text = fs::read_to_string(&path).unwrap().replace(
                "    llm: { style: casual }",
                "    llm: { style: casual }\n    output: { on_focus_change: paste }",
            );
            fs::write(&path, text).unwrap();
        },
    );
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::Inserted);
    let pasted = rig.output.pasted.lock().unwrap().clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].1.on_focus_change, FocusChange::Paste);
}

#[tokio::test]
async fn paste_without_receipt_is_recorded_as_unconfirmed() {
    let output = FakeOutput::new(vec![slack(), slack()]);
    *output.receipt.lock().unwrap() = ReceiptStatus::NotReceived;
    let rig = rig(FakeSttSource::new(&["안녕"]), output);
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::InsertUnconfirmed);
    assert_eq!(
        rig.row(&done.id).fields.status,
        UtteranceStatus::InsertUnconfirmed
    );
}

#[tokio::test]
async fn releasing_the_key_stops_the_microphone_before_processing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let source = rig.recorder.last();
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    // 처리 작업이 돌기 전에 이미 멈췄다 — 키를 뗀 뒤의 소리는 녹음에 들어가지 않는다.
    assert!(source.stopped.load(Ordering::SeqCst));
    assert!(!rig.dictation.is_recording());
    processing.await.unwrap();
}

#[tokio::test]
async fn cancel_while_recording_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig
        .dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    assert!(processing.is_none());
    assert!(!rig.dictation.is_recording());
    // 라우터는 녹음 단축키가 아직 눌린 상태라고 알고 있으니 되돌린다.
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);

    // 취소한 발화도 기록에 남는다(storage.md 「utterance」).
    let finished = wait_finished(&rig, 1).await;
    assert_eq!(finished[0].status, "cancelled");
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    let id = finished[0].utterance_id.parse().unwrap();
    let row = rig.row(&id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row), None);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Hidden)
    );
    assert_eq!(rig.hotkeys.busy.lock().unwrap().last(), Some(&false));
}

#[tokio::test]
async fn cancel_while_processing_inputs_nothing() {
    let mut stt = FakeSttSource::new(&["안녕", "하세요"]);
    stt.delay = Duration::from_millis(300);
    let rig = rig(stt, FakeOutput::new(vec![slack(), slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    let processing = rig.dictation.handle(&record(CommandKind::Stop)).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    let done = processing.await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
}

/// 전사가 끝나 입력하러 갔는데 앞 발화의 붙여넣기 거래가 아직 끝나지 않아 기다리는 중에 취소했다.
/// 흐름은 세션 취소 신호를 입력 쪽에 넘겨, 기다림이 끝난 뒤에도 입력하지 않게 한다.
#[tokio::test]
async fn cancel_while_waiting_to_insert_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let dictation = Arc::clone(&rig.dictation);
    *rig.output.while_waiting.lock().unwrap() = Some(Box::new(move || {
        dictation.handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    }));
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::Cancelled);
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    let row = rig.row(&done.id);
    assert_eq!(row.fields.status, UtteranceStatus::Cancelled);
    assert_eq!(final_text(&row), None);
    assert_eq!(row.fields.latency_ms, None);
}

/// 처리 작업이 늦게 돌아도 키를 뗀 시각은 단축키 스레드가 받은 순간이다(LLM 예산과 `latency_ms` 의 기준).
#[tokio::test]
async fn latency_is_measured_from_the_moment_the_key_was_released() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    let mut stop = record(CommandKind::Stop);
    stop.at -= Duration::from_secs(3);
    let done = rig.dictation.handle(&stop).unwrap().await.unwrap();
    assert_eq!(done.status, UtteranceStatus::Inserted);
    let latency = rig.row(&done.id).fields.latency_ms.unwrap();
    assert!(latency >= 3000, "latency_ms {latency}");
    let tail = rig.row(&done.id).fields.stt_tail_ms.unwrap();
    assert!(tail >= 3000, "stt_tail_ms {tail}");
}

#[tokio::test]
async fn missing_model_does_not_start_recording() {
    let stt = FakeSttSource::new(&[]);
    stt.ready.store(false, Ordering::SeqCst);
    let rig = rig(stt, FakeOutput::new(vec![slack()]));
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert!(
        rig.recorder.sources.lock().unwrap().is_empty(),
        "mic must stay closed"
    );
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);
    assert!(rig.hotkeys.busy.lock().unwrap().is_empty());
    assert!(matches!(
        rig.ui.pills.lock().unwrap().last(),
        Some(PillState::Notice {
            notice: Notice::NotReady { .. }
        })
    ));
}

#[tokio::test]
async fn microphone_failure_does_not_leave_the_shortcut_stuck() {
    let rig = rig(FakeSttSource::new(&["x"]), FakeOutput::new(vec![slack()]));
    rig.recorder.fail.store(true, Ordering::SeqCst);
    rig.dictation.handle(&record(CommandKind::Start));
    assert!(!rig.dictation.is_recording());
    assert_eq!(rig.hotkeys.ended.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn dedicated_profile_hotkey_overrides_the_app_match() {
    let rig = rig(
        FakeSttSource::new(&["커밋해"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&command(
        HotkeyAction::Profile("ai_coding".into()),
        CommandKind::Start,
    ));
    let done = rig
        .dictation
        .handle(&command(
            HotkeyAction::Profile("ai_coding".into()),
            CommandKind::Stop,
        ))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(
        rig.row(&done.id).fields.profile_id.as_deref(),
        Some("ai_coding")
    );
    // 프로필의 `stt.provider`(설계 예시: local)로 체인을 받는다.
    assert_eq!(*rig.stt.asked.lock().unwrap(), vec!["local"]);
    let pills = rig.ui.pills.lock().unwrap().clone();
    assert!(
        matches!(&pills[0], PillState::Recording { profile: Some(p), .. } if p.source == ProfilePick::Hotkey && p.name == "AI 코딩 도구"),
        "{pills:?}"
    );
}

#[tokio::test]
async fn second_press_while_recording_is_ignored() {
    let rig = rig(
        FakeSttSource::new(&["a"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation.handle(&record(CommandKind::Start));
    assert_eq!(rig.recorder.sources.lock().unwrap().len(), 1);
    rig.dictation
        .handle(&record(CommandKind::Stop))
        .unwrap()
        .await
        .unwrap();
}

#[tokio::test]
async fn fix_last_opens_the_latest_result_and_the_edit_is_saved() {
    let rig = rig(
        FakeSttSource::new(&["첫번째", "두번째"]),
        FakeOutput::new(vec![slack()]),
    );
    let first = rig.dictate().await;
    let second = rig.dictate().await;
    // 그 뒤 취소한 발화는 「마지막 결과」가 아니다.
    rig.dictation.handle(&record(CommandKind::Start));
    rig.dictation
        .handle(&command(HotkeyAction::Cancel, CommandKind::Trigger));
    wait_finished(&rig, 3).await;

    rig.dictation
        .handle(&command(HotkeyAction::FixLast, CommandKind::Trigger));
    assert_eq!(
        *rig.ui.editors.lock().unwrap(),
        vec![(second.id, EditSource::FixLast)]
    );
    assert_ne!(first.id, second.id);

    let (store, device) = (Arc::clone(&rig.store), rig.dictation.ctx.device_id);
    history::with_store(&store, |s| {
        history::save_correction(
            s,
            device,
            &second.id.to_string(),
            "두 번째",
            EditSource::FixLast,
        )
    })
    .unwrap();
    let correction = rig
        .store
        .lock()
        .unwrap()
        .latest_correction(&second.id)
        .unwrap()
        .unwrap();
    assert_eq!(correction.corrected_text.expose(), "두 번째");
    assert_eq!(correction.source, talkloft_store::CorrectionSource::FixLast);

    // paste_last 는 고친 결과를 지금 앞에 있는 앱에 붙여넣는다.
    let pasted = rig
        .dictation
        .handle(&command(HotkeyAction::PasteLast, CommandKind::Trigger))
        .unwrap()
        .await
        .unwrap();
    assert_eq!(pasted.id, second.id);
    assert_eq!(
        rig.output.pasted_texts().last().map(String::as_str),
        Some("두 번째")
    );
}

#[tokio::test]
async fn fix_last_without_history_tells_the_user() {
    let rig = rig(FakeSttSource::new(&[]), FakeOutput::new(vec![slack()]));
    assert_eq!(rig.dictation.fix_last(), None);
    assert!(rig.ui.editors.lock().unwrap().is_empty());
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NoHistory
        })
    );
}

#[tokio::test]
async fn silence_inputs_nothing() {
    let rig = rig(
        FakeSttSource::new(&["", " "]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;
    assert!(rig.output.pasted_texts().is_empty());
    assert!(rig.output.clipboard.lock().unwrap().is_empty());
    assert_eq!(final_text(&rig.row(&done.id)), None);
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::NothingHeard
        })
    );
}

#[tokio::test]
async fn unknown_focus_at_start_is_never_pasted() {
    // 시작할 때 포커스 앱을 읽지 못했으면 어디에 붙여넣을지 모른다 — 클립보드에만(D-11).
    let output = FakeOutput {
        focus: Mutex::new(VecDeque::from([
            Err(FocusError::NoForegroundApp),
            Ok(slack()),
        ])),
        ..FakeOutput::new(vec![])
    };
    let rig = rig(FakeSttSource::new(&["안녕"]), output);
    let done = rig.dictate().await;
    assert_eq!(done.status, UtteranceStatus::ClipboardOnly);
    assert!(rig.output.pasted_texts().is_empty());
}

#[tokio::test]
async fn window_title_never_reaches_the_record() {
    let rig = rig(
        FakeSttSource::new(&["안녕"]),
        FakeOutput::new(vec![slack(), slack()]),
    );
    let done = rig.dictate().await;
    let row = rig.row(&done.id);
    let debug = format!("{row:?}");
    assert!(!debug.contains("general"), "{debug}");
}

#[tokio::test]
async fn retry_last_is_reported_as_unsupported() {
    let rig = rig(FakeSttSource::new(&[]), FakeOutput::new(vec![slack()]));
    assert!(
        rig.dictation
            .handle(&command(HotkeyAction::RetryLast, CommandKind::Trigger))
            .is_none()
    );
    assert_eq!(
        rig.ui.pills.lock().unwrap().last(),
        Some(&PillState::Notice {
            notice: Notice::Unsupported {
                action: "retry_last".into()
            }
        })
    );
}

/// 취소처럼 작업을 돌려주지 않는 명령의 처리가 끝나기를 기다린다.
async fn wait_finished(rig: &Rig, n: usize) -> Vec<DictationFinished> {
    for _ in 0..500 {
        let finished = rig.ui.finished.lock().unwrap().clone();
        if finished.len() >= n {
            return finished;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("dictation did not finish");
}

#[test]
fn clipboard_reasons_map_one_to_one() {
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::FocusChanged),
        ClipboardReason::FocusChanged
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::AccessibilityDenied),
        ClipboardReason::AccessibilityDenied
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::InputBlocked),
        ClipboardReason::InputBlocked
    );
    assert_eq!(
        clipboard_reason(&ClipboardOnlyReason::FocusUnknown(FocusError::Unsupported)),
        ClipboardReason::FocusUnknown
    );
}
