//! 가짜 OS 로 돈다. 실제 재생·볼륨은 건드리지 않는다.

use std::collections::VecDeque;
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
    /// 볼륨을 쓴 뒤 읽을 때마다 하나씩 나오는 값. 쓰기마다 한 묶음이고, 다 나오면 마지막 값에 머문다. 묶음이 없으면 쓴 값이
    /// 바로 들어간다.
    pub drifts: VecDeque<Vec<f32>>,
    drifting: VecDeque<f32>,
    /// 일시 정지 명령을 무시하는 앱.
    pub ignores_pause: bool,
    /// 명령이 상태에 나타나기까지 이만큼 더 읽어야 한다.
    pub settles_after: usize,
    pub unreadable: bool,
    pub volume_write_fails: bool,
    pending: Option<(bool, usize)>,
    /// 상태를 읽는 도중에 한 번 부른다(겹침을 재현한다).
    on_read: Option<Box<dyn FnOnce() + Send>>,
    /// 볼륨을 읽는 도중에 한 번 부른다.
    on_volume_read: Option<Box<dyn FnOnce() + Send>>,
    /// 마지막 쓰기 뒤로 볼륨을 읽은 수와, 쓰기마다 그때까지의 수.
    volume_reads: usize,
    reads_before_write: Vec<usize>,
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
            drifts: VecDeque::new(),
            drifting: VecDeque::new(),
            ignores_pause: false,
            settles_after: 0,
            unreadable: false,
            volume_write_fails: false,
            pending: None,
            on_read: None,
            on_volume_read: None,
            volume_reads: 0,
            reads_before_write: Vec::new(),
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
        let hook = self.call().on_volume_read.take();
        if let Some(hook) = hook {
            hook();
        }
        let mut fake = self.lock();
        fake.volume_reads += 1;
        if let Some(volume) = fake.drifting.pop_front() {
            fake.volume = Some(volume);
        }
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
        let reads = std::mem::take(&mut fake.volume_reads);
        fake.reads_before_write.push(reads);
        fake.drifting = fake.drifts.pop_front().unwrap_or_default().into();
        let volume = fake
            .rounds_to
            .map_or(volume, |step| (volume / step).round() * step);
        fake.volume = Some(volume);
        fake.acts.push(format!("volume {volume:.2}"));
        Ok(())
    }
}

/// 작업 스레드를 짧은 확인 시간으로 띄운다. 되돌리지 못한 볼륨을 저절로 다시 시도하지는 않는다([`retrying`] 이 한다).
pub(crate) fn media(os: &FakeOs, dir: &Path) -> Arc<RecordingMedia> {
    paced(os, dir, Duration::from_secs(3600))
}

fn retrying(os: &FakeOs, dir: &Path) -> Arc<RecordingMedia> {
    paced(os, dir, Duration::from_millis(1))
}

fn paced(os: &FakeOs, dir: &Path, retry: Duration) -> Arc<RecordingMedia> {
    RecordingMedia::start_with(
        Box::new(os.clone()),
        dir.join(MARK_FILE),
        Pace {
            confirm: Duration::from_millis(40),
            step: Duration::from_millis(1),
            retry,
        },
    )
}

fn wait_until(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "10초 안에 되지 않았다");
        std::thread::sleep(Duration::from_millis(1));
    }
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
    assert_eq!(left[0].as_object().unwrap().len(), 4, "{left}");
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

/// 쓴 값이 늦게 들어가는 장치: 서서히 바뀌거나(바로 읽으면 중간 값), 늦게 반올림해도(바로 읽으면 쓴 값) 되돌린다.
#[test]
fn a_volume_that_settles_late_is_still_restored() {
    for drift in [
        vec![0.3, 0.2, 0.1],
        vec![0.5, 0.5, 0.1],
        vec![0.1, 0.1, 0.1, 0.125],
        // 다시 읽기가 끝난 뒤에야 쓴 값에 멈춘다. 마지막으로 읽은 값은 쓴 값에서 멀 수도, 반올림만큼 가까울 수도 있다.
        vec![
            0.45, 0.4, 0.36, 0.32, 0.28, 0.24, 0.21, 0.18, 0.17, 0.16, 0.1,
        ],
        vec![
            0.45, 0.4, 0.36, 0.32, 0.28, 0.24, 0.21, 0.18, 0.16, 0.14, 0.1,
        ],
    ] {
        let (os, dir) = (FakeOs::with(|f| f.drifts = [drift.clone()].into()), dir());
        let media = media(&os, dir.path());
        let recording = start(&media, LowerVolume);
        settle(&media);
        recording.stop();
        settle(&media);
        assert_eq!(os.lock().volume, Some(0.5), "{drift:?}");
        assert_eq!(mark(&dir), None);
    }
}

