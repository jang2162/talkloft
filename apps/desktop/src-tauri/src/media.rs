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

/// 명령을 보낸 뒤 상태가 바뀌었는지 볼 시간과 간격.
#[derive(Clone, Copy, Debug)]
struct Confirm {
    limit: Duration,
    step: Duration,
}

const CONFIRM: Confirm = Confirm {
    limit: Duration::from_millis(1500),
    step: Duration::from_millis(30),
};

/// 낮춘 볼륨의 표시가 있는 파일(데이터 폴더).
pub const MARK_FILE: &str = "lowered-volume.json";

/// 낮춘 장치 하나. 앱이 되돌리지 못하고 끝나도 다음 시작 때 되돌리려고 파일로 남긴다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Lowered {
    uid: String,
    original: f32,
    lowered: f32,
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
}

impl RecordingMedia {
    /// 작업 스레드를 띄운다. 먼저 `mark` 에 남은 표시(앞 실행이 되돌리지 못한 볼륨)를 처리한다. 표시가 없고 설정이
    /// `keep` 이면 OS 를 부르지 않는다.
    pub fn start(os: Box<dyn MediaOs>, mark: PathBuf) -> Arc<Self> {
        Self::start_with(os, mark, CONFIRM)
    }

    fn start_with(os: Box<dyn MediaOs>, mark: PathBuf, confirm: Confirm) -> Arc<Self> {
        let (worker, messages) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("talkloft-media".into())
            .spawn(move || Worker::new(os, mark, confirm).run(&messages));
        if let Err(error) = spawned {
            // 받는 쪽이 없으면 보낸 것은 버려진다 — 미디어를 건드리지 않을 뿐이다.
            tracing::warn!(%error, "media worker not started");
        }
        Arc::new(Self {
            worker,
            next: AtomicU64::new(0),
        })
    }

