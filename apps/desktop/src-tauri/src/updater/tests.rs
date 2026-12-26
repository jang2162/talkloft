//! 가짜 앱(`tauri::test`)에 실제 업데이터 플러그인을 올리고, 루프백 가짜 HTTP 서버(wiremock)가 `latest.json` 과
//! 업데이트 파일을 준다. 서명은 시험 전용 키로 미리 만들어 둔 것이다(`tests/fixtures/updater/README.md`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde_json::json;
use tauri::test::MockRuntime;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const TEST_PUBKEY: &str = include_str!("../../tests/fixtures/updater/test-key.pub");
/// `update.bin` 을 시험 키로 `--app-version 99.0.0` 서명한 것.
const SIGNATURE: &str = include_str!("../../tests/fixtures/updater/update.bin.sig");
const ARTIFACT: &[u8] = include_bytes!("../../tests/fixtures/updater/update.bin");
const NOW: i64 = 1_800_000_000_000;
/// 시험의 「진행 없음」 제한. 루프백 서버는 바로 답한다.
const STALL: Duration = Duration::from_millis(500);

fn mock_app() -> tauri::App<MockRuntime> {
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".to_owned(),
        json!({ "pubkey": TEST_PUBKEY.trim(), "requireSignedVersion": true }),
    );
    tauri::test::mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("mock app")
}

struct Harness {
    server: MockServer,
    core: Arc<UpdaterCore>,
    busy: Arc<AtomicBool>,
    changes: Arc<AtomicUsize>,
    /// 지금 설정의 채널. 시험이 바꾼다.
    channel: Arc<Mutex<UpdateChannel>>,
    _app: tauri::App<MockRuntime>,
    _dir: tempfile::TempDir,
}

async fn harness(configured: bool) -> Harness {
    harness_with(configured, true, false).await
}

async fn harness_with(configured: bool, installable: bool, read_only: bool) -> Harness {
    let server = MockServer::start().await;
    let app = mock_app();
    let handle = app.handle().clone();
    let endpoint: tauri::Url = format!("{}/latest.json", server.uri()).parse().unwrap();
    let busy = Arc::new(AtomicBool::new(false));
    let changes = Arc::new(AtomicUsize::new(0));
    let channel = Arc::new(Mutex::new(UpdateChannel::Stable));
    let dir = tempfile::tempdir().unwrap();
    let core = UpdaterCore::new(CoreParts {
        current_version: "0.1.0".to_owned(),
        configured,
        installable,
        read_only: Box::new(move || read_only),
        data_dir: dir.path().to_path_buf(),
        make: Box::new(move || {
            limited(handle.updater_builder(), STALL).endpoints(vec![endpoint.clone()])
        }),
        releases_api: format!("{}/releases", server.uri()),
        channel: {
            let channel = Arc::clone(&channel);
            Box::new(move || *channel.lock().unwrap())
        },
        busy: {
            let busy = Arc::clone(&busy);
            Box::new(move || busy.load(Ordering::SeqCst))
        },
        changed: {
            let changes = Arc::clone(&changes);
            Box::new(move || {
                changes.fetch_add(1, Ordering::SeqCst);
            })
        },
    });
    Harness {
        server,
        core,
        busy,
        changes,
        channel,
        _app: app,
        _dir: dir,
    }
}

fn manifest(server: &MockServer, version: &str, signature: &str) -> serde_json::Value {
    json!({
        "version": version,
        "notes": "test",
        "pub_date": "2026-12-03T00:00:00Z",
        "platforms": {
            tauri_plugin_updater::target().unwrap(): {
                "signature": signature.trim(),
                "url": format!("{}/Talkloft.app.tar.gz", server.uri()),
            }
        }
    })
}

