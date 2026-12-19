//! 가짜 OS 로 돈다. 실제 재생·볼륨은 건드리지 않는다.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use talkloft_core::{AudioChunk, AudioError, AudioSource, async_trait};
use talkloft_platform::media::{NowPlaying, OutputLevel};

use super::*;
use crate::events::NotReadyReason;

const SPEAKER: &str = "speaker-uid";
const HEADSET: &str = "headset-uid";

/// 가짜 OS. 시험이 사용자처럼 상태를 바꾸고, 부른 것을 차례로 본다.
pub(crate) struct Fake {
    pub playing: bool,
    pub app: Option<&'static str>,
    /// 기본 출력 장치의 볼륨(`None` 이면 볼륨을 쓸 수 없는 장치).
    pub volume: Option<f32>,
    pub muted: bool,
    pub device: &'static str,
    /// 뽑혀 지금 없는 장치.
    pub unplugged: bool,
    /// 장치가 볼륨을 이 걸음으로 반올림한다.
    pub rounds_to: Option<f32>,
    /// 일시 정지 명령을 무시하는 앱.
    pub ignores_pause: bool,
    /// 명령이 상태에 나타나기까지 이만큼 더 읽어야 한다.
    pub settles_after: usize,
    pub unreadable: bool,
    pub volume_write_fails: bool,
    pending: Option<(bool, usize)>,
    /// 상태를 읽는 도중에 한 번 부른다(겹침을 재현한다).
    on_read: Option<Box<dyn FnOnce() + Send>>,
    /// 부른 것 전부(읽기 포함).
    pub calls: usize,
    /// 바꾸는 것만, 차례로.
    pub acts: Vec<String>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            playing: true,
            app: Some("player"),
            volume: Some(0.5),
            muted: false,
            device: SPEAKER,
            unplugged: false,
            rounds_to: None,
            ignores_pause: false,
            settles_after: 0,
            unreadable: false,
            volume_write_fails: false,
            pending: None,
            on_read: None,
            calls: 0,
            acts: Vec::new(),
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct FakeOs(Arc<Mutex<Fake>>);

impl FakeOs {
    pub fn with(edit: impl FnOnce(&mut Fake)) -> Self {
        let os = Self::default();
        edit(&mut os.lock());
        os
    }

    pub fn lock(&self) -> MutexGuard<'_, Fake> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn acts(&self) -> Vec<String> {
        self.lock().acts.clone()
    }

    fn call(&self) -> MutexGuard<'_, Fake> {
        let mut fake = self.lock();
        fake.calls += 1;
        fake
    }

    fn command(&self, playing: bool, name: &str) {
        let mut fake = self.call();
        fake.acts.push(name.into());
        if !(fake.ignores_pause && !playing) {
            fake.pending = Some((playing, fake.settles_after));
        }
    }
}

impl MediaOs for FakeOs {
    fn now_playing(&self) -> Result<NowPlaying, MediaError> {
        let hook = self.call().on_read.take();
        if let Some(hook) = hook {
            hook();
        }
        let mut fake = self.lock();
        if fake.unreadable {
            return Err(MediaError::Timeout("reading"));
        }
        match fake.pending {
            Some((playing, 0)) => {
                fake.playing = playing;
                fake.pending = None;
            }
            Some((playing, left)) => fake.pending = Some((playing, left - 1)),
            None => {}
        }
        Ok(NowPlaying {
            playing: fake.playing,
            app: fake.app.map(PlayingApp::new),
        })
    }

    fn pause(&self) -> Result<(), MediaError> {
        self.command(false, "pause");
        Ok(())
    }

    fn play(&self) -> Result<(), MediaError> {
        self.command(true, "play");
        Ok(())
    }

    fn default_output(&self) -> Result<Option<OutputLevel>, MediaError> {
        let fake = self.call();
        Ok(fake.volume.map(|volume| OutputLevel {
            uid: fake.device.into(),
            volume,
            muted: fake.muted,
        }))
    }

    fn output_volume(&self, uid: &str) -> Result<Option<f32>, MediaError> {
        let fake = self.call();
        Ok(fake
            .volume
            .filter(|_| uid == fake.device && !fake.unplugged))
    }

