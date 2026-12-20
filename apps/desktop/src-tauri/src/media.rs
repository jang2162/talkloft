//! 녹음 중 미디어 처리(D-89, hotkeys-profiles.md 「녹음 중 미디어」): 마이크가 열리면
//! `audio.media_during_recording` 대로 재생을 멈추거나 볼륨을 낮추고, 녹음이 끝나면 되돌린다.
//!
//! 되돌리기는 녹음의 수명에 묶는다. [`record`] 가 녹음에 [`MediaHold`] 를 붙이고, 녹음이 멈추거나(정지·취소·거절·끊김)
//! 그냥 버려지면(패닉·조기 반환) 그것이 한 번 놓인다 — 끝나는 자리마다 부르지 않는다.
//!
//! OS 호출은 작업 스레드 하나가 보낸 차례대로 한다. 녹음의 시작과 정지는 채널에 넣기만 해 기다리지 않고, 앞 녹음의
//! 되돌리기가 다음 녹음의 적용보다 늘 먼저 끝난다.
//!
//! 여기서 실패한 것은 받아쓰기를 막지 않는다. 로그에는 무엇이 실패했는지만 남기고 앱 ID·장치 UID 는 남기지 않는다.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use talkloft_config::config_file::MediaDuringRecording;
use talkloft_platform::media::{MediaError, MediaOs, PlayingApp};

use crate::dictation::{NotStarted, Recording};

/// 낮춘 볼륨은 원래 볼륨의 이 비율이다(D-89). 설정 키로 열지 않는다.
const LOWERED: f32 = 0.2;

/// 볼륨 둘이 같다고 보는 차이. 장치가 값을 반올림한 것은 넘기고, 사람이 바꾼 것은 놓치지 않을 만큼 작다 — 볼륨 키의 가장
/// 작은 걸음(⌥⇧ 와 함께)이 1/64(약 0.0156)이다.
const SAME_VOLUME: f32 = 0.01;

/// 장치가 우리가 쓴 값을 반올림했다고 볼 가장 큰 차이. 16단계 장치의 반 걸음(약 0.033)보다 크고 볼륨 키의 보통
/// 걸음(1/16 = 0.0625)보다 작다 — 낮춘 직후 사용자가 누른 볼륨 키를 반올림으로 읽지 않게.
const ROUNDING: f32 = 0.05;

/// 볼륨을 쓴 뒤 다시 읽는 횟수([`Pace::step`] 간격). 같은 값이 `STEADY_READS` 번 이어지면 자리를 잡은 것이고(150 ms),
/// 아니어도 `MAX_READS` 번(300 ms)에서 그만둔다. CoreAudio 의 쓰기는 비동기라 바로 읽은 값은 마지막 값이 아닐 수 있다.
const STEADY_READS: usize = 5;
const MAX_READS: usize = 10;

/// 되돌리지 못한 볼륨을 저절로 다시 시도하는 횟수([`Pace::retry`] 간격, 4초). 녹음이 시작되거나 끝나면 다시 센다.
const RETRIES: usize = 8;

/// 기다리는 시간들. 시험은 짧게 준다.
#[derive(Clone, Copy, Debug)]
struct Pace {
    /// 명령을 보낸 뒤 재생 상태가 바뀌었는지 볼 시간.
    confirm: Duration,
    /// 다시 읽는 간격.
    step: Duration,
    retry: Duration,
}

const PACE: Pace = Pace {
    confirm: Duration::from_millis(1500),
    step: Duration::from_millis(30),
    retry: Duration::from_millis(500),
};

/// 낮춘 볼륨의 표시가 있는 파일(데이터 폴더).
pub const MARK_FILE: &str = "lowered-volume.json";

/// 낮춘 장치 하나. 앱이 되돌리지 못하고 끝나도 다음 시작 때 되돌리려고 파일로 남긴다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Lowered {
    uid: String,
    original: f32,
    /// 우리가 쓴 값.
    lowered: f32,
    /// 장치가 자리를 잡은 값. 장치가 반올림하면 쓴 값과 다르다.
    read: f32,
    /// 쓴 값이 아직 자리를 잡는 중이다. 이때 되돌리면 지금 값이 원래 값과 낮춘 값 사이 어디든 우리가 바꾼 것이다.
    #[serde(skip)]
    moving: bool,
}