async fn serve(server: &MockServer, manifest: serde_json::Value, artifact: Vec<u8>) {
    Mock::given(method("GET"))
        .and(path("/latest.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Talkloft.app.tar.gz"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(artifact))
        .mount(server)
        .await;
}

async fn requested_paths(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect()
}

// ---- (a) 새 판 감지 ----

#[tokio::test]
async fn a_newer_version_is_found_downloaded_and_held_for_the_next_start() {
    let h = harness(true).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    let phase = h.core.check(Trigger::Manual, NOW).await;

    assert_eq!(
        phase,
        UpdatePhase::Ready {
            version: "99.0.0".to_owned()
        }
    );
    assert_eq!(
        requested_paths(&h.server).await,
        ["/latest.json", "/Talkloft.app.tar.gz"]
    );
    let view = h.core.view(false);
    assert!(view.restart_offer && !view.restart_waiting);
    assert_eq!(view.last_checked_ms, Some(NOW as f64));
    assert_eq!(h.core.restart_check(), Ok(()));
    assert!(h.changes.load(Ordering::SeqCst) > 0, "the screen was told");
}

#[tokio::test]
async fn the_same_version_is_up_to_date_and_nothing_is_downloaded() {
    let h = harness(true).await;
    serve(
        &h.server,
        manifest(&h.server, "0.1.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::UpToDate
    );
    assert_eq!(requested_paths(&h.server).await, ["/latest.json"]);
    assert_eq!(h.core.restart_check(), Err(RestartRefused::NothingReady));
}

/// 게시된 Release 에 `latest.json` 이 없으면(404) 「자동 업데이트 정보 없음」이다 — 네트워크 오류로 보이지 않는다.
#[tokio::test]
async fn a_release_without_latest_json_says_so() {
    let h = harness(true).await;
    Mock::given(method("GET"))
        .and(path("/latest.json"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&h.server)
        .await;

    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Failed {
            reason: UpdateFailure::NoRelease
        }
    );
    assert_eq!(h.core.view(false).last_checked_ms, None);
}

// ---- (b) 서명이 틀린 파일 거절 ----

/// 앞부분만 보내고 멈춘 받기는 실패로 끝나고 잠금을 푼다. 다음 확인은 다시 받는다.
#[tokio::test]
async fn a_stalled_download_fails_and_the_next_check_works() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let h = harness(true).await;
    let stalled = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = stalled.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = stalled.accept().await.unwrap();
        let mut request = [0_u8; 4096];
        let _ = socket.read(&mut request).await.unwrap();
        socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\npart")
            .await
            .unwrap();
        // 연결을 열어 둔 채 더 보내지 않는다.
        std::future::pending::<()>().await;
    });
    let mut broken = manifest(&h.server, "99.0.0", SIGNATURE);
    broken["platforms"][tauri_plugin_updater::target().unwrap()]["url"] =
        json!(format!("http://{address}/Talkloft.app.tar.gz"));
    serve(&h.server, broken, ARTIFACT.to_vec()).await;

    let phase = tokio::time::timeout(Duration::from_secs(20), h.core.check(Trigger::Manual, NOW))
        .await
        .expect("a stalled download must end");
    assert_eq!(
        phase,
        UpdatePhase::Failed {
            reason: UpdateFailure::Network
        }
    );
    server.abort();

    h.server.reset().await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;
    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Ready {
            version: "99.0.0".to_owned()
        }
    );
}

#[tokio::test]
async fn a_tampered_update_file_is_rejected_with_the_reason_and_not_kept() {
    let h = harness(true).await;
    let mut tampered = ARTIFACT.to_vec();
    tampered[0] ^= 0x01;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        tampered,
    )
    .await;

    let phase = h.core.check(Trigger::Manual, NOW).await;

    assert_eq!(
        phase,
        UpdatePhase::Failed {
            reason: UpdateFailure::BadSignature
        }
    );
    assert_eq!(h.core.restart_check(), Err(RestartRefused::NothingReady));
    assert!(h.core.install_pending().is_none(), "nothing to install");
    assert!(!h.core.view(false).restart_offer);
}

/// 서명은 맞아도 서명한 판(99.0.0)과 `latest.json` 이 알린 판이 다르면 거절한다 — 옛 판 파일에 새 판 번호를 붙여
/// 되돌리는 것을 막는다(`requireSignedVersion`).
#[tokio::test]
async fn a_signature_for_another_version_is_rejected() {
    let h = harness(true).await;
    serve(
        &h.server,
        manifest(&h.server, "98.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Failed {
            reason: UpdateFailure::BadSignature
        }
    );
}

