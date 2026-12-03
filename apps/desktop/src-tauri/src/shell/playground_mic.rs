//! 플레이그라운드의 녹음(D-69, playground.md 「입력과 다시 돌리기」). 화면의 「녹음해서 돌리기」로만 녹음한다.
//!
//! 받아쓰기 흐름(`dictation`)은 타지 않는다 — 알약·미리보기 패널·붙여넣기·클립보드·기록 DB·`retry_last`·최근 오디오
//! 보관에 닿지 않는다. 쓰는 것은 받아쓰기와 같은 마이크 열기(`Runtime::open_capture`, 같은 장치 설정)와
//! `RecordingSource` 뿐이고, 녹음 전체 PCM 은 메모리에만 둔다(구현 안내 규칙 4). 조각 나누기는 돌릴 때 변형마다 한다.
//!
//! 받아쓰기가 이긴다: 받아쓰기 녹음의 시작([`begin_dictation`])이 이 자리의 잠금 아래에서 도는 플레이그라운드 녹음을
//! 멈춰 버리고, 받아쓰기 녹음이 마이크를 쥔 동안 보유([`MicHold`])를 든다. [`PlaygroundMic::start`] 는 같은 잠금 아래에서
//! 보유가 있으면 시작하지 않는다. 그래서 어느 순서로 겹쳐도 둘 중 하나다: 플레이그라운드 녹음이 먼저면 받아쓰기가 그것을
//! 버리고, 받아쓰기가 먼저면 플레이그라운드 녹음이 거부된다.
//!
//! 음량 확인과는 나중에 연 쪽이 이긴다: 플레이그라운드 녹음 시작은 음량 확인을 닫고(`playground_record_start`), 음량
//! 확인을 열면 도는 플레이그라운드 녹음을 멈춰 버린다([`PlaygroundMic::level_preview_started`]).
//!
//! 녹음은 [`LIMIT`] 에서 저절로 멈춘다(그때까지로 돌린다). 새로 녹음하거나 버리면(화면을 떠남·설정 창을 닫음) 앞 녹음은
//! 없어진다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use talkloft_core::{AudioChunk, AudioError, AudioSource, async_trait};

use crate::dictation::{NotStarted, Recording};

/// 녹음 길이 상한(playground.md 「입력과 다시 돌리기」, 근거는 판단 기록 `docs/superpowers/reports/2026-11-26-playground-record-c.md`
/// 「구현 중에 코디네이터가 정한 것」). 플레이그라운드는 짧은 발화로 칸을 바꿔 보는 곳이고 오디오를 메모리에만 둔다
/// (16 kHz f32 라 5분에 약 19 MB).
pub const LIMIT: Duration = Duration::from_secs(5 * 60);

const SAMPLES_PER_SECOND: u128 = 16_000;

/// 녹음이 화면이 멈추기 전에 끝났다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicEnd {
    /// 받아쓰기 녹음이 시작돼 멈추고 버렸다.
    TakenOver,
    /// 상한에서 저절로 멈췄다. 녹음은 남는다(`stop` 이 그것을 준다).
    Limit,
    /// 음량 확인이 마이크를 열어 멈추고 버렸다(나중에 연 쪽이 이긴다).
    LevelPreview,
}

/// 끝난 녹음 하나. 메모리에만 있다.
#[derive(Clone)]
pub struct Recorded {
    pub id: u64,
    pub pcm: Arc<[f32]>,
    /// 상한에서 잘렸다.
    pub capped: bool,
}

impl Recorded {
    pub fn audio_ms(&self) -> u64 {
        self.pcm.len() as u64 * 1000 / SAMPLES_PER_SECOND as u64
    }
}

impl std::fmt::Debug for Recorded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorded")
            .field("id", &self.id)
            .field("samples", &self.pcm.len())
            .field("capped", &self.capped)
            .finish()
    }
}

#[derive(Debug)]
pub enum StartRefused {
    /// 받아쓰기 녹음이 마이크를 쥐고 있다.
    DictationBusy,
    /// 마이크를 열지 못했다(권한·장치).
    NotStarted(NotStarted),
}

/// 그 녹음이 없다: 받아쓰기가 이겨 버렸거나, 버렸거나, 새 녹음이 시작됐거나, 녹음기 정지가 실패했다.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone;

type Notify = Box<dyn Fn(u64, MicEnd) + Send + Sync>;

