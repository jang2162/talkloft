//! 모델 파일 저장 위치, 받기·이어받기·sha256 검증(models.md 「받기」·「저장과 정리」, D-22).
//!
//! 네트워크는 [`ModelStore::download`] 를 부를 때만 쓴다(구현 안내 규칙 11). 받은 파일은 크기와 sha256 이
//! 카탈로그와 같아야 원래 이름이 된다(규칙 12). 그 전까지는 `<filename>.part` 로만 있다.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::blocking::Client;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use crate::catalog::{CatalogModel, ModelFile};

/// 데이터 폴더(config.md 「위치」). 모델은 그 아래 `models/` 에 둔다. 앱과 CLI 가 같은 폴더를 쓴다.
pub fn default_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    return dirs::data_dir().map(|dir| dir.join("talkloft").join("data"));
    #[cfg(not(target_os = "macos"))]
    return dirs::data_local_dir().map(|dir| dir.join("talkloft"));
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("unknown model: {0}")]
    UnknownModel(String),
    #[error("model {model} has no {quant} file (available: {available})")]
    UnknownQuant {
        model: String,
        quant: String,
        available: String,
    },
    #[error("not enough disk space: need {needed} bytes, {available} available")]
    InsufficientSpace { needed: u64, available: u64 },
    #[error("{url} answered HTTP {status}")]
    Http { status: u16, url: String },
    #[error("download from {url} failed: {message}")]
    Network { url: String, message: String },
    #[error("{file} failed verification: {reason}")]
    Verification { file: String, reason: String },
    #[error("{model} {quant} has no verification record matching the catalog; run `talkloft models verify {model}` or `talkloft models download {model}`")]
    Unverified { model: String, quant: String },
    #[error("{0} is already being downloaded by another process")]
    Busy(String),
    #[error("download was cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// 받기 설정. 기본값은 models.md 「받기」 의 값이다.
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    /// 기본 주소. 파일 주소는 `{base_url}/{repo}/resolve/{revision}/{filename}`.
    pub base_url: String,
    /// 설정 `models.mirrors`. Hugging Face 가 실패한 뒤에만 차례로 시도하고, 검증은 같다.
    /// 파일 주소는 `{mirror}/{repo}/{revision}/{filename}` (Handy 미러와 같은 정적 배치).
    pub mirrors: Vec<String>,
    /// 이 시간 동안 데이터가 하나도 오지 않으면 끊고 다시 시도한다.
    pub stall_timeout: Duration,
    /// 데이터를 하나도 받지 못한 시도가 연달아 이만큼이면 그 주소를 포기한다.
    pub max_attempts: u32,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            base_url: "https://huggingface.co".to_string(),
            mirrors: Vec::new(),
            stall_timeout: Duration::from_secs(30),
            max_attempts: 3,
            cancel: None,
        }
    }
}

/// 진행 상황. 콜백은 받는 스레드에서 불리므로 오래 막지 않는다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadEvent {
    /// 한 주소에서 받기 시작함. `resumed_from` 은 이미 `.part` 에 있던 바이트 수.
    Started {
        url: String,
        total: u64,
        resumed_from: u64,
    },
    Progress {
        downloaded: u64,
        total: u64,
    },
    /// 연결이 끊기거나 멈춰 다시 시도함.
    Retrying {
        attempt: u32,
        reason: String,
    },
    /// 다 받아 sha256 을 계산함.
    Verifying,
    /// 검증에 실패해 처음부터 한 번 더 받음.
    Redownloading {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub sha256: String,
    /// 이미 받아 둔 파일이 검증을 통과해 받지 않았음.
    pub already_present: bool,
    /// 이어받기를 시작한 위치(바이트). 처음부터 받았으면 0.
    pub resumed_from: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    Ok,
    Missing,
    Mismatch { reason: String },
}

/// 로컬 상태(목록 표시용, 해시는 계산하지 않음).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalState {
    Missing,
    /// `.part` 만 있음.
    Partial {
        bytes: u64,
    },
    /// 원래 이름의 파일이 있음. `verified` 는 검증 기록이 지금 카탈로그의 sha256·크기와 맞는가다
    /// ([`ModelStore::verified_sha256`]). 해시를 다시 계산하지는 않는다.
    Present {
        bytes: u64,
        verified: bool,
    },
}