// ---- (c) 자동 확인이 꺼져 있으면 요청 0 ----

#[tokio::test]
async fn auto_check_off_makes_no_request() {
    let h = harness(true).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    for minute in 0..5 {
        assert!(!h.core.tick(false, NOW + minute * 60_000).await);
    }
    // 하루가 넘게 지나도 꺼져 있으면 묻지 않는다.
    assert!(!h.core.tick(false, NOW + 3 * AUTO_CHECK_INTERVAL_MS).await);

    assert!(requested_paths(&h.server).await.is_empty());
    assert_eq!(h.core.phase(), UpdatePhase::Idle);
}

#[tokio::test]
async fn auto_check_on_asks_once_a_day() {
    let h = harness(true).await;
    Mock::given(method("GET"))
        .and(path("/latest.json"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&h.server)
        .await;

    assert!(h.core.tick(true, NOW).await);
    assert!(!h.core.tick(true, NOW + 60_000).await);
    assert!(!h.core.tick(true, NOW + AUTO_CHECK_INTERVAL_MS - 1).await);
    assert_eq!(requested_paths(&h.server).await, ["/latest.json"]);

    assert!(h.core.tick(true, NOW + AUTO_CHECK_INTERVAL_MS).await);
    assert_eq!(requested_paths(&h.server).await.len(), 2);
}

#[tokio::test]
async fn a_build_without_a_public_key_never_asks() {
    let h = harness(false).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    assert!(!h.core.tick(true, NOW).await);
    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Failed {
            reason: UpdateFailure::NotConfigured
        }
    );
    assert!(requested_paths(&h.server).await.is_empty());
    assert!(!h.core.view(true).configured);
}

/// 개발 빌드·번들 밖의 실행은 확인도 하지 않는다. 자동 확인은 조용하고, 단추를 누르면 까닭을 보인다.
#[tokio::test]
async fn a_run_that_cannot_install_never_asks() {
    let h = harness_with(true, false, false).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    assert!(!h.core.tick(true, NOW).await);
    assert_eq!(h.core.phase(), UpdatePhase::Idle);
    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Failed {
            reason: UpdateFailure::NotInstallable
        }
    );
    assert!(requested_paths(&h.server).await.is_empty());
}

#[test]
fn only_a_release_build_in_an_app_bundle_may_install() {
    let bundled = Path::new("/Applications/Talkloft.app/Contents/MacOS/talkloft-app");
    let bare = Path::new("/work/target/debug/talkloft-app");
    assert!(may_install(bundled, false, false));
    assert!(!may_install(bundled, true, false), "a development bundle");
    assert!(may_install(bundled, true, true), "the local update test");
    assert!(!may_install(bare, false, false));
    assert!(!may_install(bare, true, true));
}

/// DMG 안에서 연 앱: 새 판이 있다는 것까지만 보고, 받지 않고 옮기라고 알린다.
#[tokio::test]
async fn an_app_on_a_read_only_volume_says_so_before_downloading() {
    let h = harness_with(true, true, true).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::Failed {
            reason: UpdateFailure::ReadOnlyLocation
        }
    );
    assert_eq!(requested_paths(&h.server).await, ["/latest.json"]);
}

#[cfg(target_os = "macos")]
#[test]
fn the_sealed_system_volume_is_read_only_and_the_temp_dir_is_not() {
    let dir = tempfile::tempdir().unwrap();
    assert!(on_read_only_volume(Path::new("/")));
    assert!(!on_read_only_volume(dir.path()));
    assert!(!on_read_only_volume(Path::new("/no/such/path")));
}

// ---- 끝날 때의 설치 실패 ----

fn restarted(dir: &Path, current_version: &str) -> Arc<UpdaterCore> {
    UpdaterCore::new(CoreParts {
        current_version: current_version.to_owned(),
        configured: true,
        installable: true,
        read_only: Box::new(|| false),
        data_dir: dir.to_path_buf(),
        make: Box::new(|| Err(PluginError::ReleaseNotFound)),
        releases_api: String::new(),
        channel: Box::new(|| UpdateChannel::Stable),
        busy: Box::new(|| false),
        changed: Box::new(|| {}),
    })
}