    fn set_output_volume(&self, uid: &str, volume: f32) -> Result<(), MediaError> {
        let mut fake = self.call();
        assert_eq!(uid, fake.device, "다른 장치의 볼륨을 쓰지 않는다");
        if fake.volume_write_fails {
            return Err(MediaError::Status {
                what: "setting",
                code: -1,
            });
        }
        let volume = fake
            .rounds_to
            .map_or(volume, |step| (volume / step).round() * step);
        fake.volume = Some(volume);
        fake.acts.push(format!("volume {volume:.2}"));
        Ok(())
    }
}

/// 작업 스레드를 짧은 확인 시간으로 띄운다.
pub(crate) fn media(os: &FakeOs, dir: &Path) -> Arc<RecordingMedia> {
    RecordingMedia::start_with(
        Box::new(os.clone()),
        dir.join(MARK_FILE),
        Confirm {
            limit: Duration::from_millis(40),
            step: Duration::from_millis(1),
        },
    )
}

/// 지금까지 보낸 것을 작업 스레드가 다 처리할 때까지 기다린다.
pub(crate) fn settle(media: &RecordingMedia) {
    let (reached, wait) = mpsc::channel();
    media.worker.send(Message::Reached(reached)).unwrap();
    wait.recv_timeout(Duration::from_secs(10))
        .expect("작업 스레드가 살아 있다");
}

struct Silent;

#[async_trait]
impl AudioSource for Silent {
    fn input_device(&self) -> Option<String> {
        None
    }

    async fn next_chunk(&self) -> Result<Option<AudioChunk>, AudioError> {
        Ok(None)
    }

    fn stop(&self) {}
}

impl Recording for Silent {
    /// 정지가 실패한 녹음(장치 끊김)처럼 늘 `None` 이다.
    fn stop_and_take(&self) -> Option<Arc<[f32]>> {
        None
    }
}

fn start(media: &RecordingMedia, mode: MediaDuringRecording) -> Arc<dyn Recording> {
    record(media, mode, || Ok(Arc::new(Silent))).expect("열린다")
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn mark(dir: &tempfile::TempDir) -> Option<serde_json::Value> {
    let text = std::fs::read(dir.path().join(MARK_FILE)).ok()?;
    Some(serde_json::from_slice(&text).unwrap())
}

use MediaDuringRecording::{Keep, LowerVolume, Pause};

// --- 그대로 두기 --------------------------------------------------------------------------------

/// 기본값이면 시작·녹음·종료 내내 OS 를 한 번도 부르지 않는다.
#[test]
fn keep_never_calls_the_os() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = media(&os, dir.path());
    for mode in [Keep, MediaDuringRecording::default()] {
        let recording = start(&media, mode);
        // 녹음 중에 본다. 바로 끝낸 녹음은 어느 방식이든 OS 를 부르지 않을 수 있다.
        settle(&media);
        recording.stop();
        settle(&media);
    }
    media.finish(Duration::from_secs(10));
    assert_eq!(os.lock().calls, 0);
}

// --- 일시 정지 ----------------------------------------------------------------------------------

#[test]
fn playing_media_is_paused_and_resumed() {
    let (os, dir) = (FakeOs::with(|f| f.settles_after = 3), dir());
    let media = media(&os, dir.path());
    let recording = start(&media, Pause);
    settle(&media);
    assert_eq!(os.acts(), ["pause"]);
    recording.stop();
    settle(&media);
    assert_eq!(os.acts(), ["pause", "play"]);
    assert!(os.lock().playing);
    assert_eq!(mark(&dir), None, "볼륨 표시를 남기지 않는다");
}

/// 원래 멈춰 있던 것은 건드리지 않는다. 앱을 알 수 없거나 상태를 읽지 못하면(모름) 멈추지도 않는다.
#[test]
fn media_that_was_not_playing_or_is_unknown_gets_no_command() {
    for edit in [
        (|f: &mut Fake| f.playing = false) as fn(&mut Fake),
        |f| f.app = None,
        |f| f.unreadable = true,
    ] {
        let (os, dir) = (FakeOs::with(edit), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, Pause);
        settle(&media);
        recording.stop();
        settle(&media);
        assert_eq!(os.acts(), [""; 0]);
    }
}