/// 받기·검증이 sha256 을 확인한 파일 옆에 남기는 기록(`<filename>.verified`).
///
/// 규칙 12: 같은 이름·크기여도 sha256 을 확인하기 전에는 쓰지 않는다. 카탈로그 리비전이 바뀌어 같은 이름·
/// 크기의 다른 파일이 되었거나, 사용자가 같은 이름으로 넣은 파일을 검증된 것으로 올리면 안 된다. 올릴 때마다
/// 2 GB 를 해시하지 않으려고, 확인한 sha256 을 기록해 두고 올릴 때는 그 기록을 카탈로그와 비교한다.
#[derive(Debug, Serialize, Deserialize)]
struct VerificationRecord {
    sha256: String,
    size_bytes: u64,
}

/// 데이터 폴더의 `models/<id>/<filename>`.
#[derive(Debug, Clone)]
pub struct ModelStore {
    models_dir: PathBuf,
}

impl ModelStore {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            models_dir: data_dir.as_ref().join("models"),
        }
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn file_path(&self, model: &CatalogModel, file: &ModelFile) -> PathBuf {
        self.models_dir.join(&model.id).join(&file.filename)
    }

    fn part_path(&self, model: &CatalogModel, file: &ModelFile) -> PathBuf {
        self.models_dir
            .join(&model.id)
            .join(format!("{}.part", file.filename))
    }

    fn record_path(&self, model: &CatalogModel, file: &ModelFile) -> PathBuf {
        self.models_dir
            .join(&model.id)
            .join(format!("{}.verified", file.filename))
    }

    /// 검증 기록이 있고, 그 sha256·크기가 지금 카탈로그와 같고, 파일 크기도 같으면 그 sha256(소문자).
    /// 그 밖에는 `None`: 올리기 전에 `talkloft models verify` 나 `download` 로 다시 확인해야 한다.
    pub fn verified_sha256(&self, model: &CatalogModel, file: &ModelFile) -> Option<String> {
        let size = fs::metadata(self.file_path(model, file)).ok()?.len();
        let record: VerificationRecord =
            serde_json::from_slice(&fs::read(self.record_path(model, file)).ok()?).ok()?;
        let sha256 = record.sha256.to_ascii_lowercase();
        (sha256 == file.sha256.to_ascii_lowercase()
            && record.size_bytes == file.size_bytes
            && size == file.size_bytes)
            .then_some(sha256)
    }

    /// `sha256` 은 방금 이 파일에서 계산해 카탈로그와 맞춘 값이어야 한다.
    pub(crate) fn record_verified(
        &self,
        model: &CatalogModel,
        file: &ModelFile,
        sha256: &str,
    ) -> io::Result<()> {
        let path = self.record_path(model, file);
        let tmp = path.with_extension("verified.tmp");
        let record = VerificationRecord {
            sha256: sha256.to_ascii_lowercase(),
            size_bytes: file.size_bytes,
        };
        fs::write(&tmp, serde_json::to_vec(&record).map_err(io::Error::other)?)?;
        fs::rename(tmp, path)
    }

    fn clear_verified(&self, model: &CatalogModel, file: &ModelFile) -> io::Result<()> {
        match fs::remove_file(self.record_path(model, file)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    pub fn local_state(&self, model: &CatalogModel, file: &ModelFile) -> LocalState {
        if let Ok(meta) = fs::metadata(self.file_path(model, file)) {
            return LocalState::Present {
                bytes: meta.len(),
                verified: self.verified_sha256(model, file).is_some(),
            };
        }
        match fs::metadata(self.part_path(model, file)) {
            Ok(meta) => LocalState::Partial { bytes: meta.len() },
            Err(_) => LocalState::Missing,
        }
    }

    /// 받은 파일의 크기와 sha256 을 다시 확인하고 검증 기록을 새로 쓰거나 지운다(`talkloft models verify`).
    pub fn verify(
        &self,
        model: &CatalogModel,
        file: &ModelFile,
    ) -> Result<VerifyOutcome, ModelError> {
        let path = self.file_path(model, file);
        if !path.exists() {
            self.clear_verified(model, file)?;
            return Ok(VerifyOutcome::Missing);
        }
        Ok(match check_file(&path, file)? {
            Ok(sha256) => {
                self.record_verified(model, file, &sha256)?;
                VerifyOutcome::Ok
            }
            Err(reason) => {
                self.clear_verified(model, file)?;
                VerifyOutcome::Mismatch { reason }
            }
        })
    }

    /// 받고 검증한다. 이미 받아 둔 파일이 검증을 통과하면 받지 않는다.
    ///
    /// 크기·sha256 이 다르면 `.part` 를 지우고 처음부터 한 번 더 받고, 또 다르면 오류다. 취소하거나
    /// 연결 오류로 끝나면 `.part` 를 남겨 다음 호출이 이어받는다.
    pub fn download(
        &self,
        model: &CatalogModel,
        file: &ModelFile,
        options: &DownloadOptions,
        on_event: &mut dyn FnMut(DownloadEvent),
    ) -> Result<Downloaded, ModelError> {
        let path = self.file_path(model, file);
        let part = self.part_path(model, file);
        fs::create_dir_all(path.parent().expect("model file has a parent"))?;

        if path.exists() {
            on_event(DownloadEvent::Verifying);
            match check_file(&path, file)? {
                Ok(sha256) => {
                    self.record_verified(model, file, &sha256)?;
                    return Ok(Downloaded {
                        path,
                        size_bytes: file.size_bytes,
                        sha256,
                        already_present: true,
                        resumed_from: 0,
                    });
                }
                Err(reason) => {
                    warn!(model = %model.id, quant = %file.quant, %reason, "downloaded model failed verification; downloading it again");
                    self.clear_verified(model, file)?;
                    fs::remove_file(&path)?;
                }
            }
        }
        // 원래 이름의 파일이 없으면 남은 기록은 낡은 것이다.
        self.clear_verified(model, file)?;

        // 앱과 CLI 가 같은 파일을 동시에 받지 않게 잠근다. 잠금은 `.part` 와 따로 둔다: `.part` 는
        // 받는 중에 지우고 다시 만들 수 있다.
        let lock_path = self
            .models_dir
            .join(&model.id)
            .join(format!("{}.lock", file.filename));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(ModelError::Busy(file.filename.clone()))
            }
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let result = self.download_locked(model, file, &path, &part, options, on_event);
        drop(lock);
        let _ = fs::remove_file(&lock_path);
        result
    }

    fn download_locked(
        &self,
        model: &CatalogModel,
        file: &ModelFile,
        path: &Path,
        part: &Path,
        options: &DownloadOptions,
        on_event: &mut dyn FnMut(DownloadEvent),
    ) -> Result<Downloaded, ModelError> {
        let resumed_from = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        let remaining = file.size_bytes.saturating_sub(resumed_from);
        let available = fs4::available_space(&self.models_dir)?;
        check_space(remaining, available)?;

        let client = Client::builder()
            .user_agent(concat!("talkloft/", env!("CARGO_PKG_VERSION")))
            // blocking 클라이언트의 timeout 은 연결과 읽기 한 번마다 걸린다. 전체 시간 제한이 아니다.
            .timeout(options.stall_timeout)
            .connect_timeout(options.stall_timeout)
            .build()
            .map_err(|e| ModelError::Network {
                url: options.base_url.clone(),
                message: e.to_string(),
            })?;
        let urls = urls(model, file, options);
        info!(model = %model.id, quant = %file.quant, size_bytes = file.size_bytes, resumed_from, "downloading model");

        for round in 0..2 {
            fetch(&client, &urls, part, file.size_bytes, options, on_event)?;
            on_event(DownloadEvent::Verifying);
            match check_file(part, file)? {
                Ok(sha256) => {
                    fs::rename(part, path)?;
                    self.record_verified(model, file, &sha256)?;
                    info!(model = %model.id, quant = %file.quant, "model downloaded and verified");
                    return Ok(Downloaded {
                        path: path.to_path_buf(),
                        size_bytes: file.size_bytes,
                        sha256,
                        already_present: false,
                        resumed_from,
                    });
                }
                Err(reason) => {
                    fs::remove_file(part)?;
                    warn!(model = %model.id, quant = %file.quant, %reason, round, "downloaded model failed verification");
                    if round == 1 {
                        return Err(ModelError::Verification {
                            file: file.filename.clone(),
                            reason,
                        });
                    }
                    on_event(DownloadEvent::Redownloading { reason });
                }
            }
        }
        unreachable!("the second round returns")
    }
}