impl Lowered {
    /// 지금 값이 우리가 낮춘 것인가. 아니면 사용자가 바꾼 것이다.
    fn is_ours(&self, now: f32) -> bool {
        if self.moving {
            return now >= self.lowered - ROUNDING && now <= self.original + SAME_VOLUME;
        }
        // 작은 볼륨에서는 0 도 낮춘 값과 가깝다. 장치가 0 으로 반올림한 것이 아니면 사용자가 소리를 끈 것이다.
        if now == 0.0 {
            return self.read == 0.0;
        }
        same_volume(now, self.lowered) || same_volume(now, self.read)
    }

    /// 앱이 쓸 수 있는 값인가. 아니면 깨진 표시다.
    fn is_valid(&self) -> bool {
        let level = 0.0..=1.0;
        level.contains(&self.original)
            && level.contains(&self.read)
            && (0.0..=self.original).contains(&self.lowered)
    }
}

enum Message {
    Begin {
        id: u64,
        mode: MediaDuringRecording,
        ended: Arc<AtomicBool>,
    },
    End {
        id: u64,
    },
    /// 남은 것을 되돌리고 작업 스레드를 끝낸다. 끝나면 답한다.
    Finish(mpsc::Sender<()>),
    /// 앞에 보낸 것을 다 처리하면 답한다.
    #[cfg(test)]
    Reached(mpsc::Sender<()>),
}

/// 작업 스레드의 손잡이. 앱에 하나다.
pub struct RecordingMedia {
    worker: mpsc::Sender<Message>,
    next: AtomicU64,
    /// 앱이 끝나는 중이다. 작업 스레드가 이것을 보고 새로 멈추거나 낮추지 않는다.
    closing: Arc<AtomicBool>,
}

impl RecordingMedia {
    /// 작업 스레드를 띄운다. 먼저 `mark` 에 남은 표시(앞 실행이 되돌리지 못한 볼륨)를 처리한다. 표시가 없고 설정이
    /// `keep` 이면 OS 를 부르지 않는다.
    pub fn start(os: Box<dyn MediaOs>, mark: PathBuf) -> Arc<Self> {
        Self::start_with(os, mark, PACE)
    }

    fn start_with(os: Box<dyn MediaOs>, mark: PathBuf, pace: Pace) -> Arc<Self> {
        let (worker, messages) = mpsc::channel();
        let closing = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&closing);
        let spawned = std::thread::Builder::new()
            .name("talkloft-media".into())
            .spawn(move || Worker::new(os, mark, pace, seen).run(&messages));
        if let Err(error) = spawned {
            // 받는 쪽이 없으면 보낸 것은 버려진다 — 미디어를 건드리지 않을 뿐이다.
            tracing::warn!(%error, "media worker not started");
        }
        Arc::new(Self {
            worker,
            next: AtomicU64::new(0),
            closing,
        })
    }

    /// 녹음이 시작됐다. 돌려준 것을 버리면 끝난 것이다. `keep` 도 알린다 — 앞에서 되돌리지 못한 볼륨이 있으면 방식과
    /// 상관없이 다시 시도하고, 없으면 OS 를 부르지 않는다.
    fn begin(&self, mode: MediaDuringRecording) -> MediaHold {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let ended = Arc::new(AtomicBool::new(false));
        let _ = self.worker.send(Message::Begin {
            id,
            mode,
            ended: Arc::clone(&ended),
        });
        MediaHold {
            id,
            ended,
            worker: self.worker.clone(),
        }
    }

    /// 앱이 끝난다: 아직 되돌리지 않은 것을 되돌린다. `limit` 까지 기다린다.
    pub fn finish(&self, limit: Duration) {
        self.closing.store(true, Ordering::SeqCst);
        let (done, finished) = mpsc::channel();
        if self.worker.send(Message::Finish(done)).is_ok()
            && finished.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout)
        {
            tracing::warn!("media not restored before exit");
        }
    }
}

/// 녹음 하나가 미디어를 다루는 동안 든다. 버리면 되돌린다.
pub struct MediaHold {
    id: u64,
    /// 녹음이 끝났다. 적용이 아직이면 작업 스레드가 이것을 보고 건너뛴다.
    ended: Arc<AtomicBool>,
    worker: mpsc::Sender<Message>,
}

impl Drop for MediaHold {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::SeqCst);
        let _ = self.worker.send(Message::End { id: self.id });
    }
}