/// 멈춘 것을 확인하지 못하면 「우리가 멈춤」이 아니다. 나중에 멈춰 있어도 다시 틀지 않는다.
#[test]
fn an_unconfirmed_pause_is_never_resumed() {
    let (os, dir) = (FakeOs::with(|f| f.ignores_pause = true), dir());
    let media = media(&os, dir.path());
    let recording = start(&media, Pause);
    settle(&media);
    os.lock().playing = false;
    recording.stop();
    settle(&media);
    assert_eq!(os.acts(), ["pause"]);
}

/// 녹음 중 사용자가 다시 틀었거나, 현재 미디어가 다른 앱으로 바뀌었거나, 끝날 때 상태를 읽지 못하면 아무 명령도 보내지
/// 않는다.
#[test]
fn media_the_user_changed_while_recording_is_left_alone() {
    for edit in [
        (|f: &mut Fake| f.playing = true) as fn(&mut Fake),
        |f| f.app = Some("another"),
        |f| f.app = None,
        |f| f.unreadable = true,
    ] {
        let (os, dir) = (FakeOs::default(), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, Pause);
        settle(&media);
        edit(&mut os.lock());
        recording.stop();
        settle(&media);
        assert_eq!(os.acts(), ["pause"]);
    }
}

/// 시작할 때의 읽기가 끝나기 전에 녹음이 끝났으면 멈추지 않는다.
#[test]
fn a_recording_that_ends_during_the_first_read_does_not_pause() {
    let (os, dir) = (FakeOs::default(), dir());
    let (reading, started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    os.lock().on_read = Some(Box::new(move || {
        reading.send(()).unwrap();
        released.recv().unwrap();
    }));
    let media = media(&os, dir.path());
    let recording = start(&media, Pause);
    started.recv().unwrap();
    recording.stop();
    release.send(()).unwrap();
    settle(&media);
    assert_eq!(os.acts(), [""; 0]);
}

/// 곧바로 이어진 녹음: 앞 녹음의 되돌리기(재생으로 바뀐 것까지)가 끝난 뒤에 다음 녹음이 상태를 읽어 다시 멈춘다. 순서가
/// 섞이면 다음 녹음이 아직 멈춰 있는 것을 보고 지나쳐, 녹음 중에 미디어가 난다.
#[test]
fn a_recording_right_after_another_pauses_again() {
    let (os, dir) = (FakeOs::with(|f| f.settles_after = 3), dir());
    let media = media(&os, dir.path());
    let first = start(&media, Pause);
    settle(&media);
    first.stop();
    let second = start(&media, Pause);
    settle(&media);
    assert_eq!(os.acts(), ["pause", "play", "pause"]);
    assert!(!os.lock().playing, "둘째 녹음 동안 멈춰 있다");
    second.stop();
    settle(&media);
    assert_eq!(os.acts(), ["pause", "play", "pause", "play"]);
}

// --- 볼륨 낮추기 --------------------------------------------------------------------------------

#[test]
fn the_volume_is_lowered_to_a_fifth_and_restored() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = media(&os, dir.path());
    let recording = start(&media, LowerVolume);
    settle(&media);
    assert_eq!(os.acts(), ["volume 0.10"]);
    let left = mark(&dir).expect("죽어도 되돌릴 표시");
    assert_eq!(left[0]["uid"], SPEAKER);
    assert_eq!(left[0].as_object().unwrap().len(), 3, "{left}");
    recording.stop();
    settle(&media);
    assert_eq!(os.acts(), ["volume 0.10", "volume 0.50"]);
    assert_eq!(mark(&dir), None);
}

/// 볼륨을 쓸 수 없는 장치, 음소거, 이미 0 이면 아무것도 하지 않는다. 다른 방식(일시 정지)으로 바꾸지도 않는다.
#[test]
fn a_volume_that_cannot_be_lowered_is_left_alone() {
    for edit in [
        (|f: &mut Fake| f.volume = None) as fn(&mut Fake),
        |f| f.muted = true,
        |f| f.volume = Some(0.0),
        |f| f.volume_write_fails = true,
    ] {
        let (os, dir) = (FakeOs::with(edit), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, LowerVolume);
        settle(&media);
        recording.stop();
        settle(&media);
        assert_eq!(os.acts(), [""; 0]);
        assert_eq!(mark(&dir), None);
    }
}