/// models.md: 디스크 여유가 받을 크기 × 1.1 이상이어야 한다. 이어받기면 남은 크기로 잰다.
fn check_space(needed: u64, available: u64) -> Result<(), ModelError> {
    let with_margin = needed.saturating_add(needed / 10);
    if available < with_margin {
        return Err(ModelError::InsufficientSpace {
            needed: with_margin,
            available,
        });
    }
    Ok(())
}

fn urls(model: &CatalogModel, file: &ModelFile, options: &DownloadOptions) -> Vec<String> {
    let base = options.base_url.trim_end_matches('/');
    let mut urls = vec![format!(
        "{base}/{}/resolve/{}/{}",
        model.repo, model.revision, file.filename
    )];
    urls.extend(options.mirrors.iter().map(|mirror| {
        format!(
            "{}/{}/{}/{}",
            mirror.trim_end_matches('/'),
            model.repo,
            model.revision,
            file.filename
        )
    }));
    urls
}

/// 주소를 차례로 시도해 `.part` 를 `total` 바이트까지 채운다. 한 주소에서 데이터 없이 실패한 시도가
/// 연달아 `max_attempts` 번이면 다음 주소로 간다. 4xx(429 제외)는 다시 시도해도 같으므로 바로 넘어간다.
fn fetch(
    client: &Client,
    urls: &[String],
    part: &Path,
    total: u64,
    options: &DownloadOptions,
    on_event: &mut dyn FnMut(DownloadEvent),
) -> Result<(), ModelError> {
    let mut last_error = None;
    for url in urls {
        let mut failures = 0;
        loop {
            check_cancel(options)?;
            match fetch_once(client, url, part, total, options, on_event) {
                Ok(()) => return Ok(()),
                Err(Attempt::Fatal(e)) => return Err(e),
                Err(Attempt::GiveUpUrl(e)) => {
                    warn!(url = %url, error = %e, "model source failed");
                    last_error = Some(e);
                    break;
                }
                Err(Attempt::Retry { error, progressed }) => {
                    failures = if progressed { 1 } else { failures + 1 };
                    if failures >= options.max_attempts {
                        warn!(url = %url, error = %error, "model source failed");
                        last_error = Some(error);
                        break;
                    }
                    on_event(DownloadEvent::Retrying {
                        attempt: failures,
                        reason: error.to_string(),
                    });
                }
            }
        }
    }
    Err(last_error.expect("at least one url was tried"))
}