/// `open` 으로 마이크를 열어 녹음을 시작하고, 열렸으면 `mode` 대로 미디어를 다룬다. 열지 못하면 건드리지 않는다.
/// 받아쓰기(명령 방식·패널의 음성 수정 포함)와 플레이그라운드 녹음이 이것으로 시작한다. 음량 확인은 쓰지 않는다.
pub fn record(
    media: &RecordingMedia,
    mode: MediaDuringRecording,
    open: impl FnOnce() -> Result<Arc<dyn Recording>, NotStarted>,
) -> Result<Arc<dyn Recording>, NotStarted> {
    let recording = open()?;
    let hold = media.begin(mode);
    Ok(crate::dictation::hold_while_recording(recording, hold))
}

// --- 작업 스레드 ------------------------------------------------------------------------------

/// 진행 중인 녹음에 한 일.
enum Applied {
    /// 우리가 멈춘 것을 확인한 앱.
    Paused(PlayingApp),
    /// 이 장치의 볼륨을 낮췄다. 되돌릴 값은 [`Worker::lowered`] 에 있다.
    Lowered(String),
}

struct Worker {
    os: Box<dyn MediaOs>,
    mark: PathBuf,
    pace: Pace,
    closing: Arc<AtomicBool>,
    /// 낮췄고 아직 되돌리지 않은 장치. 표시 파일과 같다. 보통 많아야 하나이고, 녹음 중에 뽑은 장치가 남으면 늘어난다.
    lowered: Vec<Lowered>,
    active: Option<(u64, Applied)>,
}

impl Worker {
    fn new(os: Box<dyn MediaOs>, mark: PathBuf, pace: Pace, closing: Arc<AtomicBool>) -> Self {
        Self {
            os,
            mark,
            pace,
            closing,
            lowered: Vec::new(),
            active: None,
        }
    }

    fn run(mut self, messages: &mpsc::Receiver<Message>) {
        self.lowered = self.read_mark();
        self.restore_leftovers();
        let mut retries = 0;
        loop {
            let message = if retries < RETRIES && self.has_leftovers() {
                match messages.recv_timeout(self.pace.retry) {
                    Ok(message) => message,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        retries += 1;
                        self.restore_leftovers();
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match messages.recv() {
                    Ok(message) => message,
                    Err(mpsc::RecvError) => return,
                }
            };
            match message {
                Message::Begin { id, mode, ended } => {
                    retries = 0;
                    self.restore();
                    self.active = self.apply(mode, &ended).map(|applied| (id, applied));
                }
                Message::End { id } => {
                    retries = 0;
                    // 다른 녹음이 이미 이어받았으면 그 녹음이 한 일은 두고 남은 것만 본다.
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|(active, _)| *active != id)
                    {
                        self.restore_leftovers();
                    } else {
                        self.restore();
                    }
                }
                Message::Finish(done) => {
                    self.restore();
                    let _ = done.send(());
                    return;
                }
                #[cfg(test)]
                Message::Reached(reached) => drop(reached.send(())),
            }
        }
    }

    /// 녹음이 끝났거나 앱이 끝나는 중이다. 새로 멈추거나 낮추지 않는다.
    fn is_over(&self, ended: &AtomicBool) -> bool {
        ended.load(Ordering::SeqCst) || self.closing.load(Ordering::SeqCst)
    }