/// 장치가 값을 반올림해도 우리가 낮춘 값으로 알아보고 되돌린다.
#[test]
fn a_device_that_rounds_the_volume_is_still_restored() {
    let (os, dir) = (FakeOs::with(|f| f.rounds_to = Some(0.0625)), dir());
    let media = media(&os, dir.path());
    let recording = start(&media, LowerVolume);
    settle(&media);
    assert_eq!(os.lock().volume, Some(0.125));
    recording.stop();
    settle(&media);
    assert_eq!(os.lock().volume, Some(0.5));
}

/// 녹음 중 사용자가 바꾼 볼륨은 가장 작은 걸음(1/64)이라도 그대로 둔다.
#[test]
fn a_volume_the_user_changed_is_not_restored() {
    for changed in [0.8, 0.1 + 1.0 / 64.0, 0.0] {
        let (os, dir) = (FakeOs::default(), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, LowerVolume);
        settle(&media);
        os.lock().volume = Some(changed);
        recording.stop();
        settle(&media);
        assert_eq!(os.lock().volume, Some(changed));
        assert_eq!(mark(&dir), None, "다음 시작이 되돌리지 않게 표시도 지운다");
    }
}

/// 되돌리기는 낮춘 그 장치에 한다. 녹음 중 뽑았으면 표시를 남기고, 다시 연결된 뒤의 녹음이 먼저 원래 값으로 되돌린 다음
/// 낮춘다 — 낮춘 값을 원래 값으로 기억하지 않는다.
#[test]
fn an_unplugged_device_is_restored_when_it_comes_back() {
    let (os, dir) = (FakeOs::with(|f| f.device = HEADSET), dir());
    let media = media(&os, dir.path());
    let recording = start(&media, LowerVolume);
    settle(&media);
    os.lock().unplugged = true;
    recording.stop();
    settle(&media);
    assert!(mark(&dir).is_some(), "되돌리지 못한 표시는 남긴다");

    os.lock().unplugged = false;
    let recording = start(&media, LowerVolume);
    settle(&media);
    assert_eq!(os.acts(), ["volume 0.10", "volume 0.50", "volume 0.10"]);
    recording.stop();
    settle(&media);
    assert_eq!(os.lock().volume, Some(0.5));
    assert_eq!(mark(&dir), None);
}

/// 표시를 쓰지 못하면 낮추지 않는다 — 낮춘 채 죽으면 되돌릴 길이 없다.
#[test]
fn the_volume_is_not_lowered_without_a_mark() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = media(&os, &dir.path().join("missing"));
    let _recording = start(&media, LowerVolume);
    settle(&media);
    assert_eq!(os.acts(), [""; 0]);
}

// --- 녹음의 끝 ----------------------------------------------------------------------------------

/// 열지 못한 녹음은 미디어를 건드리지 않는다.
#[test]
fn a_recording_that_does_not_open_touches_nothing() {
    for mode in [Pause, LowerVolume] {
        let (os, dir) = (FakeOs::default(), dir());
        let media = media(&os, dir.path());
        let refused = record(&media, mode, || {
            Err(NotStarted {
                reason: NotReadyReason::MicrophoneDenied,
                detail: "denied".into(),
            })
        });
        assert!(refused.is_err());
        settle(&media);
        assert_eq!(os.lock().calls, 0);
    }
}

/// 어떻게 끝나도 되돌리기는 한 번이다: 정지(`stop`·`stop_and_take`, 여러 번), 멈추지 않고 버림, 패닉.
#[test]
fn every_ending_restores_exactly_once() {
    let endings: [fn(Arc<dyn Recording>); 4] = [
        |r| {
            r.stop();
            r.stop();
        },
        |r| {
            assert!(r.stop_and_take().is_none());
            r.stop();
        },
        drop,
        |r| {
            let caught = catch_unwind(AssertUnwindSafe(move || {
                let _recording = r;
                panic!("injected");
            }));
            assert!(caught.is_err());
        },
    ];
    for end in endings {
        for (mode, acts) in [
            (Pause, ["pause", "play"]),
            (LowerVolume, ["volume 0.10", "volume 0.50"]),
        ] {
            let (os, dir) = (FakeOs::default(), dir());
            let media = media(&os, dir.path());
            let recording = start(&media, mode);
            settle(&media);
            end(recording);
            settle(&media);
            assert_eq!(os.acts(), acts);
        }
    }
}