enum Attempt {
    /// 이 주소로 다시 시도한다. `progressed`: 이번 시도에 데이터를 받았음.
    Retry { error: ModelError, progressed: bool },
    /// 이 주소는 포기하고 다음 주소로.
    GiveUpUrl(ModelError),
    /// 받기 전체를 멈춤(취소, 디스크 오류).
    Fatal(ModelError),
}

fn fetch_once(
    client: &Client,
    url: &str,
    part: &Path,
    total: u64,
    options: &DownloadOptions,
    on_event: &mut dyn FnMut(DownloadEvent),
) -> Result<(), Attempt> {
    let fatal = |e: io::Error| Attempt::Fatal(e.into());
    let mut out = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(part)
        .map_err(fatal)?;
    let mut offset = out.seek(SeekFrom::End(0)).map_err(fatal)?;
    if offset >= total {
        // 다 받았거나 넘침: 검증이 판정한다.
        return Ok(());
    }

    let mut request = client.get(url);
    if offset > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().map_err(|e| Attempt::Retry {
        error: network(url, &e),
        progressed: false,
    })?;
    match response.status() {
        StatusCode::PARTIAL_CONTENT if offset > 0 => {}
        StatusCode::OK => {
            // Range 를 무시하고 처음부터 보냄.
            if offset > 0 {
                out.set_len(0).map_err(fatal)?;
                out.seek(SeekFrom::Start(0)).map_err(fatal)?;
                offset = 0;
            }
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            // 서버가 아는 크기보다 `.part` 가 김: 버리고 처음부터.
            out.set_len(0).map_err(fatal)?;
            return Err(Attempt::Retry {
                error: http(url, response.status()),
                progressed: false,
            });
        }
        status if status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS => {
            return Err(Attempt::GiveUpUrl(http(url, status)));
        }
        status => {
            return Err(Attempt::Retry {
                error: http(url, status),
                progressed: false,
            })
        }
    }

    on_event(DownloadEvent::Started {
        url: url.to_string(),
        total,
        resumed_from: offset,
    });
    let start = offset;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if let Err(e) = check_cancel(options) {
            out.flush().map_err(fatal)?;
            return Err(Attempt::Fatal(e));
        }
        let n = match response.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                out.flush().map_err(fatal)?;
                return Err(Attempt::Retry {
                    error: ModelError::Network {
                        url: url.to_string(),
                        message: e.to_string(),
                    },
                    progressed: offset > start,
                });
            }
        };
        out.write_all(&buf[..n]).map_err(fatal)?;
        offset += n as u64;
        on_event(DownloadEvent::Progress {
            downloaded: offset,
            total,
        });
    }
    out.flush().map_err(fatal)?;
    if offset < total {
        return Err(Attempt::Retry {
            error: ModelError::Network {
                url: url.to_string(),
                message: format!("connection closed at {offset} of {total} bytes"),
            },
            progressed: offset > start,
        });
    }
    Ok(())
}