    fn apply(&mut self, mode: MediaDuringRecording, ended: &AtomicBool) -> Option<Applied> {
        if self.is_over(ended) {
            return None;
        }
        match mode {
            MediaDuringRecording::Keep => None,
            MediaDuringRecording::Pause => self
                .pause(ended)
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "media not paused");
                    None
                })
                .map(Applied::Paused),
            MediaDuringRecording::LowerVolume => self
                .lower(ended)
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "volume not lowered");
                    None
                })
                .map(Applied::Lowered),
        }
    }

    /// 진행 중인 녹음에 한 일을 되돌리고, 앞에서 되돌리지 못한 볼륨도 다시 본다.
    fn restore(&mut self) {
        if let Some((_, Applied::Paused(app))) = self.active.take()
            && let Err(error) = self.resume(&app)
        {
            tracing::warn!(%error, "media not resumed");
        }
        self.restore_leftovers();
    }

    // --- 일시 정지 ---

    /// 재생 중이면 멈추고, 멈춘 것을 확인했을 때만 그 앱을 준다. 재생 중이 아니거나 앱을 알 수 없으면 명령을 보내지
    /// 않는다 — 나중에 같은 것인지 확인할 수 없는 것은 멈추지도 않는다.
    fn pause(&self, ended: &AtomicBool) -> Result<Option<PlayingApp>, MediaError> {
        let now = self.os.now_playing()?;
        let Some(app) = now.app.filter(|_| now.playing) else {
            return Ok(None);
        };
        // 읽는 사이 녹음이나 앱이 끝났으면 멈출 까닭이 없다.
        if self.is_over(ended) {
            return Ok(None);
        }
        self.os.pause()?;
        if self.confirmed(&app, false) {
            tracing::info!("media paused while recording");
            Ok(Some(app))
        } else {
            tracing::warn!("media pause not confirmed; it will not be resumed");
            Ok(None)
        }
    }

    /// 우리가 멈춘 앱이 아직 현재 미디어이고 멈춰 있을 때만 다시 튼다. 재생 중이면 사용자가 다시 튼 것이고, 다른 앱이면
    /// 재생 명령이 원래 멈춰 있던 것을 틀게 된다. 틀었으면 재생으로 바뀔 때까지 본다 — 곧바로 이어진 녹음의 적용이 아직
    /// 멈춰 있는 상태를 읽고 지나치지 않게.
    fn resume(&self, app: &PlayingApp) -> Result<(), MediaError> {
        let now = self.os.now_playing()?;
        if now.playing || now.app.as_ref() != Some(app) {
            tracing::info!("media left as it is; it changed while recording");
            return Ok(());
        }
        self.os.play()?;
        let confirmed = self.confirmed(app, true);
        tracing::info!(confirmed, "media resumed after recording");
        Ok(())
    }

    /// `app` 의 재생 여부가 `playing` 이 될 때까지 본다. 읽기 실패는 아직 모르는 것으로 본다.
    fn confirmed(&self, app: &PlayingApp, playing: bool) -> bool {
        let deadline = Instant::now() + self.pace.confirm;
        loop {
            if let Ok(now) = self.os.now_playing()
                && now.playing == playing
                && now.app.as_ref() == Some(app)
            {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(self.pace.step);
        }
    }

    // --- 볼륨 낮추기 ---

    /// 기본 출력 장치의 볼륨을 낮추고 그 장치를 준다. 볼륨을 쓸 수 없는 장치, 음소거, 이미 0 이면 아무것도 하지 않는다.
    ///
    /// 표시를 먼저 쓴다: 낮춘 뒤에 쓰면 그 사이 앱이 죽었을 때 볼륨이 작은 채로 남는다. 표시를 쓰지 못하면 낮추지 않는다.
    fn lower(&mut self, ended: &AtomicBool) -> Result<Option<String>, MediaError> {
        let Some(level) = self
            .os
            .default_output()?
            .filter(|level| !level.muted && level.volume > 0.0)
        else {
            return Ok(None);
        };
        let uid = level.uid;
        // 앞에서 낮추고 되돌리지 못한 장치다. 다시 낮추지 않고(낮춘 값이 원래 값이 된다) 이 녹음이 이어받아 되돌린다.
        if self.lowered.iter().any(|entry| entry.uid == uid) {
            return Ok(Some(uid));
        }
        let target = level.volume * LOWERED;
        self.lowered.push(Lowered {
            uid: uid.clone(),
            original: level.volume,
            lowered: target,
            read: target,
            moving: true,
        });
        if let Err(error) = self.write_mark() {
            tracing::warn!(%error, "lowered volume mark not written; volume left as it is");
            self.lowered.pop();
            return Ok(None);
        }
        if let Err(error) = self.os.set_output_volume(&uid, target) {
            self.lowered.pop();
            self.save_mark();
            return Err(error);
        }
        tracing::info!("output volume lowered while recording");
        let read = self.watch_volume(&uid, |_| self.is_over(ended));
        // 자리를 잡기 전에 끝났으면 `moving` 인 채로 바로 되돌린다.
        if !self.is_over(ended)
            && let Some(entry) = self.lowered.last_mut()
        {
            entry.moving = false;
            // 반올림이라기에는 먼 값은 그 사이 사용자가 바꾼 것이거나 아직 움직이는 중인 값이라 기억하지 않는다.
            if let Some(read) = read.filter(|read| (read - target).abs() <= ROUNDING)
                && read != target
            {
                entry.read = read;
                self.save_mark();
            }
        }
        Ok(Some(uid))
    }

    /// 볼륨을 쓴 뒤 값이 자리를 잡을 때까지 다시 읽어 마지막 값을 준다. `enough` 가 참이면 그만 본다. 읽지 못하면 `None`.
    fn watch_volume(&self, uid: &str, enough: impl Fn(f32) -> bool) -> Option<f32> {
        let mut last = None;
        let mut same = 0;
        for read in 1..=MAX_READS {
            let now = self.os.output_volume(uid).ok().flatten()?;
            same = if last == Some(now) { same + 1 } else { 1 };
            last = Some(now);
            if same >= STEADY_READS || read == MAX_READS || enough(now) {
                break;
            }
            std::thread::sleep(self.pace.step);
        }
        last
    }

    /// 지금 녹음이 낮춰 둔 장치. 그 녹음이 끝날 때까지 되돌리지 않는다.
    fn lowered_now(&self) -> Option<&str> {
        match &self.active {
            Some((_, Applied::Lowered(uid))) => Some(uid),
            _ => None,
        }
    }

    fn has_leftovers(&self) -> bool {
        let active = self.lowered_now();
        self.lowered.iter().any(|l| Some(l.uid.as_str()) != active)
    }

    /// 지금 녹음의 것이 아닌 낮춘 볼륨을 되돌린다. 장치가 지금 없거나 쓰지 못했으면 표시를 남겨 다음 번(몇 초 동안의 다시
    /// 시도, 다음 녹음의 시작과 끝, 앱의 끝, 다음 시작)에 다시 본다. 남은 것이 없으면 OS 를 부르지 않는다.
    fn restore_leftovers(&mut self) {
        if !self.has_leftovers() {
            return;
        }
        let active = self.lowered_now().map(str::to_owned);
        let mut kept = Vec::new();
        for mut entry in std::mem::take(&mut self.lowered) {
            if Some(&entry.uid) != active.as_ref() {
                match self.restore_volume(&entry) {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(error) => tracing::warn!(%error, "output volume not restored"),
                }
                // 다음에 볼 때는 자리를 잡은 뒤다.
                entry.moving = false;
            }
            kept.push(entry);
        }
        self.lowered = kept;
        self.save_mark();
    }

    /// 지금 값이 우리가 낮춘 것이면 되돌린다. 다르면 사용자가 바꾼 것이라 둔다. 더 볼 것이 없으면 `true`.
    fn restore_volume(&self, entry: &Lowered) -> Result<bool, MediaError> {
        let Some(now) = self.os.output_volume(&entry.uid)? else {
            return Ok(false);
        };
        if !entry.is_ours(now) {
            tracing::info!("output volume left as it is; it changed while recording");
            return Ok(true);
        }
        self.os.set_output_volume(&entry.uid, entry.original)?;
        // 들어갈 때까지 본다. 곧바로 이어진 녹음이 아직 낮은 값을 원래 값으로 기억하지 않게.
        let back = |now| same_volume(now, entry.original);
        let restored = self
            .watch_volume(&entry.uid, back)
            .is_some_and(|now| back(now) || !entry.is_ours(now));
        if restored {
            tracing::info!("output volume restored");
        }
        Ok(restored)
    }

    // --- 표시 파일 ---

    /// 읽지 못하거나 값이 범위 밖인 표시(깨짐)는 지운다 — 되돌릴 값을 알 수 없다.
    fn read_mark(&self) -> Vec<Lowered> {
        let bytes = match std::fs::read(&self.mark) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "lowered volume mark not read");
                return Vec::new();
            }
        };
        match serde_json::from_slice::<Vec<Lowered>>(&bytes) {
            Ok(entries) if entries.iter().all(Lowered::is_valid) => entries,
            _ => {
                tracing::warn!("lowered volume mark not understood; removed");
                let _ = std::fs::remove_file(&self.mark);
                Vec::new()
            }
        }
    }

    fn write_mark(&self) -> io::Result<()> {
        if self.lowered.is_empty() {
            return match std::fs::remove_file(&self.mark) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let temp = self.mark.with_extension("json.tmp");
        let bytes = serde_json::to_vec(&self.lowered).map_err(io::Error::other)?;
        std::fs::write(&temp, bytes)?;
        std::fs::rename(temp, &self.mark)
    }

    fn save_mark(&self) {
        if let Err(error) = self.write_mark() {
            tracing::warn!(%error, "lowered volume mark not saved");
        }
    }
}

fn same_volume(a: f32, b: f32) -> bool {
    (a - b).abs() <= SAME_VOLUME
}

#[cfg(test)]
pub(crate) mod tests;