pub struct PlaygroundMic {
    state: Mutex<State>,
    limit: Duration,
    /// 화면에 알린다(이벤트). 잠금 밖에서 부른다.
    notify: Notify,
}

#[derive(Default)]
struct State {
    next: u64,
    /// 녹음을 시작하거나 버릴 때마다 오른다. 멈추는 동안(잠금 밖) 버려졌는지를 이것으로 안다.
    epoch: u64,
    active: Option<(u64, Arc<dyn Recording>)>,
    last: Option<Recorded>,
    /// 마이크를 쥔 받아쓰기 녹음 수.
    dictations: usize,
}

impl PlaygroundMic {
    pub fn new(limit: Duration, notify: impl Fn(u64, MicEnd) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::default(),
            limit,
            notify: Box::new(notify),
        })
    }

    /// 녹음을 시작한다. 앞 녹음(도는 것·끝난 것)은 버린다. `open` 은 마이크를 열어 녹음 하나를 시작한다 — 잠금 안에서
    /// 부르므로 그사이 시작한 받아쓰기는 이 녹음이 들어온 뒤에 그것을 버린다.
    pub fn start(
        self: &Arc<Self>,
        open: impl FnOnce() -> Result<Arc<dyn Recording>, NotStarted>,
    ) -> Result<u64, StartRefused> {
        let mut state = self.lock();
        if state.dictations > 0 {
            return Err(StartRefused::DictationBusy);
        }
        if let Some((_, previous)) = state.active.take() {
            previous.stop();
        }
        state.last = None;
        state.epoch += 1;
        let source = open().map_err(StartRefused::NotStarted)?;
        state.next += 1;
        let id = state.next;
        state.active = Some((id, source));
        drop(state);
        let mic = Arc::downgrade(self);
        let limit = self.limit;
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            expire(&mic, id);
        });
        Ok(id)
    }

    /// 녹음을 멈추고 녹음 전체를 준다. 이미 멈춘 녹음(상한)이면 남은 것을 준다.
    pub fn stop(&self, id: u64) -> Result<Recorded, Gone> {
        self.stop_inner(id, false).map(|(recorded, _)| recorded)
    }

    /// `by_limit` 이면 상한에서 멈춘 것이다 — 샘플 수와 상관없이 `capped` 다(스트림 시작이 늦으면 5분에 샘플이 조금
    /// 모자란다). 둘째 값은 이 부름이 도는 녹음을 멈췄는가다(아니면 이미 멈춘 녹음을 준 것).
    fn stop_inner(&self, id: u64, by_limit: bool) -> Result<(Recorded, bool), Gone> {
        let mut state = self.lock();
        let source = match state.active.take() {
            Some((active, source)) if active == id => source,
            other => {
                state.active = other;
                let last = state.last.clone().filter(|r| r.id == id).ok_or(Gone)?;
                return Ok((last, false));
            }
        };
        let epoch = state.epoch;
        drop(state);
        // 녹음기가 남은 소리를 비우는 동안(정상 수 ms) 잠금을 쥐지 않는다.
        let pcm = source.stop_and_take().ok_or(Gone)?;
        let max = (self.limit.as_millis() * SAMPLES_PER_SECOND / 1000) as usize;
        let capped = by_limit || pcm.len() >= max;
        let pcm: Arc<[f32]> = if pcm.len() > max {
            pcm[..max].into()
        } else {
            pcm
        };
        let recorded = Recorded { id, pcm, capped };
        let mut state = self.lock();
        // 멈추는 사이 새 녹음이 시작됐거나 버렸으면 남기지 않는다.
        if state.epoch != epoch {
            return Err(Gone);
        }
        state.last = Some(recorded.clone());
        Ok((recorded, true))
    }

    /// 돌릴 녹음. 그 녹음이 끝나 남아 있을 때만.
    pub fn audio(&self, id: u64) -> Option<Arc<[f32]>> {
        self.lock()
            .last
            .as_ref()
            .filter(|r| r.id == id)
            .map(|r| Arc::clone(&r.pcm))
    }

    /// 도는 녹음과 끝난 녹음을 버린다(화면을 떠남·설정 창을 닫음).
    /// 플레이그라운드 녹음 중이다(업데이트 재시작을 묻지 않는 동안에 든다).
    pub fn is_recording(&self) -> bool {
        self.lock().active.is_some()
    }

    pub fn discard(&self) {
        let mut state = self.lock();
        let active = state.active.take();
        state.last = None;
        state.epoch += 1;
        drop(state);
        if let Some((_, source)) = active {
            source.stop();
        }
    }

    /// 음량 확인이 마이크를 연다(`start_level_preview`): 도는 플레이그라운드 녹음을 멈춰 버리고 화면에 알린다. 끝난
    /// 녹음은 마이크를 쓰지 않으므로 남긴다.
    pub fn level_preview_started(&self) {
        let mut state = self.lock();
        let taken = state.active.take();
        if taken.is_some() {
            state.epoch += 1;
        }
        drop(state);
        if let Some((id, source)) = taken {
            source.stop();
            tracing::info!("level preview opened; playground recording discarded");
            (self.notify)(id, MicEnd::LevelPreview);
        }
    }

    /// 받아쓰기 녹음이 마이크를 열려 한다: 도는 플레이그라운드 녹음을 멈춰 버리고, 받아쓰기 녹음이 마이크를 쥔 동안 들
    /// 보유를 준다. 둘은 한 잠금 안에서 한다.
    pub fn dictation_started(self: &Arc<Self>) -> MicHold {
        let mut state = self.lock();
        state.dictations += 1;
        let taken = state.active.take();
        drop(state);
        if let Some((id, source)) = taken {
            source.stop();
            tracing::info!("dictation started; playground recording discarded");
            (self.notify)(id, MicEnd::TakenOver);
        }
        MicHold(Arc::downgrade(self))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 상한에서 저절로 멈춘다. 그사이 화면이 멈췄거나 버렸으면 아무 일도 하지 않는다 — 멈춘 것이 이 부름일 때만 알린다.
fn expire(mic: &Weak<PlaygroundMic>, id: u64) {
    let Some(mic) = mic.upgrade() else {
        return;
    };
    if let Ok((_, true)) = mic.stop_inner(id, true) {
        tracing::info!("playground recording stopped at the limit");
        (mic.notify)(id, MicEnd::Limit);
    }
}

/// 받아쓰기 녹음 하나가 마이크를 쥐고 있다. 버리면 놓는다.
pub struct MicHold(Weak<PlaygroundMic>);

impl Drop for MicHold {
    fn drop(&mut self) {
        if let Some(mic) = self.0.upgrade() {
            let mut state = mic.lock();
            state.dictations = state.dictations.saturating_sub(1);
        }
    }
}

/// 받아쓰기 녹음을 시작한다(`SystemRecorder::start`): 플레이그라운드 녹음을 먼저 버리고 보유를 든 채 `open` 으로 마이크를
/// 연다. 열지 못하면 보유를 바로 놓는다. 보유는 받아쓰기 녹음이 멈추거나 버려질 때 놓인다.
pub fn begin_dictation(
    mic: &Arc<PlaygroundMic>,
    open: impl FnOnce() -> Result<Arc<dyn Recording>, NotStarted>,
) -> Result<Arc<dyn Recording>, NotStarted> {
    let hold = mic.dictation_started();
    let inner = open()?;
    Ok(Arc::new(HeldRecording {
        inner,
        hold: Mutex::new(Some(hold)),
    }))
}

/// 보유를 든 받아쓰기 녹음. 멈추면(`stop`·`stop_and_take`) 보유를 놓는다 — 그 뒤의 처리(STT·LLM)는 마이크를 쓰지 않는다.
struct HeldRecording {
    inner: Arc<dyn Recording>,
    hold: Mutex<Option<MicHold>>,
}

impl HeldRecording {
    fn release(&self) {
        let hold = self
            .hold
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(hold);
    }
}

#[async_trait]
impl AudioSource for HeldRecording {
    fn input_device(&self) -> Option<String> {
        self.inner.input_device()
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        self.inner.next_chunk().await
    }

    fn stop(&self) {
        self.inner.stop();
        self.release();
    }
}

impl Recording for HeldRecording {
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        let pcm = self.inner.stop_and_take();
        self.release();
        pcm
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::events::NotReadyReason;

    /// 가짜 녹음: 멈추면 `pcm` 을 준다(두 번째부터는 `None`). 멈췄는지 센다. `on_stop` 은 멈추는 도중(잠금 밖)에 한 번
    /// 부른다 — 겹침을 재현한다.
    struct Fake {
        pcm: Mutex<Option<Arc<[f32]>>>,
        stopped: Arc<AtomicBool>,
        on_stop: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    fn fake(samples: usize) -> (Arc<dyn Recording>, Arc<AtomicBool>) {
        fake_with(samples, None)
    }

    fn fake_with(
        samples: usize,
        on_stop: Option<Box<dyn FnOnce() + Send>>,
    ) -> (Arc<dyn Recording>, Arc<AtomicBool>) {
        let stopped = Arc::new(AtomicBool::new(false));
        let pcm: Arc<[f32]> = vec![0.25; samples].into();
        (
            Arc::new(Fake {
                pcm: Mutex::new(Some(pcm)),
                stopped: Arc::clone(&stopped),
                on_stop: Mutex::new(on_stop),
            }),
            stopped,
        )
    }

    #[async_trait]
    impl AudioSource for Fake {
        fn input_device(&self) -> Option<String> {
            None
        }

        async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
            Ok(None)
        }

        fn stop(&self) {
            self.stop_and_take();
        }
    }

    impl Recording for Fake {
        fn stop_and_take(&self) -> Option<Arc<[f32]>> {
            self.stopped.store(true, Ordering::SeqCst);
            let hook = self.on_stop.lock().unwrap().take();
            if let Some(hook) = hook {
                hook();
            }
            self.pcm.lock().unwrap().take()
        }
    }

    type Ends = Arc<Mutex<Vec<(u64, MicEnd)>>>;

    fn mic(limit: Duration) -> (Arc<PlaygroundMic>, Ends) {
        let ends: Ends = Arc::default();
        let seen = Arc::clone(&ends);
        (
            PlaygroundMic::new(limit, move |id, end| seen.lock().unwrap().push((id, end))),
            ends,
        )
    }

    const LONG: Duration = Duration::from_secs(3600);

    #[test]
    fn a_stopped_recording_stays_in_memory_until_the_next_one() {
        let (mic, ends) = mic(LONG);
        let (source, stopped) = fake(16_000);
        let id = mic.start(|| Ok(source)).unwrap();
        assert!(mic.audio(id).is_none(), "녹음 중에는 돌릴 녹음이 없다");
        let recorded = mic.stop(id).unwrap();
        assert!(stopped.load(Ordering::SeqCst));
        assert_eq!(recorded.audio_ms(), 1000);
        assert!(!recorded.capped);
        assert_eq!(mic.audio(id).unwrap().len(), 16_000);
        // 같은 녹음으로 여러 번 돌린다.
        assert!(mic.audio(id).is_some());
        assert_eq!(
            mic.stop(id).unwrap().pcm.len(),
            16_000,
            "다시 멈춰도 같은 녹음"
        );
        // 새로 녹음하면 앞 녹음은 없어진다.
        let (next, _) = fake(8_000);
        let second = mic.start(|| Ok(next)).unwrap();
        assert!(mic.audio(id).is_none());
        assert!(mic.stop(id).is_err());
        mic.stop(second).unwrap();
        mic.discard();
        assert!(mic.audio(second).is_none(), "버리면 없다");
        assert!(ends.lock().unwrap().is_empty());
    }

    #[test]
    fn a_new_recording_stops_the_running_one() {
        let (mic, _) = mic(LONG);
        let (first, first_stopped) = fake(16_000);
        let id = mic.start(|| Ok(first)).unwrap();
        let (second, _) = fake(16_000);
        mic.start(|| Ok(second)).unwrap();
        assert!(
            first_stopped.load(Ordering::SeqCst),
            "앞 녹음의 마이크를 닫는다"
        );
        assert!(mic.stop(id).is_err());
    }

    #[test]
    fn discarding_stops_the_running_recording() {
        let (mic, _) = mic(LONG);
        let (source, stopped) = fake(16_000);
        let id = mic.start(|| Ok(source)).unwrap();
        mic.discard();
        assert!(stopped.load(Ordering::SeqCst));
        assert!(mic.stop(id).is_err());
    }

    /// 받아쓰기가 이긴다 — 플레이그라운드 녹음이 먼저인 순서: 받아쓰기 녹음 시작이 그것을 멈춰 버리고 화면에 알린다.
    #[test]
    fn dictation_discards_a_running_playground_recording() {
        let (mic, ends) = mic(LONG);
        let (source, stopped) = fake(16_000);
        let id = mic.start(|| Ok(source)).unwrap();
        let (dictation, _) = fake(1_000);
        let recording = begin_dictation(&mic, || Ok(dictation)).unwrap();
        assert!(stopped.load(Ordering::SeqCst), "마이크를 닫았다");
        assert!(mic.stop(id).is_err(), "녹음한 것은 버렸다");
        assert!(mic.audio(id).is_none());
        assert_eq!(*ends.lock().unwrap(), [(id, MicEnd::TakenOver)]);
        drop(recording);
    }

    /// 받아쓰기가 이긴다 — 받아쓰기가 먼저인 순서: 받아쓰기 녹음이 마이크를 쥔 동안 플레이그라운드 녹음은 마이크를 열지
    /// 않고 거부된다. 받아쓰기 녹음이 멈추면 다시 된다.
    #[test]
    fn a_playground_recording_is_refused_while_dictation_records() {
        let (mic, _) = mic(LONG);
        let (dictation, _) = fake(1_000);
        let recording = begin_dictation(&mic, || Ok(dictation)).unwrap();
        let opened = AtomicUsize::new(0);
        let open = || {
            opened.fetch_add(1, Ordering::SeqCst);
            Ok(fake(16_000).0)
        };
        assert!(matches!(mic.start(open), Err(StartRefused::DictationBusy)));
        assert_eq!(opened.load(Ordering::SeqCst), 0, "마이크를 열지 않았다");
        recording.stop_and_take();
        assert!(
            mic.start(|| Ok(fake(16_000).0)).is_ok(),
            "받아쓰기 녹음이 멈추면 된다"
        );
    }

    /// 받아쓰기 녹음이 마이크를 열지 못하면 보유를 바로 놓는다. 버려진 받아쓰기 녹음도 놓는다.
    #[test]
    fn the_dictation_hold_is_released_when_the_recording_fails_or_drops() {
        let (mic, _) = mic(LONG);
        let failed = begin_dictation(&mic, || {
            Err(NotStarted {
                reason: NotReadyReason::MicrophoneDenied,
                detail: "denied".into(),
            })
        });
        assert!(failed.is_err());
        assert!(mic.start(|| Ok(fake(16_000).0)).is_ok());
        mic.discard();
        let recording = begin_dictation(&mic, || Ok(fake(1_000).0)).unwrap();
        assert!(matches!(
            mic.start(|| Ok(fake(16_000).0)),
            Err(StartRefused::DictationBusy)
        ));
        drop(recording);
        assert!(mic.start(|| Ok(fake(16_000).0)).is_ok());
    }

    /// 마이크를 열지 못하면(권한 없음) 그 까닭을 돌려준다.
    #[test]
    fn a_refused_microphone_is_reported() {
        let (mic, _) = mic(LONG);
        let refused = mic.start(|| {
            Err(NotStarted {
                reason: NotReadyReason::MicrophoneDenied,
                detail: "denied".into(),
            })
        });
        assert!(matches!(
            refused,
            Err(StartRefused::NotStarted(NotStarted {
                reason: NotReadyReason::MicrophoneDenied,
                ..
            }))
        ));
    }

    /// 상한에서 저절로 멈추고 그때까지로 남긴다(상한을 넘은 샘플은 자른다). 화면에 알린다.
    #[test]
    fn a_recording_stops_itself_at_the_limit() {
        let (mic, ends) = mic(Duration::from_millis(50));
        // 상한(50 ms = 800 샘플)보다 긴 녹음.
        let (source, stopped) = fake(1_600);
        let id = mic.start(|| Ok(source)).unwrap();
        for _ in 0..200 {
            if stopped.load(Ordering::SeqCst) && !ends.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*ends.lock().unwrap(), [(id, MicEnd::Limit)]);
        let recorded = mic.stop(id).unwrap();
        assert!(recorded.capped);
        assert_eq!(recorded.pcm.len(), 800);
        assert_eq!(mic.audio(id).unwrap().len(), 800);
    }

    /// 상한에서 멈춘 녹음은 샘플이 상한보다 적어도(스트림 시작이 늦음) 상한에서 멈췄다고 남는다. 화면은 이것으로
    /// 「5분에서 멈췄어요」를 보인다.
    #[test]
    fn a_recording_stopped_at_the_limit_is_capped_even_when_short() {
        let (mic, ends) = mic(Duration::from_millis(50));
        // 상한(50 ms = 800 샘플)보다 짧은 녹음.
        let (source, _) = fake(700);
        let id = mic.start(|| Ok(source)).unwrap();
        for _ in 0..200 {
            if !ends.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*ends.lock().unwrap(), [(id, MicEnd::Limit)]);
        let recorded = mic.stop(id).unwrap();
        assert!(recorded.capped, "상한에서 멈췄다");
        assert_eq!(recorded.pcm.len(), 700);
    }

    /// 화면이 이미 끝낸 녹음은 상한 타이머가 다시 멈췄다고 알리지 않는다(같은 녹음을 두 번 돌리지 않는다).
    #[test]
    fn the_limit_does_not_report_a_recording_the_screen_already_stopped() {
        let (mic, ends) = mic(LONG);
        let (source, _) = fake(16_000);
        let id = mic.start(|| Ok(source)).unwrap();
        let recorded = mic.stop(id).unwrap();
        assert!(!recorded.capped);
        expire(&Arc::downgrade(&mic), id);
        assert!(ends.lock().unwrap().is_empty(), "알리지 않는다");
        assert!(!mic.stop(id).unwrap().capped, "끝낸 녹음은 그대로다");
    }

    /// 멈추는 도중(녹음기가 남은 소리를 비우는 사이) 버려진 녹음은 남지 않는다 — 창 닫기와 「끝내고 돌리기」가 겹칠 때.
    #[test]
    fn a_recording_discarded_while_stopping_is_not_kept() {
        let (mic, _) = mic(LONG);
        let weak = Arc::downgrade(&mic);
        let (source, _) = fake_with(
            16_000,
            Some(Box::new(move || {
                if let Some(mic) = weak.upgrade() {
                    mic.discard();
                }
            })),
        );
        let id = mic.start(|| Ok(source)).unwrap();
        assert_eq!(mic.stop(id).unwrap_err(), Gone);
        assert!(mic.audio(id).is_none(), "버린 녹음이 메모리에 남지 않는다");
    }

    /// 음량 확인과는 나중에 연 쪽이 이긴다: 음량 확인을 열면 도는 플레이그라운드 녹음을 멈춰 버리고 화면에 알린다.
    /// 끝난 녹음은 마이크를 쓰지 않으므로 남는다.
    #[test]
    fn a_level_preview_discards_a_running_playground_recording() {
        let (mic, ends) = mic(LONG);
        let (done, _) = fake(8_000);
        let first = mic.start(|| Ok(done)).unwrap();
        mic.stop(first).unwrap();
        mic.level_preview_started();
        assert!(mic.audio(first).is_some(), "끝난 녹음은 남는다");
        assert!(ends.lock().unwrap().is_empty());

        let (source, stopped) = fake(16_000);
        let id = mic.start(|| Ok(source)).unwrap();
        mic.level_preview_started();
        assert!(stopped.load(Ordering::SeqCst), "마이크를 닫았다");
        assert_eq!(mic.stop(id).unwrap_err(), Gone, "녹음한 것은 버렸다");
        assert_eq!(*ends.lock().unwrap(), [(id, MicEnd::LevelPreview)]);
    }

    /// 음량 확인을 여는 명령이 마이크를 열기 전에 플레이그라운드 녹음을 멈춘다(나중에 연 쪽이 이긴다의 연결). 이 시험은
    /// 글자를 찾으므로 연결 모양이 바뀐 것은 보지 않는다 — 행동은 `a_level_preview_discards_a_running_playground_recording`.
    #[test]
    fn the_level_preview_command_stops_the_playground_recording_first() {
        let source = include_str!("../commands.rs");
        let start = source.find("pub async fn start_level_preview").unwrap();
        let body = &source[start..start + source[start..].find("\n}\n").unwrap()];
        let taken = body
            .find("playground_mic.level_preview_started()")
            .expect("플레이그라운드 녹음을 멈춘다");
        let open = body.find("LevelPreview::start").unwrap();
        assert!(taken < open, "마이크를 열기 전에 멈춘다");
    }

    /// 받아쓰기 녹음의 실제 시작(`SystemRecorder::start`)이 마이크를 열기 전에 이 자리를 지난다(받아쓰기가 이긴다의 연결).
    /// 이 시험은 연결 순서가 바뀐 것을 보지 않는다 — 행동은 `dictation_discards_a_running_playground_recording`.
    #[test]
    fn the_system_recorder_opens_the_microphone_through_begin_dictation() {
        let source = include_str!("ports.rs");
        let start = source.find("impl Recorder for SystemRecorder").unwrap();
        let body = &source[start..start + source[start..].find("fn replay").unwrap()];
        let begin = body
            .find("begin_dictation(&self.playground_mic")
            .expect("begin_dictation 을 지난다");
        let open = body.find("open_capture").unwrap();
        assert!(begin < open, "보유를 든 뒤에 마이크를 연다");
    }
}
