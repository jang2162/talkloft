//! 모델 받기·이어받기·sha256 검증 시험(models.md 「받기」). 네트워크 대신 로컬 HTTP 서버를 쓴다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use sha2::{Digest, Sha256};
use talkloft_engine::catalog::{CatalogCapabilities, CatalogModel, ModelFile};
use talkloft_engine::models::{
    DownloadEvent, DownloadOptions, LocalState, ModelError, ModelStore, VerifyOutcome,
};

const REPO: &str = "handy-computer/test-model-gguf";
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";
const FILENAME: &str = "test-model-Q8_0.gguf";

fn content() -> Vec<u8> {
    (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn model_for(bytes: &[u8]) -> CatalogModel {
    CatalogModel {
        id: "test-model".into(),
        name: "Test".into(),
        repo: REPO.into(),
        revision: REVISION.into(),
        license: "mit".into(),
        languages: vec!["ko".into()],
        capabilities: CatalogCapabilities {
            vocabulary: true,
            context_prompt: true,
        },
        recommended: None,
        default_quant: "Q8_0".into(),
        files: vec![ModelFile {
            quant: "Q8_0".into(),
            filename: FILENAME.into(),
            size_bytes: bytes.len() as u64,
            sha256: sha256_hex(bytes),
        }],
    }
}

/// 파일에 대한 n 번째 요청(0부터)에 서버가 하는 일.
#[derive(Clone, Copy, Debug)]
enum Behavior {
    /// `Range` 를 지켜 보낸다.
    Serve,
    /// `Range` 를 무시하고 언제나 200 으로 전부 보낸다.
    IgnoreRange,
    /// 본문을 이만큼 보내고 연결을 끊는다.
    CutAfter(usize),
    /// 본문을 이만큼 보내고 한동안 아무것도 보내지 않는다.
    StallAfter(usize),
    /// 실제 파일과 바이트가 다른 본문을 보낸다.
    Corrupt,
    /// 이 상태 코드로 본문 없이 답한다.
    Status(u16),
}

struct Server {
    base: String,
    /// 요청마다의 `Range` 헤더. 없으면 `None`.
    ranges: Arc<Mutex<Vec<Option<String>>>>,
    paths: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// `body` 를 `/{REPO}/resolve/{REVISION}/{FILENAME}`(`mirror` 면 `/{REPO}/{REVISION}/{FILENAME}`)에서
/// 보낸다. n 번째 요청은 `script[n]` 을 따르고, 그 뒤는 마지막 항목을 따른다.
fn serve(body: Vec<u8>, script: Vec<Behavior>, mirror: bool) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let paths = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let expected_path = if mirror {
        format!("/{REPO}/{REVISION}/{FILENAME}")
    } else {
        format!("/{REPO}/resolve/{REVISION}/{FILENAME}")
    };
    {
        let (ranges, paths, stop) = (ranges.clone(), paths.clone(), stop.clone());
        thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                let (body, script, ranges, paths, count, expected_path) = (
                    body.clone(),
                    script.clone(),
                    ranges.clone(),
                    paths.clone(),
                    count.clone(),
                    expected_path.clone(),
                );
                thread::spawn(move || {
                    handle(
                        stream,
                        &body,
                        &script,
                        &ranges,
                        &paths,
                        &count,
                        &expected_path,
                    )
                });
            }
        });
    }
    Server {
        base,
        ranges,
        paths,
        stop,
    }
}