    /// 녹음이 시작됐다. 돌려준 것을 버리면 끝난 것이다. `keep` 이면 할 일이 없다.
    fn begin(&self, mode: MediaDuringRecording) -> Option<MediaHold> {
        if mode == MediaDuringRecording::Keep {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let ended = Arc::new(AtomicBool::new(false));
        let _ = self.worker.send(Message::Begin {
            id,
            mode,
            ended: Arc::clone(&ended),
        });
        Some(MediaHold {
            id,
            ended,
            worker: self.worker.clone(),
        })
    }

    /// 앱이 끝난다: 아직 되돌리지 않은 것을 되돌린다. `limit` 까지 기다린다.
    pub fn finish(&self, limit: Duration) {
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
/// 받아쓰기(명령 방식·다시 말하기 포함)와 플레이그라운드 녹음이 이것으로 시작한다. 음량 확인은 쓰지 않는다.
pub fn record(
    media: &RecordingMedia,
    mode: MediaDuringRecording,
    open: impl FnOnce() -> Result<Arc<dyn Recording>, NotStarted>,
) -> Result<Arc<dyn Recording>, NotStarted> {
    let recording = open()?;
    Ok(match media.begin(mode) {
        Some(hold) => crate::dictation::hold_while_recording(recording, hold),
        None => recording,
    })
}

// --- 작업 스레드 ------------------------------------------------------------------------------

/// 진행 중인 녹음에 한 일.
enum Applied {
    /// 우리가 멈춘 것을 확인한 앱.
    Paused(PlayingApp),
    /// 볼륨을 낮췄다. 되돌릴 값은 [`Worker::lowered`] 에 있다.
    Lowered,
}

struct Worker {
    os: Box<dyn MediaOs>,
    mark: PathBuf,
    confirm: Confirm,
    /// 낮췄고 아직 되돌리지 않은 장치. 표시 파일과 같다. 보통 많아야 하나이고, 녹음 중에 뽑은 장치가 남으면 늘어난다.
    lowered: Vec<Lowered>,
    active: Option<(u64, Applied)>,
}

impl Worker {
    fn new(os: Box<dyn MediaOs>, mark: PathBuf, confirm: Confirm) -> Self {
        Self {
            os,
            mark,
            confirm,
            lowered: Vec::new(),
            active: None,
        }
    }

    fn run(mut self, messages: &mpsc::Receiver<Message>) {
        self.lowered = self.read_mark();
        self.restore_volumes();
        for message in messages {
            match message {
                Message::Begin { id, mode, ended } => {
                    self.restore();
                    self.active = self.apply(mode, &ended).map(|applied| (id, applied));
                }
                Message::End { id } => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|(active, _)| *active == id)
                    {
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

    fn apply(&mut self, mode: MediaDuringRecording, ended: &AtomicBool) -> Option<Applied> {
        if ended.load(Ordering::SeqCst) {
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
                .lower()
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "volume not lowered");
                    false
                })
                .then_some(Applied::Lowered),
        }
    }

    fn restore(&mut self) {
        match self.active.take() {
            None => {}
            Some((_, Applied::Paused(app))) => {
                if let Err(error) = self.resume(&app) {
                    tracing::warn!(%error, "media not resumed");
                }
            }
            Some((_, Applied::Lowered)) => self.restore_volumes(),
        }
    }

    // --- 일시 정지 ---

    /// 재생 중이면 멈추고, 멈춘 것을 확인했을 때만 그 앱을 준다. 재생 중이 아니거나 앱을 알 수 없으면 명령을 보내지
    /// 않는다 — 나중에 같은 것인지 확인할 수 없는 것은 멈추지도 않는다.
    fn pause(&self, ended: &AtomicBool) -> Result<Option<PlayingApp>, MediaError> {
        let now = self.os.now_playing()?;
        let Some(app) = now.app.filter(|_| now.playing) else {
            return Ok(None);
        };
        // 읽는 사이 녹음이 끝났으면 멈출 까닭이 없다.
        if ended.load(Ordering::SeqCst) {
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
        let deadline = Instant::now() + self.confirm.limit;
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
            std::thread::sleep(self.confirm.step);
        }
    }

    // --- 볼륨 낮추기 ---

    /// 기본 출력 장치의 볼륨을 낮춘다. 낮췄으면 `true`. 볼륨을 쓸 수 없는 장치, 음소거, 이미 0 이면 아무것도 하지 않는다.
    ///
    /// 표시를 먼저 쓴다: 낮춘 뒤에 쓰면 그 사이 앱이 죽었을 때 볼륨이 작은 채로 남는다. 표시를 쓰지 못하면 낮추지 않는다.
    fn lower(&mut self) -> Result<bool, MediaError> {
        // 앞에서 되돌리지 못한 장치가 다시 연결됐으면 먼저 되돌린다. 낮춘 값을 원래 값으로 기억하지 않게.
        self.restore_volumes();
        let Some(level) = self
            .os
            .default_output()?
            .filter(|level| !level.muted && level.volume > 0.0)
        else {
            return Ok(false);
        };
        if self.lowered.iter().any(|l| l.uid == level.uid) {
            return Ok(false);
        }
        self.lowered.push(Lowered {
            uid: level.uid.clone(),
            original: level.volume,
            lowered: level.volume * LOWERED,
        });
        if let Err(error) = self.write_mark() {
            tracing::warn!(%error, "lowered volume mark not written; volume left as it is");
            self.lowered.pop();
            return Ok(false);
        }
        if let Err(error) = self
            .os
            .set_output_volume(&level.uid, level.volume * LOWERED)
        {
            self.lowered.pop();
            self.save_mark();
            return Err(error);
        }
        // 장치가 반올림했으면 실제로 들어간 값을 기억한다. 아직 옛 값이 읽히면 넣은 값을 그대로 둔다.
        if let Ok(Some(now)) = self.os.output_volume(&level.uid)
            && !same_volume(now, level.volume)
            && let Some(last) = self.lowered.last_mut()
            && last.lowered != now
        {
            last.lowered = now;
            self.save_mark();
        }
        tracing::info!("output volume lowered while recording");
        Ok(true)
    }

    /// 낮춘 장치마다 지금 값이 우리가 낮춘 값이면 되돌린다. 다르면 사용자가 바꾼 것이라 둔다. 장치가 지금 없거나 쓰지
    /// 못했으면 표시를 남겨 다음 번(다음 낮추기, 다음 시작)에 다시 본다.
    fn restore_volumes(&mut self) {
        if self.lowered.is_empty() {
            return;
        }
        let os = &self.os;
        self.lowered.retain(|entry| {
            let restored = os.output_volume(&entry.uid).and_then(|now| match now {
                None => Ok(false),
                Some(now) if same_volume(now, entry.lowered) => {
                    os.set_output_volume(&entry.uid, entry.original).map(|()| {
                        tracing::info!("output volume restored");
                        true
                    })
                }
                Some(_) => {
                    tracing::info!("output volume left as it is; it changed while recording");
                    Ok(true)
                }
            });
            match restored {
                Ok(done) => !done,
                Err(error) => {
                    tracing::warn!(%error, "output volume not restored");
                    true
                }
            }
        });
        self.save_mark();
    }

    // --- 표시 파일 ---

    /// 읽지 못하는 표시(깨짐)는 지운다 — 되돌릴 값을 알 수 없다.
    fn read_mark(&self) -> Vec<Lowered> {
        let bytes = match std::fs::read(&self.mark) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "lowered volume mark not read");
                return Vec::new();
            }
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "lowered volume mark not understood; removed");
            let _ = std::fs::remove_file(&self.mark);
            Vec::new()
        })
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
