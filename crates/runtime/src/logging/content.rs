//! 내용 디버그 모드 (logging.md 「내용 디버그 모드」).
//!
//! 내용은 [`ContentLog::record`] 로만 `content-YYYYMMDD.log` 에 닿는다. 이 파일은 `tracing` 구독자에 걸려
//! 있지 않으므로 어느 로그 매크로로도 여기에 쓸 수 없고, 거꾸로 여기 쓴 내용은 일반 로그로 가지 않는다.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use jiff::Timestamp;
use talkloft_core::Sensitive;
use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};

use super::file::DailyFile;
use super::{Clock, retention};

/// 내용 디버그 로그. 복제해 나눠 쓰고, 마지막 복제가 버려질 때 남은 줄을 쓰고 닫는다.
#[derive(Clone)]
pub struct ContentLog {
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    clock: Arc<dyn Clock>,
    /// 날짜 교체 때 내용 로그를 지우는 쪽([`Self::pruner`])과 나눠 갖는다.
    until: Arc<Mutex<Option<Timestamp>>>,
    /// 처음 기록할 때 연다. 모드를 한 번도 켜지 않으면 파일도 쓰기 스레드도 생기지 않는다.
    writer: Mutex<Option<(NonBlocking, WorkerGuard)>>,
    /// 파일을 못 열었다고 이미 경고했다. 여는 것은 기록마다 다시 해 보지만 경고는 한 번만 남긴다 — 켜져 있는 동안
    /// 발화마다 같은 경고가 쌓여 다른 줄을 묻지 않게 한다.
    open_warned: AtomicBool,
}

impl ContentLog {
    pub(crate) fn new(dir: &Path, clock: Arc<dyn Clock>, until: Option<Timestamp>) -> Self {
        Self {
            inner: Arc::new(Inner {
                dir: dir.to_owned(),
                clock,
                until: Arc::new(Mutex::new(until)),
                writer: Mutex::new(None),
                open_warned: AtomicBool::new(false),
            }),
        }
    }

    /// 끝나는 시각이 아직 오지 않았다.
    pub fn is_active(&self) -> bool {
        self.until()
            .is_some_and(|until| until > self.inner.clock.now().timestamp())
    }

    /// 끝나는 시각. 설정을 다시 읽으면 [`super::Logging::apply_config`] 가 새 값을 넣는다.
    pub fn until(&self) -> Option<Timestamp> {
        *self
            .inner
            .until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_until(&self, until: Option<Timestamp>) {
        *self
            .inner
            .until
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = until;
    }

    /// 모드가 켜져 있으면 내용 한 건을 JSON 한 줄로 쓴다. 꺼져 있으면 버린다.
    ///
    /// `label` 은 단계 이름(`stt`, `replaced`, `llm_request` 등)처럼 내용이 아닌 값만 넣는다. 창 제목·클립보드·
    /// API 키는 이 모드에서도 넣지 않는다(logging.md).
    pub fn record(&self, utterance: impl fmt::Display, label: &str, text: &Sensitive<String>) {
        let now = self.inner.clock.now().timestamp();
        if !self.until().is_some_and(|until| until > now) {
            return;
        }
        let line = serde_json::json!({
            "at": now.to_string(),
            "utterance": utterance.to_string(),
            "label": label,
            "text": text.expose(),
        });
        let mut writer = self
            .inner
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if writer.is_none() {
            // 파일을 못 열면 이번 기록은 버린다. 내용을 대신 일반 로그에 남기는 길은 두지 않는다.
            let Ok(file) = DailyFile::open(
                &self.inner.dir,
                "content",
                self.inner.clock.clone(),
                Box::new(|_: &Path, _: &Path, _| {}),
            ) else {
                if !self.inner.open_warned.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        "내용 디버그 로그 파일을 열 수 없다. 켜져 있는 동안 내용 기록은 버린다"
                    );
                }
                return;
            };
            *writer = Some(
                NonBlockingBuilder::default()
                    .thread_name("talkloft-content-log")
                    .finish(file),
            );
        }
        if let Some((writer, _)) = writer.as_mut() {
            let _ = writeln!(writer, "{line}");
        }
    }

    /// 꺼진 지 24시간이 지난 내용 로그를 지운다. 로그를 걸 때와 날짜가 바뀔 때 저절로 돌고, 오래 켜 두는
    /// 앱은 주기적으로 불러도 된다.
    pub fn prune(&self) {
        (self.pruner())();
    }

    /// [`Self::prune`] 과 같은 일을 하되 이 로그를 붙잡지 않는다. 일반 로그 쓰기 스레드에 넘긴다 — 이 로그를
    /// 통째로 넘기면 마지막 해제가 그 스레드로 밀려 남은 줄을 언제 쓰는지 정해지지 않는다.
    pub(crate) fn pruner(&self) -> impl Fn() + Send + 'static {
        let dir = self.inner.dir.clone();
        let clock = self.inner.clock.clone();
        let until = self.inner.until.clone();
        move || {
            let until = *until.lock().unwrap_or_else(PoisonError::into_inner);
            let now = clock.now();
            let _ = retention::prune_content_logs(&dir, now.timestamp(), now.date(), until);
        }
    }
}

impl fmt::Debug for ContentLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentLog")
            .field("until", &self.until())
            .finish_non_exhaustive()
    }
}