/// 자리를 잡기를 기다리는 사이 사용자가 바꾼 값(볼륨 키 한 걸음 1/16, 음소거, 크게)은 우리 값으로 기억하지 않는다.
#[test]
fn a_volume_the_user_changes_while_it_settles_is_not_ours() {
    for changed in [0.1 + 1.0 / 16.0, 0.0, 0.8] {
        let (os, dir) = (
            FakeOs::with(|f| f.drifts = [vec![0.1, changed]].into()),
            dir(),
        );
        let media = media(&os, dir.path());
        let recording = start(&media, LowerVolume);
        settle(&media);
        recording.stop();
        settle(&media);
        assert_eq!(os.lock().volume, Some(changed));
        assert_eq!(mark(&dir), None);
    }
}

/// 자리를 잡기 전에 녹음이 끝나면 더 기다리지 않고 되돌린다. 중간 값을 사용자가 바꾼 것으로 읽지 않는다.
#[test]
fn a_recording_that_ends_while_the_volume_settles_restores_at_once() {
    let (os, dir) = (
        FakeOs::with(|f| f.drifts = [vec![0.4, 0.3, 0.2, 0.1]].into()),
        dir(),
    );
    let (reading, started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    os.lock().on_volume_read = Some(Box::new(move || {
        reading.send(()).unwrap();
        released.recv().unwrap();
    }));
    let media = media(&os, dir.path());
    let recording = start(&media, LowerVolume);
    started.recv().unwrap();
    recording.stop();
    release.send(()).unwrap();
    settle(&media);
    assert_eq!(os.acts(), ["volume 0.10", "volume 0.50"]);
    // 낮춘 뒤 한 번, 되돌리기 전에 한 번만 읽었다.
    assert_eq!(os.lock().reads_before_write, [0, 2]);
    assert_eq!(mark(&dir), None);
}

/// 되돌린 값이 늦게 들어가도, 곧바로 이어진 녹음이 아직 낮은 값을 원래 값으로 기억하지 않는다.
#[test]
fn a_recording_right_after_a_slow_restore_keeps_the_original() {
    let (os, dir) = (
        FakeOs::with(|f| f.drifts = [vec![], vec![0.1, 0.1, 0.5]].into()),
        dir(),
    );
    let media = media(&os, dir.path());
    let first = start(&media, LowerVolume);
    settle(&media);
    first.stop();
    let second = start(&media, LowerVolume);
    settle(&media);
    second.stop();
    settle(&media);
    assert_eq!(
        os.acts(),
        ["volume 0.10", "volume 0.50", "volume 0.10", "volume 0.50"]
    );
}

/// 작은 볼륨에서 사용자가 0 으로 내린 것은 낮춘 값과 가까워도 그대로 둔다. 장치가 0 으로 반올림한 것은 되돌린다.
#[test]
fn zero_is_the_users_unless_the_device_rounded_to_it() {
    let (os, dir) = (FakeOs::with(|f| f.volume = Some(0.04)), dir());
    let quiet = media(&os, dir.path());
    let recording = start(&quiet, LowerVolume);
    settle(&quiet);
    os.lock().volume = Some(0.0);
    recording.stop();
    settle(&quiet);
    assert_eq!(os.lock().volume, Some(0.0));

    let os = FakeOs::with(|f| {
        f.volume = Some(0.125);
        f.rounds_to = Some(0.0625);
    });
    let coarse = media(&os, dir.path());
    let recording = start(&coarse, LowerVolume);
    settle(&coarse);
    assert_eq!(os.lock().volume, Some(0.0));
    recording.stop();
    settle(&coarse);
    assert_eq!(os.lock().volume, Some(0.125));
}

/// 끝날 때 되돌리지 못한(쓰기 실패) 볼륨을 남긴다.
fn left_lowered(media: &RecordingMedia, os: &FakeOs) {
    let recording = start(media, LowerVolume);
    settle(media);
    os.lock().volume_write_fails = true;
    recording.stop();
    settle(media);
    assert_eq!(os.lock().volume, Some(0.1));
}

/// 남은 볼륨은 방식과 상관없이 다음 녹음의 시작·끝, 앱의 끝이 다시 되돌린다.
#[test]
fn a_volume_left_lowered_is_retried_at_every_turn() {
    for mode in [Keep, Pause, LowerVolume] {
        // 시작할 때.
        let (os, dir) = (FakeOs::with(|f| f.playing = false), dir());
        let at_begin = media(&os, dir.path());
        left_lowered(&at_begin, &os);
        assert!(mark(&dir).is_some());
        os.lock().volume_write_fails = false;
        let recording = start(&at_begin, mode);
        settle(&at_begin);
        assert_eq!(os.acts()[1], "volume 0.50", "{mode:?}");
        recording.stop();
        settle(&at_begin);
        assert_eq!(os.lock().volume, Some(0.5));
        assert_eq!(mark(&dir), None);

        // 시작할 때도 실패하고 끝날 때 된다.
        let os = FakeOs::with(|f| f.playing = false);
        let at_end = media(&os, dir.path());
        left_lowered(&at_end, &os);
        let recording = start(&at_end, mode);
        settle(&at_end);
        os.lock().volume_write_fails = false;
        recording.stop();
        settle(&at_end);
        assert_eq!(os.acts(), ["volume 0.10", "volume 0.50"], "{mode:?}");
        assert_eq!(mark(&dir), None);
    }
    // 앱이 끝날 때.
    let (os, dir) = (FakeOs::default(), dir());
    let at_exit = media(&os, dir.path());
    left_lowered(&at_exit, &os);
    os.lock().volume_write_fails = false;
    at_exit.finish(Duration::from_secs(10));
    assert_eq!(os.lock().volume, Some(0.5));
    assert_eq!(mark(&dir), None);
}

/// 아무 일이 없어도 몇 번 다시 시도하고, 정한 횟수에서 멈춘다.
#[test]
fn a_volume_left_lowered_is_retried_a_few_times() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = retrying(&os, dir.path());
    let recording = start(&media, LowerVolume);
    settle(&media);
    os.lock().unplugged = true;
    let before = os.lock().calls;
    recording.stop();
    // 끝날 때 한 번과 다시 시도. 장치가 없으면 한 번에 한 번 읽는다.
    let expected = before + 1 + RETRIES;
    wait_until(|| os.lock().calls >= expected);
    std::thread::sleep(Duration::from_millis(50));
    settle(&media);
    assert_eq!(os.lock().calls, expected, "끝없이 되풀이하지 않는다");
    assert!(mark(&dir).is_some());

    // 녹음이 시작되거나 끝나면 그때 한 번씩 보고 다시 센다.
    start(&media, Keep).stop();
    wait_until(|| os.lock().calls >= expected + 2 + RETRIES);
}