/// 설치는 창이 닫힌 뒤에 돈다. 실패한 까닭을 다음 실행이 보이고, 다시 확인하면 사라진다.
#[tokio::test]
async fn a_failed_install_is_shown_on_the_next_start_until_the_next_check() {
    let dir = tempfile::tempdir().unwrap();
    let result = restarted(dir.path(), "0.1.0")
        .installed("0.2.0".to_owned(), Err(UpdateFailure::ReadOnlyLocation));
    assert_eq!(result, Err(UpdateFailure::ReadOnlyLocation));

    let shown = UpdatePhase::InstallFailed {
        version: "0.2.0".to_owned(),
        reason: UpdateFailure::ReadOnlyLocation,
    };
    // 「정보」를 열지 않고 다시 끝내도 남는다.
    assert_eq!(restarted(dir.path(), "0.1.0").phase(), shown);
    let core = restarted(dir.path(), "0.1.0");
    assert_eq!(core.phase(), shown);

    core.check(Trigger::Manual, NOW).await;
    assert_ne!(core.phase(), shown);
    assert_eq!(restarted(dir.path(), "0.1.0").phase(), UpdatePhase::Idle);
}

#[test]
fn a_failed_install_is_forgotten_once_that_version_runs() {
    let dir = tempfile::tempdir().unwrap();
    let _ = restarted(dir.path(), "0.1.0").installed("0.2.0".to_owned(), Err(UpdateFailure::Other));
    assert_eq!(restarted(dir.path(), "0.2.0").phase(), UpdatePhase::Idle);
    assert_eq!(
        UpdaterStore::new(dir.path()).load().install_failure,
        None,
        "the note is removed, not only hidden"
    );
}

/// 이 칸이 없던 판이 쓴 상태 파일도 읽는다(읽지 못하면 하루 한 번 세기가 처음으로 돌아간다).
#[test]
fn a_state_file_without_the_install_note_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(STATE_FILE),
        format!(r#"{{"version":1,"last_attempt_ms":{NOW},"last_success_ms":null}}"#),
    )
    .unwrap();
    let file = UpdaterStore::new(dir.path()).load();
    assert_eq!(file.last_attempt_ms, Some(NOW));
    assert_eq!(file.install_failure, None);
}

// ---- (d) 녹음·처리·미리보기 중에는 재시작을 묻지 않는다 ----

#[tokio::test]
async fn a_ready_update_does_not_offer_a_restart_while_dictation_is_busy() {
    let h = harness(true).await;
    serve(
        &h.server,
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;
    h.busy.store(true, Ordering::SeqCst);

    h.core.check(Trigger::Auto, NOW).await;

    let view = h.core.view(true);
    assert!(matches!(view.phase, UpdatePhase::Ready { .. }));
    assert!(!view.restart_offer, "no restart offer while recording");
    assert!(view.restart_waiting);
    assert_eq!(h.core.restart_check(), Err(RestartRefused::Busy));

    // 끝나면 묻는다.
    h.busy.store(false, Ordering::SeqCst);
    let view = h.core.view(true);
    assert!(view.restart_offer && !view.restart_waiting);
    assert_eq!(h.core.restart_check(), Ok(()));
}

// ---- 상태 파일·판정 ----

#[test]
fn due_once_a_day_and_after_the_clock_goes_back() {
    assert!(!auto_check_due(false, None, NOW));
    assert!(auto_check_due(true, None, NOW));
    assert!(!auto_check_due(true, Some(NOW), NOW + 1));
    assert!(auto_check_due(
        true,
        Some(NOW),
        NOW + AUTO_CHECK_INTERVAL_MS
    ));
    assert!(auto_check_due(true, Some(NOW + 10), NOW));
}

#[test]
fn check_times_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = UpdaterStore::new(dir.path());
    assert_eq!(store.load().last_attempt_ms, None);
    store.update(|f| f.last_attempt_ms = Some(NOW));
    let again = UpdaterStore::new(dir.path());
    assert_eq!(again.load().last_attempt_ms, Some(NOW));
    assert_eq!(again.load().version, FILE_VERSION);
}