fn handle(
    mut stream: TcpStream,
    body: &[u8],
    script: &[Behavior],
    ranges: &Mutex<Vec<Option<String>>>,
    paths: &Mutex<Vec<String>>,
    count: &AtomicUsize,
    expected_path: &str,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string();
    let mut range = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
    }
    paths.lock().unwrap().push(path.clone());
    if path != expected_path {
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    ranges.lock().unwrap().push(range.clone());
    let n = count.fetch_add(1, Ordering::SeqCst);
    let behavior = script[n.min(script.len() - 1)];

    let start = match (behavior, &range) {
        (Behavior::IgnoreRange, _) | (_, None) => None,
        (_, Some(r)) => r
            .strip_prefix("bytes=")
            .and_then(|r| r.strip_suffix('-'))
            .and_then(|s| s.parse::<usize>().ok()),
    };
    if let Behavior::Status(code) = behavior {
        let _ = write!(
            stream,
            "HTTP/1.1 {code} Status\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    if let Some(start) = start {
        if start >= body.len() {
            let _ = write!(
                stream,
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                body.len()
            );
            return;
        }
    }
    let mut payload: Vec<u8> = match start {
        Some(start) => body[start..].to_vec(),
        None => body.to_vec(),
    };
    if let Behavior::Corrupt = behavior {
        for b in payload.iter_mut().step_by(997) {
            *b ^= 0xff;
        }
    }
    let head = match start {
        Some(start) => format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
            payload.len(),
            start,
            body.len() - 1,
            body.len()
        ),
        None => format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        ),
    };
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    match behavior {
        Behavior::CutAfter(k) => {
            let _ = stream.write_all(&payload[..k.min(payload.len())]);
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        Behavior::StallAfter(k) => {
            let _ = stream.write_all(&payload[..k.min(payload.len())]);
            let _ = stream.flush();
            thread::sleep(Duration::from_secs(3));
        }
        _ => {
            let _ = stream.write_all(&payload);
        }
    }
    let mut sink = [0u8; 64];
    let _ = stream.read(&mut sink);
}

fn options(server: &Server) -> DownloadOptions {
    DownloadOptions {
        base_url: server.base.clone(),
        stall_timeout: Duration::from_millis(300),
        ..DownloadOptions::default()
    }
}

fn final_path(dir: &Path) -> std::path::PathBuf {
    dir.join("models").join("test-model").join(FILENAME)
}

fn part_path(dir: &Path) -> std::path::PathBuf {
    dir.join("models")
        .join("test-model")
        .join(format!("{FILENAME}.part"))
}

fn download(
    store: &ModelStore,
    model: &CatalogModel,
    opts: &DownloadOptions,
) -> Result<talkloft_engine::models::Downloaded, ModelError> {
    store.download(model, model.file(None).unwrap(), opts, &mut |_| {})
}

#[test]
fn downloads_into_the_data_folder_and_verifies() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert_eq!(got.path, final_path(dir.path()));
    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    assert_eq!(got.sha256, sha256_hex(&body));
    assert!(!got.already_present);
    assert!(!part_path(dir.path()).exists(), ".part left behind");
    assert_eq!(*server.ranges.lock().unwrap(), vec![None]);
}

#[test]
fn resumes_an_existing_part_file_with_a_range_request() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(part_path(dir.path()).parent().unwrap()).unwrap();
    std::fs::write(part_path(dir.path()), &body[..70_000]).unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert_eq!(got.resumed_from, 70_000);
    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    assert_eq!(
        *server.ranges.lock().unwrap(),
        vec![Some("bytes=70000-".to_string())]
    );
}

#[test]
fn a_dropped_connection_resumes_where_it_stopped() {
    let body = content();
    let server = serve(
        body.clone(),
        vec![Behavior::CutAfter(50_000), Behavior::Serve],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let mut retries = 0;

    let got = store
        .download(
            &model,
            model.file(None).unwrap(),
            &options(&server),
            &mut |event| {
                if let DownloadEvent::Retrying { .. } = event {
                    retries += 1;
                }
            },
        )
        .unwrap();

    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    assert_eq!(retries, 1);
    assert_eq!(
        *server.ranges.lock().unwrap(),
        vec![None, Some("bytes=50000-".to_string())]
    );
}

#[test]
fn a_stalled_transfer_is_dropped_and_retried() {
    let body = content();
    let server = serve(
        body.clone(),
        vec![Behavior::StallAfter(10_000), Behavior::Serve],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    assert_eq!(
        *server.ranges.lock().unwrap(),
        vec![None, Some("bytes=10000-".to_string())]
    );
}

#[test]
fn gives_up_after_three_attempts_without_data() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Status(503)], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let err = download(&store, &model, &options(&server)).unwrap_err();

    assert!(
        matches!(err, ModelError::Http { status: 503, .. }),
        "{err:?}"
    );
    assert_eq!(server.ranges.lock().unwrap().len(), 3);
    assert!(!final_path(dir.path()).exists());
}

#[test]
fn a_server_that_ignores_range_restarts_the_file() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::IgnoreRange], false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(part_path(dir.path()).parent().unwrap()).unwrap();
    std::fs::write(part_path(dir.path()), &body[..1234]).unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert_eq!(std::fs::read(&got.path).unwrap(), body);
}