/// 장치가 잠깐 안 보였다가 돌아오면 다음 녹음을 기다리지 않고 되돌린다.
#[test]
fn a_device_that_comes_back_soon_is_restored_without_another_recording() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = retrying(&os, dir.path());
    let recording = start(&media, LowerVolume);
    settle(&media);
    let before = os.lock().calls;
    let returning = os.clone();
    os.lock().unplugged = true;
    // 끝날 때의 읽기가 지난 뒤에 돌아온다.
    os.lock().on_volume_read = Some(Box::new(move || {
        let next = returning.clone();
        returning.lock().on_volume_read = Some(Box::new(move || next.lock().unplugged = false));
    }));
    recording.stop();
    wait_until(|| os.lock().volume == Some(0.5));
    settle(&media);
    assert!(os.lock().calls > before + 1);
    assert_eq!(mark(&dir), None);
}

/// 볼륨을 낮춰 둔 녹음 중에는 다시 시도가 그 볼륨을 되돌리지 않는다.
#[test]
fn retries_leave_the_current_recording_lowered() {
    let (os, dir) = (FakeOs::default(), dir());
    let media = retrying(&os, dir.path());
    left_lowered(&media, &os);
    // 앞에서 남은 장치를 이 녹음이 이어받는다.
    let recording = start(&media, LowerVolume);
    settle(&media);
    os.lock().volume_write_fails = false;
    std::thread::sleep(Duration::from_millis(30));
    settle(&media);
    assert_eq!(os.lock().volume, Some(0.1));
    recording.stop();
    settle(&media);
    assert_eq!(os.lock().volume, Some(0.5));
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
        settle(&media);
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
        let left =
            serde_json::json!([{ "uid": SPEAKER, "original": 0.5, "lowered": 0.1, "read": 0.1 }]);
        std::fs::write(dir.path().join(MARK_FILE), left.to_string()).unwrap();
        settle(&media(&os, dir.path()));
        assert_eq!(os.lock().volume, Some(after));
        assert_eq!(mark(&dir), None);
    }
}