#[test]
fn only_an_app_bundle_installs() {
    assert!(runs_from_app_bundle(Path::new(
        "/Applications/Talkloft.app/Contents/MacOS/talkloft-app"
    )));
    assert!(!runs_from_app_bundle(Path::new(
        "/repo/target/debug/talkloft-app"
    )));
    assert!(!runs_from_app_bundle(Path::new(
        "/tmp/Talkloft/Contents/MacOS/talkloft-app"
    )));
}

// ---- 채널 ----

fn set_channel(h: &Harness, channel: UpdateChannel) {
    *h.channel.lock().unwrap() = channel;
}

/// GitHub 의 릴리스 목록 꼴. 태그마다 `latest.json` 이 있다.
fn listed(tags: &[&str]) -> serde_json::Value {
    listed_at("https://x", tags)
}

fn listed_at(base: &str, tags: &[&str]) -> serde_json::Value {
    let release = |tag: &&str| {
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": tag.contains('-'),
            "assets": [
                { "name": "SHA256SUMS", "browser_download_url": format!("{base}/{tag}/SHA256SUMS") },
                { "name": "latest.json", "browser_download_url": format!("{base}/{tag}/latest.json") },
            ],
        })
    };
    tags.iter().map(release).collect()
}

fn newest(list: serde_json::Value) -> Option<String> {
    let releases: Vec<Release> = serde_json::from_value(list).unwrap();
    newest_manifest(&releases).map(str::to_owned)
}

#[test]
fn preview_takes_the_highest_version_of_both_kinds() {
    for (tags, tag) in [
        // 목록의 순서나 글자가 아니라 버전으로.
        (
            &["v0.6.0-preview.9", "v0.6.0-preview.10", "v0.5.0"][..],
            "v0.6.0-preview.10",
        ),
        // 시험 버전이 정식으로 나왔다.
        (&["v0.6.0-preview.10", "v0.6.0"], "v0.6.0"),
        (&["v0.6.0-preview.2", "v0.7.1", "v0.5.0"], "v0.7.1"),
        // 이 앱의 버전이 아닌 태그.
        (
            &["nightly", "server-v9.0.0", "v9", "0.9.0", "v0.1.0"],
            "v0.1.0",
        ),
    ] {
        assert_eq!(
            newest(listed(tags)),
            Some(format!("https://x/{tag}/latest.json")),
            "{tags:?}"
        );
    }
    assert_eq!(newest(json!([])), None);
}

#[test]
fn preview_passes_over_drafts_and_releases_without_a_manifest() {
    let mut list = listed(&["v0.8.0", "v0.7.0-preview.1", "v0.6.0"]);
    list[0]["draft"] = json!(true);
    list[1]["assets"].as_array_mut().unwrap().pop();
    assert_eq!(newest(list), Some("https://x/v0.6.0/latest.json".into()));
    assert_eq!(newest(json!([{ "tag_name": "v1.0.0" }])), None);
}