fn check_cancel(options: &DownloadOptions) -> Result<(), ModelError> {
    match &options.cancel {
        Some(cancel) if cancel.load(Ordering::SeqCst) => Err(ModelError::Cancelled),
        _ => Ok(()),
    }
}

fn network(url: &str, error: &reqwest::Error) -> ModelError {
    ModelError::Network {
        url: url.to_string(),
        message: error.to_string(),
    }
}

fn http(url: &str, status: StatusCode) -> ModelError {
    ModelError::Http {
        status: status.as_u16(),
        url: url.to_string(),
    }
}

/// 크기와 sha256 을 확인한다. 맞으면 `Ok(Ok(sha256))`, 다르면 `Ok(Err(사유))`.
fn check_file(path: &Path, file: &ModelFile) -> io::Result<Result<String, String>> {
    let size = fs::metadata(path)?.len();
    if size != file.size_bytes {
        return Ok(Err(format!(
            "size {size} bytes, expected {}",
            file.size_bytes
        )));
    }
    let sha256 = sha256_file(path)?;
    if !sha256.eq_ignore_ascii_case(&file.sha256) {
        return Ok(Err(format!("sha256 {sha256}, expected {}", file.sha256)));
    }
    Ok(Ok(sha256))
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut input = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        match input.read(&mut buf)? {
            0 => break,
            n => hasher.update(&buf[..n]),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_check_wants_ten_percent_headroom() {
        assert!(check_space(1000, 1100).is_ok());
        assert!(matches!(
            check_space(1000, 1099),
            Err(ModelError::InsufficientSpace {
                needed: 1100,
                available: 1099
            })
        ));
        assert!(check_space(0, 0).is_ok());
    }

    #[test]
    fn urls_pin_the_revision_and_put_mirrors_after_hugging_face() {
        let model = crate::catalog::Catalog::builtin()
            .model("whisper-small")
            .unwrap();
        let file = model.file(None).unwrap();
        let options = DownloadOptions {
            mirrors: vec!["https://mirror.example/models/".to_string()],
            ..DownloadOptions::default()
        };
        assert_eq!(
            urls(model, file, &options),
            [
                format!(
                    "https://huggingface.co/handy-computer/whisper-small-gguf/resolve/{}/whisper-small-Q8_0.gguf",
                    model.revision
                ),
                format!(
                    "https://mirror.example/models/handy-computer/whisper-small-gguf/{}/whisper-small-Q8_0.gguf",
                    model.revision
                ),
            ]
        );
    }

    #[test]
    fn models_live_under_the_data_folder() {
        let store = ModelStore::new("/data");
        let model = crate::catalog::Catalog::builtin()
            .model("whisper-small")
            .unwrap();
        assert_eq!(
            store.file_path(model, model.file(None).unwrap()),
            Path::new("/data/models/whisper-small/whisper-small-Q8_0.gguf")
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_data_folder_is_application_support_talkloft_data() {
        let dir = default_data_dir().unwrap();
        assert!(
            dir.ends_with("Library/Application Support/talkloft/data"),
            "{dir:?}"
        );
    }
}