/// 녹음의 시작·정지는 OS 를 기다리지 않는다.
#[test]
fn starting_and_stopping_do_not_wait_for_the_os() {
    let (os, dir) = (FakeOs::default(), dir());
    let (release, released) = mpsc::channel::<()>();
    os.lock().on_read = Some(Box::new(move || released.recv().unwrap()));
    let media = media(&os, dir.path());
    // OS 호출이 멈춰 있어도 둘 다 돌아온다. 기다리면 이 시험은 끝나지 않는다.
    start(&media, Pause).stop();
    release.send(()).unwrap();
    settle(&media);
}

// --- 앱의 끝과 다음 시작 ------------------------------------------------------------------------

/// 녹음 중에 앱을 끝내면 되돌린 뒤에 끝난다.
#[test]
fn quitting_while_recording_restores() {
    for (mode, acts) in [
        (Pause, ["pause", "play"]),
        (LowerVolume, ["volume 0.10", "volume 0.50"]),
    ] {
        let (os, dir) = (FakeOs::default(), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, mode);
        media.finish(Duration::from_secs(10));
        assert_eq!(os.acts(), acts);
        drop(recording);
        assert_eq!(mark(&dir), None);
    }
}

/// 낮춘 채 죽은 실행의 표시를 다음 시작이 본다: 지금 값이 낮춘 값일 때만 되돌리고 표시를 지운다. 녹음도 설정도 필요 없다.
#[test]
fn the_next_start_restores_a_volume_left_lowered() {
    for (now, after) in [(0.1, 0.5), (0.3, 0.3)] {
        let (os, dir) = (FakeOs::with(|f| f.volume = Some(now)), dir());
        let left = serde_json::json!([{ "uid": SPEAKER, "original": 0.5, "lowered": 0.1 }]);
        std::fs::write(dir.path().join(MARK_FILE), left.to_string()).unwrap();
        settle(&media(&os, dir.path()));
        assert_eq!(os.lock().volume, Some(after));
        assert_eq!(mark(&dir), None);
    }
}

/// 깨진 표시는 지우고 볼륨을 건드리지 않는다.
#[test]
fn a_broken_mark_is_removed() {
    let (os, dir) = (FakeOs::default(), dir());
    std::fs::write(dir.path().join(MARK_FILE), "[{").unwrap();
    settle(&media(&os, dir.path()));
    assert_eq!(os.lock().calls, 0);
    assert!(!dir.path().join(MARK_FILE).exists());
}

// --- 연결 ---------------------------------------------------------------------------------------

/// 마이크를 여는 두 녹음(받아쓰기·플레이그라운드)이 이 자리를 지나고, 음량 확인은 지나지 않으며, 앱이 끝날 때 되돌리기를
/// 마친다. 글자를 찾는 시험이라 연결이 있는지만 본다 — 행동은 위 시험들과 `dictation` 시험이 본다.
#[test]
fn the_recorders_and_the_exit_go_through_this_module() {
    let body = |source: &'static str, from: &str, to: &str| {
        let start = source.find(from).unwrap();
        &source[start..start + source[start..].find(to).unwrap()]
    };
    let dictation = body(
        include_str!("../shell/ports.rs"),
        "impl Recorder for SystemRecorder",
        "fn replay",
    );
    let playground = body(
        include_str!("../playground.rs"),
        "fn open_recording(",
        "\n}\n",
    );
    for opens in [dictation, playground] {
        assert!(opens.find("media::record(").unwrap() < opens.find("open_capture").unwrap());
    }
    assert!(!include_str!("../shell/preview.rs").contains("media::"));
    assert!(
        body(
            include_str!("../lib.rs"),
            "RunEvent::Exit =>",
            "app exiting"
        )
        .contains("services.media.finish(")
    );
}