/// 릴리스 목록에 `tag` 하나, 그 `latest.json` 은 `manifest`.
async fn serve_preview(server: &MockServer, tag: &str, manifest: serde_json::Value, file: Vec<u8>) {
    Mock::given(method("GET"))
        .and(path("/releases"))
        .respond_with(ResponseTemplate::new(200).set_body_json(listed_at(&server.uri(), &[tag])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/{tag}/latest.json")))
        .respond_with(ResponseTemplate::new(200).set_body_json(manifest))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/Talkloft.app.tar.gz"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(file))
        .mount(server)
        .await;
}

#[tokio::test]
async fn each_channel_asks_only_its_own_address() {
    let h = harness(true).await;
    serve(&h.server, manifest(&h.server, "0.1.0", SIGNATURE), vec![]).await;
    serve_preview(
        &h.server,
        "v99.0.0",
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;

    // 정식은 릴리스 목록을 묻지 않는다.
    let phase = h.core.check(Trigger::Manual, NOW).await;
    assert_eq!(phase, UpdatePhase::UpToDate);
    assert_eq!(requested_paths(&h.server).await, ["/latest.json"]);

    set_channel(&h, UpdateChannel::Preview);
    h.server.reset().await;
    serve_preview(
        &h.server,
        "v99.0.0",
        manifest(&h.server, "99.0.0", SIGNATURE),
        ARTIFACT.to_vec(),
    )
    .await;
    let phase = h.core.check(Trigger::Manual, NOW).await;
    assert_eq!(
        phase,
        UpdatePhase::Ready {
            version: "99.0.0".to_owned()
        }
    );
    assert_eq!(
        requested_paths(&h.server).await,
        ["/releases", "/v99.0.0/latest.json", "/Talkloft.app.tar.gz"]
    );
    let requests = h.server.received_requests().await.unwrap();
    // GitHub 는 이것이 없는 요청을 거절한다.
    assert_eq!(requests[0].headers["user-agent"], "talkloft");
}

/// 시험 채널도 같은 서명 확인을 지난다: 바뀐 묶음과, 서명한 것과 다른 판을 알리는 `latest.json` 을 거절한다.
#[tokio::test]
async fn preview_rejects_a_tampered_file_and_a_lying_manifest() {
    let mut tampered = ARTIFACT.to_vec();
    tampered[0] ^= 0x01;
    for (tag, version, file) in [
        ("v99.0.0", "99.0.0", tampered),
        ("v98.0.0-preview.1", "98.0.0-preview.1", ARTIFACT.to_vec()),
    ] {
        let h = harness(true).await;
        set_channel(&h, UpdateChannel::Preview);
        let manifest = manifest(&h.server, version, SIGNATURE);
        serve_preview(&h.server, tag, manifest, file).await;
        assert_eq!(
            h.core.check(Trigger::Manual, NOW).await,
            UpdatePhase::Failed {
                reason: UpdateFailure::BadSignature
            },
            "{version}"
        );
        assert!(h.core.install_pending().is_none(), "{version}");
    }
}

/// 태그는 높아도 `latest.json` 이 지금 판 이하를 알리면 받지 않는다(판을 내리지 않는다).
#[tokio::test]
async fn no_channel_goes_down_a_version() {
    let h = harness(true).await;
    set_channel(&h, UpdateChannel::Preview);
    // 가짜 앱의 판은 0.1.0 이다.
    let lower = manifest(&h.server, "0.1.0-preview.3", SIGNATURE);
    serve_preview(&h.server, "v99.0.0", lower, ARTIFACT.to_vec()).await;
    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::UpToDate
    );
    assert!(h.core.install_pending().is_none());
}

#[tokio::test]
async fn a_refused_or_empty_release_list_says_why() {
    for (answer, reason) in [
        (ResponseTemplate::new(403), UpdateFailure::RateLimited),
        (ResponseTemplate::new(429), UpdateFailure::RateLimited),
        (ResponseTemplate::new(502), UpdateFailure::Network),
        (
            ResponseTemplate::new(200).set_body_string("<html>"),
            UpdateFailure::BadManifest,
        ),
        (
            ResponseTemplate::new(200).set_body_json(json!([])),
            UpdateFailure::NoRelease,
        ),
    ] {
        let h = harness(true).await;
        set_channel(&h, UpdateChannel::Preview);
        Mock::given(method("GET"))
            .and(path("/releases"))
            .respond_with(answer)
            .mount(&h.server)
            .await;
        assert_eq!(
            h.core.check(Trigger::Manual, NOW).await,
            UpdatePhase::Failed { reason }
        );
        assert_eq!(requested_paths(&h.server).await, ["/releases"]);
    }
}

/// 받아 둔 시험 버전은 정식으로 바꾸면 버린다. 앱이 끝날 때 설치하므로, 남기면 정식을 고른 뒤에 시험 버전이 설치된다.
#[tokio::test]
async fn leaving_a_channel_drops_what_it_downloaded() {
    let h = harness(true).await;
    set_channel(&h, UpdateChannel::Preview);
    let newer = manifest(&h.server, "99.0.0", SIGNATURE);
    serve_preview(&h.server, "v99.0.0", newer, ARTIFACT.to_vec()).await;
    h.core.check(Trigger::Manual, NOW).await;
    assert!(h.core.view(false).restart_offer);

    set_channel(&h, UpdateChannel::Stable);
    // 설정이 바뀌었다는 알림보다 앱이 먼저 끝나도 설치하지 않는다.
    assert!(h.core.install_pending().is_none());
    let view = h.core.view(false);
    assert_eq!(view.channel, UpdateChannel::Stable);
    assert_eq!(view.phase, UpdatePhase::Idle);
    assert!(!view.restart_offer && !view.restart_waiting);
    assert_eq!(h.core.restart_check(), Err(RestartRefused::NothingReady));
    assert!(!h.core.follow_channel(), "already followed");
}

/// 채널을 바꾸면 자동 확인을 켠 때만, 하루를 기다리지 않고 한 번 확인한다.
#[tokio::test]
async fn a_changed_channel_is_checked_once_and_only_with_auto_check_on() {
    let h = harness(true).await;
    serve(&h.server, manifest(&h.server, "0.1.0", SIGNATURE), vec![]).await;
    Mock::given(method("GET"))
        .and(path("/releases"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&h.server)
        .await;
    assert!(h.core.tick(true, NOW).await);

    set_channel(&h, UpdateChannel::Preview);
    assert!(h.core.follow_channel());
    assert!(!h.core.tick(false, NOW + 1).await);
    assert_eq!(requested_paths(&h.server).await, ["/latest.json"]);
    assert!(h.core.tick(true, NOW + 2).await);
    assert!(!h.core.tick(true, NOW + 3).await);
    assert_eq!(
        requested_paths(&h.server).await,
        ["/latest.json", "/releases"]
    );
}

/// 확인하는 동안 채널을 바꾸면 앞 채널의 답을 버리고 새 채널로 다시 한다.
#[tokio::test]
async fn a_check_the_channel_changed_under_is_sent_again() {
    let h = harness(true).await;
    set_channel(&h, UpdateChannel::Preview);
    let newer = manifest(&h.server, "99.0.0", SIGNATURE);
    let channel = Arc::clone(&h.channel);
    let file = ARTIFACT.to_vec();
    // 시험 버전의 묶음을 내주는 순간 사람이 정식으로 바꾼다.
    Mock::given(method("GET"))
        .and(path("/Talkloft.app.tar.gz"))
        .respond_with(move |_: &wiremock::Request| {
            *channel.lock().unwrap() = UpdateChannel::Stable;
            ResponseTemplate::new(200).set_body_bytes(file.clone())
        })
        .mount(&h.server)
        .await;
    serve(&h.server, manifest(&h.server, "0.1.0", SIGNATURE), vec![]).await;
    serve_preview(&h.server, "v99.0.0", newer, vec![]).await;

    assert_eq!(
        h.core.check(Trigger::Manual, NOW).await,
        UpdatePhase::UpToDate
    );
    assert_eq!(
        requested_paths(&h.server).await,
        [
            "/releases",
            "/v99.0.0/latest.json",
            "/Talkloft.app.tar.gz",
            "/latest.json"
        ]
    );
    assert!(h.core.install_pending().is_none());
}

/// 앱 설정의 업데이터: 공개키가 있고, 확인 주소는 GitHub Releases 의 `latest.json` 이고, 서명한 판을 요구한다.
#[test]
fn app_config_points_at_github_releases_with_a_key() {
    let conf: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let updater = &conf["plugins"]["updater"];
    assert_eq!(
        updater["endpoints"],
        json!(["https://github.com/jang2162/talkloft/releases/latest/download/latest.json"])
    );
    assert_eq!(updater["requireSignedVersion"], json!(true));
    // 로컬 시험의 빌드 변수가 남은 채 만든 앱이 아니다.
    assert_eq!(
        RELEASES_API,
        "https://api.github.com/repos/jang2162/talkloft/releases?per_page=30"
    );
    let key = updater["pubkey"].as_str().unwrap();
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(key)
        .expect("pubkey is base64");
    assert!(
        String::from_utf8(decoded)
            .unwrap()
            .starts_with("untrusted comment: minisign public key"),
        "pubkey is a minisign public key"
    );
}