/// 깨진 표시(읽히지 않거나 값이 범위 밖)는 지우고 볼륨을 건드리지 않는다.
#[test]
fn a_broken_mark_is_removed() {
    let entry = |original: f32, lowered: f32, read: f32| {
        serde_json::json!([{ "uid": SPEAKER, "original": original, "lowered": lowered, "read": read }])
            .to_string()
    };
    for broken in [
        "[{".into(),
        entry(5.0, 0.1, 0.1),
        entry(0.5, -0.1, 0.1),
        entry(0.05, 0.1, 0.1),
        entry(0.5, 0.1, 1.5),
    ] {
        let (os, dir) = (FakeOs::with(|f| f.volume = Some(0.1)), dir());
        std::fs::write(dir.path().join(MARK_FILE), &broken).unwrap();
        settle(&media(&os, dir.path()));
        assert_eq!(os.lock().calls, 0, "{broken}");
        assert!(!dir.path().join(MARK_FILE).exists(), "{broken}");
    }
}

/// 첫 읽기 중에 앱이 끝나면 새로 멈추지 않는다. 멈추면 다시 틀기 전에 프로세스가 끝나 멈춘 채 남을 수 있다.
#[test]
fn quitting_during_the_first_read_does_not_pause() {
    let (os, dir) = (FakeOs::default(), dir());
    let (reading, started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    os.lock().on_read = Some(Box::new(move || {
        reading.send(()).unwrap();
        released.recv().unwrap();
    }));
    let media = media(&os, dir.path());
    let _recording = start(&media, Pause);
    started.recv().unwrap();
    std::thread::scope(|scope| {
        let quitting = scope.spawn(|| media.finish(Duration::from_secs(10)));
        wait_until(|| media.closing.load(Ordering::SeqCst));
        release.send(()).unwrap();
        quitting.join().unwrap();
    });
    assert_eq!(os.acts(), [""; 0]);
}

/// 실제 명령으로 멈췄다가 다시 튼다(볼륨은 건드리지 않는다). 다른 것이 소리를 내고 있으면 돌리지 않는다. 환경 변수에 적은 앱이
/// 현재 미디어이고 재생 중일 때만 명령을 보낸다:
/// `TALKLOFT_TEST_REAL_MEDIA=<번들 ID> cargo test -p talkloft-app --lib the_real_media -- --ignored --nocapture`
#[test]
#[ignore = "실제로 재생을 멈췄다가 다시 튼다. 사람이 시험 플레이어를 틀고 돌린다"]
fn the_real_media_pauses_and_resumes() {
    use talkloft_platform::media::SystemMedia;
    let app = std::env::var("TALKLOFT_TEST_REAL_MEDIA").expect("시험 플레이어의 번들 ID");
    let state = |playing| NowPlaying {
        playing,
        app: Some(PlayingApp::new(app.clone())),
    };
    assert!(
        SystemMedia.now_playing().unwrap() == state(true),
        "시험 플레이어가 현재 미디어이고 재생 중이어야 한다"
    );
    let dir = dir();
    let media = RecordingMedia::start(Box::new(SystemMedia), dir.path().join(MARK_FILE));
    let started = Instant::now();
    let recording = start(&media, Pause);
    settle(&media);
    let paused = started.elapsed();
    assert!(
        SystemMedia.now_playing().unwrap() == state(false),
        "멈췄습니다"
    );
    let stopped = Instant::now();
    recording.stop();
    settle(&media);
    let resumed = stopped.elapsed();
    assert!(
        SystemMedia.now_playing().unwrap() == state(true),
        "다시 튼다"
    );
    println!("paused and confirmed in {paused:?}, resumed and confirmed in {resumed:?}");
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