#[test]
fn a_hash_mismatch_downloads_once_more_from_scratch() {
    let body = content();
    let server = serve(
        body.clone(),
        vec![Behavior::Corrupt, Behavior::Serve],
        false,
    );
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    // 두 번째 받기는 처음부터다: 깨진 바이트를 이어받지 않는다.
    assert_eq!(*server.ranges.lock().unwrap(), vec![None, None]);
}

#[test]
fn a_second_hash_mismatch_is_an_error_and_leaves_nothing() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Corrupt], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let err = download(&store, &model, &options(&server)).unwrap_err();

    assert!(matches!(err, ModelError::Verification { .. }), "{err:?}");
    assert_eq!(server.ranges.lock().unwrap().len(), 2);
    assert!(!final_path(dir.path()).exists());
    assert!(!part_path(dir.path()).exists());
}

#[test]
fn an_already_verified_file_is_not_downloaded_again() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(final_path(dir.path()).parent().unwrap()).unwrap();
    std::fs::write(final_path(dir.path()), &body).unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert!(got.already_present);
    assert!(server.ranges.lock().unwrap().is_empty());
}

#[test]
fn a_damaged_final_file_is_replaced() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(final_path(dir.path()).parent().unwrap()).unwrap();
    let mut damaged = body.clone();
    damaged[5] ^= 1;
    std::fs::write(final_path(dir.path()), &damaged).unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert!(!got.already_present);
    assert_eq!(std::fs::read(&got.path).unwrap(), body);
}

#[test]
fn a_user_mirror_is_tried_when_hugging_face_fails() {
    let body = content();
    let hf = serve(body.clone(), vec![Behavior::Status(404)], false);
    let mirror = serve(body.clone(), vec![Behavior::Serve], true);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let opts = DownloadOptions {
        mirrors: vec![format!("{}/", mirror.base)],
        ..options(&hf)
    };

    let got = download(&store, &model, &opts).unwrap();

    assert_eq!(std::fs::read(&got.path).unwrap(), body);
    assert_eq!(hf.ranges.lock().unwrap().len(), 1, "404 is not retried");
    assert_eq!(
        *mirror.paths.lock().unwrap(),
        vec![format!("/{REPO}/{REVISION}/{FILENAME}")]
    );
}

#[test]
fn cancelling_keeps_the_part_file_for_later() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let cancel = Arc::new(AtomicBool::new(false));
    let opts = DownloadOptions {
        cancel: Some(cancel.clone()),
        ..options(&server)
    };

    let err = store
        .download(&model, model.file(None).unwrap(), &opts, &mut |event| {
            if let DownloadEvent::Progress { downloaded, .. } = event {
                if downloaded > 0 {
                    cancel.store(true, Ordering::SeqCst);
                }
            }
        })
        .unwrap_err();

    assert!(matches!(err, ModelError::Cancelled), "{err:?}");
    assert!(part_path(dir.path()).exists());
    assert!(!final_path(dir.path()).exists());
}

#[test]
fn verify_reports_missing_ok_and_mismatch() {
    let body = content();
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let file = model.file(None).unwrap();

    assert_eq!(store.verify(&model, file).unwrap(), VerifyOutcome::Missing);
    std::fs::create_dir_all(final_path(dir.path()).parent().unwrap()).unwrap();
    std::fs::write(final_path(dir.path()), &body).unwrap();
    assert_eq!(store.verify(&model, file).unwrap(), VerifyOutcome::Ok);
    std::fs::write(final_path(dir.path()), &body[1..]).unwrap();
    assert!(matches!(
        store.verify(&model, file).unwrap(),
        VerifyOutcome::Mismatch { .. }
    ));
}

/// 규칙 12: 받기·검증이 sha256 을 확인한 파일만 검증 기록을 갖고, 기록은 지금 카탈로그의 sha256 과 맞을 때만
/// 인정된다.
#[test]
fn verification_record_follows_the_sha256_check() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let file = model.file(None).unwrap();

    download(&store, &model, &options(&server)).unwrap();
    assert_eq!(store.verified_sha256(&model, file), Some(sha256_hex(&body)));
    assert!(matches!(
        store.local_state(&model, file),
        LocalState::Present { verified: true, .. }
    ));

    // 앱 업데이트로 카탈로그가 같은 이름·크기의 다른 파일을 가리키게 되면 옛 기록은 인정되지 않는다.
    let mut updated = model.clone();
    let mut other = body.clone();
    other[0] ^= 1;
    updated.files[0].sha256 = sha256_hex(&other);
    assert_eq!(store.verified_sha256(&updated, &updated.files[0]), None);

    // 같은 크기로 바뀐 파일은 verify 가 잡고 기록을 지운다. 다시 맞으면 기록이 돌아온다.
    std::fs::write(final_path(dir.path()), &other).unwrap();
    assert!(matches!(
        store.verify(&model, file).unwrap(),
        VerifyOutcome::Mismatch { .. }
    ));
    assert_eq!(store.verified_sha256(&model, file), None);
    assert!(matches!(
        store.local_state(&model, file),
        LocalState::Present {
            verified: false,
            ..
        }
    ));
    std::fs::write(final_path(dir.path()), &body).unwrap();
    assert_eq!(store.verify(&model, file).unwrap(), VerifyOutcome::Ok);
    assert_eq!(store.verified_sha256(&model, file), Some(sha256_hex(&body)));
}

/// 기록 없이 원래 이름의 파일만 있으면(손으로 넣었거나 기록 이전 판이 받은 파일) 받기가 해시를 확인하고
/// 기록을 남긴다. 확인 전에는 검증된 것으로 보지 않는다.
#[test]
fn a_file_without_a_record_is_hashed_before_it_counts() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(final_path(dir.path()).parent().unwrap()).unwrap();
    std::fs::write(final_path(dir.path()), &body).unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    let file = model.file(None).unwrap();
    assert_eq!(store.verified_sha256(&model, file), None);

    let got = download(&store, &model, &options(&server)).unwrap();

    assert!(got.already_present);
    assert_eq!(store.verified_sha256(&model, file), Some(sha256_hex(&body)));
}

fn lock_path(dir: &Path) -> std::path::PathBuf {
    dir.join("models")
        .join("test-model")
        .join(format!("{FILENAME}.lock"))
}

/// 다른 프로세스(앱·CLI)가 받는 중인 것을 흉내 낸다: 잠금 파일을 열어 잠근 채 돌려준다.
fn hold_lock(dir: &Path) -> std::fs::File {
    std::fs::create_dir_all(lock_path(dir).parent().unwrap()).unwrap();
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(dir))
        .unwrap();
    file.try_lock().unwrap();
    file
}

#[test]
fn a_download_in_progress_elsewhere_is_busy() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    let held = hold_lock(dir.path());
    let err = download(&store, &model, &options(&server)).unwrap_err();
    assert!(
        matches!(&err, ModelError::Busy(name) if name == FILENAME),
        "{err:?}"
    );
    assert!(
        server.ranges.lock().unwrap().is_empty(),
        "requested while busy"
    );

    drop(held);
    download(&store, &model, &options(&server)).unwrap();
}

/// 받은 파일 확인도 잠금 안에서 한다. 다른 쪽이 잠근 동안에는 이미 있는 파일도 보지 않는다(그쪽이
/// 지우고 다시 받는 중일 수 있다).
#[test]
fn the_lock_is_taken_before_looking_at_the_downloaded_file() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);
    download(&store, &model, &options(&server)).unwrap();

    let _held = hold_lock(dir.path());
    let mut events = 0;
    let err = store
        .download(
            &model,
            model.file(None).unwrap(),
            &options(&server),
            &mut |_| events += 1,
        )
        .unwrap_err();
    assert!(matches!(err, ModelError::Busy(_)), "{err:?}");
    assert_eq!(events, 0, "looked at the file without the lock");
}

/// 잠금 파일을 지우면, 그 파일을 이미 연 쪽과 새로 만든 쪽이 서로 다른 파일을 잠가 함께 받는다.
#[test]
fn the_lock_file_is_left_in_place() {
    let body = content();
    let server = serve(body.clone(), vec![Behavior::Serve], false);
    let dir = tempfile::tempdir().unwrap();
    let store = ModelStore::new(dir.path());
    let model = model_for(&body);

    download(&store, &model, &options(&server)).unwrap();
    assert!(lock_path(dir.path()).exists());
    // 남은 잠금 파일은 다음 받기를 막지 않는다(잠금은 파일이 아니라 OS 잠금이다).
    let again = download(&store, &model, &options(&server)).unwrap();
    assert!(again.already_present);
}
