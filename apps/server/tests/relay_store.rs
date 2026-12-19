//! `relay.yaml` 쓰기, 키 파일, 되돌리기(D-91 「릴레이 설정과 API 키」). 저장 순서의 단계마다 끼워 넣는 실패는
//! `src/relay_store/save/tests.rs` 가 본다.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use secrecy::SecretString;
use serde_json::{Map, Value, json};
use talkloft_core::{CancelToken, ChatMessage, ChatRole, LlmRequest, Sensitive};
use talkloft_relay_proto::UpstreamRole;
use talkloft_server::relay_store::{Draft, DraftEntry, KeyChange, SaveError};
use talkloft_server::{RelayState, RelayStore, Server};
use talkloft_sync_server::db::NewInvite;
use tower::ServiceExt;

const KEY: &str = "KEY-CANARY-1";
const KEY2: &str = "KEY-CANARY-2";
const HOME: &str = "http://127.0.0.1:9/v1";

struct Env {
    server: Server,
    dir: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        Self::with(None)
    }

    fn with(yaml: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(yaml) = yaml {
            support::write_relay_yaml(dir.path(), yaml);
        }
        let server = support::open(dir.path(), "sync,relay");
        Self { server, dir }
    }

    fn relay(&self) -> &RelayStore {
        self.server.relay.as_ref().unwrap()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join("relay").join(name)
    }

    fn draft(&self, llm: Vec<DraftEntry>) -> Draft {
        Draft {
            revision: self.relay().revision(),
            stt: Vec::new(),
            llm,
        }
    }

    fn save(&self, llm: Vec<DraftEntry>) -> Result<(), SaveError> {
        self.relay().save(self.draft(llm))
    }

    fn running(&self) -> Vec<String> {
        let upstreams = self.relay().app().upstreams();
        upstreams.info().into_iter().map(|u| u.id).collect()
    }

    /// 두 YAML, 키 폴더의 파일, 도는 업스트림.
    fn snapshot(&self) -> impl PartialEq + std::fmt::Debug {
        let read = |name| std::fs::read(self.path(name)).ok();
        (
            read("relay.yaml"),
            read("relay.previous.yaml"),
            self.keys(),
            self.running(),
        )
    }

    fn keys(&self) -> BTreeMap<String, String> {
        let Ok(entries) = std::fs::read_dir(self.path("keys")) else {
            return BTreeMap::new();
        };
        entries
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().into_string().unwrap(),
                    std::fs::read_to_string(e.path()).unwrap_or_default(),
                )
            })
            .collect()
    }

    fn key_values(&self) -> Vec<String> {
        let mut values: Vec<String> = self.keys().into_values().collect();
        values.sort();
        values
    }
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().unwrap().clone()
}

fn settings(base_url: &str) -> Value {
    json!({ "type": "openai_compatible", "base_url": base_url, "model": "m" })
}

fn entry(id: &str, previous: Option<&str>, settings: Value, key: KeyChange) -> DraftEntry {
    DraftEntry {
        id: id.to_owned(),
        previous_id: previous.map(str::to_owned),
        settings: object(settings),
        allow_cloud: false,
        key,
    }
}

fn set(key: &str) -> KeyChange {
    KeyChange::Set(SecretString::from(key))
}

fn home(key: KeyChange) -> DraftEntry {
    entry("home", Some("home"), settings(HOME), key)
}

/// `Authorization` 을 적는 가짜 정리 서버.
async fn recording() -> (String, Arc<Mutex<Vec<String>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(async move |headers: axum::http::HeaderMap| {
            let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
            record.lock().unwrap().push(auth.unwrap_or("").to_owned());
            axum::Json(json!({ "choices": [{ "message": { "content": "ok" } }] }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, seen)
}

/// 도는 첫 정리 업스트림으로 요청 하나를 보낸다.
async fn ask(relay: &RelayStore) {
    let upstreams = relay.app().upstreams();
    let request = LlmRequest {
        system: Sensitive::from("s"),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: Sensitive::from("u"),
        }],
        temperature: 0.0,
        max_output_tokens: 8,
    };
    upstreams.llm[0]
        .provider
        .complete(request, CancelToken::new())
        .await
        .unwrap();
}

#[tokio::test]
async fn saving_applies_at_once_and_open_sessions_keep_the_old_upstreams() {
    let env = Env::new();
    assert_eq!(env.relay().revision(), "none");
    env.save(vec![entry("a", None, settings(HOME), KeyChange::None)])
        .unwrap();
    assert_eq!(env.running(), ["a"]);
    assert_eq!(env.relay().state(), RelayState::Ready);
    let revision = env.relay().revision();
    assert_eq!(revision.len(), 64);

    // 세션은 연 때의 묶음을 쥔다.
    let held = env.relay().app().upstreams();
    env.save(vec![entry("b", None, settings(HOME), KeyChange::None)])
        .unwrap();
    assert_eq!(env.running(), ["b"]);
    assert_eq!(held.llm[0].id, "a");
    assert_ne!(env.relay().revision(), revision);
}

#[tokio::test]
async fn a_key_lives_only_in_its_key_file() {
    fn holding(dir: &Path, found: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                holding(&path, found);
            } else if std::fs::read(&path)
                .unwrap()
                .windows(KEY.len())
                .any(|w| w == KEY.as_bytes())
            {
                found.push(path);
            }
        }
    }
    let env = Env::new();
    env.save(vec![home(set(&format!("  {KEY}\n")))]).unwrap();
    let mut found = Vec::new();
    holding(env.dir.path(), &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].parent().unwrap(), env.path("keys"));
    assert_eq!(std::fs::read_to_string(&found[0]).unwrap(), KEY);
    let yaml = std::fs::read_to_string(env.path("relay.yaml")).unwrap();
    let reference = format!(
        "file:{}",
        std::fs::canonicalize(&found[0]).unwrap().display()
    );
    assert!(yaml.contains(&reference), "{yaml}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&found[0]), 0o600);
        assert_eq!(mode(&env.path("keys")), 0o700);
        assert_eq!(mode(&env.path("")), 0o700);
    }
}

#[tokio::test]
async fn an_empty_or_multiline_key_is_invalid() {
    let env = Env::new();
    for key in ["", "  ", "a\nb", "a b", "sk-키", "sk-\u{a0}x"] {
        let result = env.save(vec![home(set(key))]);
        assert!(
            matches!(&result, Err(SaveError::Invalid(why)) if why[0].starts_with("llm[0].api_key: ")),
            "{key:?} {result:?}"
        );
    }
    assert!(env.keys().is_empty());
}

/// 고친 것 없이 저장해도 되돌릴 판과 그 키가 남는다.
#[tokio::test]
async fn saving_nothing_new_keeps_the_previous_file_and_its_keys() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    env.save(vec![home(set(KEY2))]).unwrap();
    let before = env.snapshot();
    env.save(vec![home(KeyChange::Keep)]).unwrap();
    assert_eq!(env.snapshot(), before);
    assert_eq!(env.key_values(), [KEY, KEY2]);
}

/// 손으로 쓴 파일은 콘솔이 쓰는 꼴과 글자가 달라도, 뜻이 같으면 그대로 둔다.
#[tokio::test]
async fn saving_the_same_meaning_keeps_the_hand_written_file() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    env.save(vec![home(set(KEY2))]).unwrap();
    let yaml = std::fs::read_to_string(env.path("relay.yaml")).unwrap();
    let written = format!("# 손으로 쓴 줄\n{yaml}    allow_cloud: false\n");
    std::fs::write(env.path("relay.yaml"), &written).unwrap();
    let before = env.snapshot();
    env.save(vec![home(KeyChange::Keep)]).unwrap();
    assert_eq!(env.snapshot(), before);
}

/// 콘솔로 나가는 까닭에는 자리와 종류만 있다. 키 참조의 이름·경로와 `relay.yaml` 의 경로가 없다.
#[tokio::test]
async fn a_refusal_names_the_place_without_the_reference_or_a_path() {
    let env = Env::with(Some(&format!(
        "llm:\n  - id: home\n    type: openai_compatible\n    base_url: {HOME}\n    model: m\n    api_key: env:TALKLOFT_TEST_NOPE\n"
    )));
    let kept = env.save(vec![home(KeyChange::Keep)]);
    assert!(
        matches!(&kept, Err(SaveError::MissingKeys(at)) if at == &["llm[0].api_key"]),
        "{kept:?}"
    );
    let tried = env
        .relay()
        .resolve_draft(UpstreamRole::Llm, home(KeyChange::Keep));
    assert!(
        matches!(&tried, Err(SaveError::MissingKeys(at)) if at == &["llm[0].api_key"]),
        "{:?}",
        tried.err()
    );
    let bad = entry(
        "x",
        None,
        json!({ "type": "openai_compatible" }),
        KeyChange::None,
    );
    let Err(SaveError::Invalid(why)) = env.save(vec![bad]) else {
        panic!("not invalid");
    };
    assert!(why.iter().all(|w| w.starts_with("llm[0]")), "{why:?}");
}

#[tokio::test]
async fn a_changed_address_or_type_needs_the_key_again() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    let before = env.snapshot();
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let moved = format!("http://{}/v1", other.local_addr().unwrap());
    let refused = [
        entry("home", Some("home"), settings(&moved), KeyChange::Keep),
        entry(
            "home",
            Some("home"),
            json!({ "type": "anthropic", "base_url": HOME, "model": "m" }),
            KeyChange::Keep,
        ),
        entry(
            "home",
            Some("home"),
            json!({ "type": "openai_compatible", "model": "m" }),
            KeyChange::Keep,
        ),
        // 잇는 항목을 말하지 않거나 없는 항목을 말한다.
        entry("home", None, settings(HOME), KeyChange::Keep),
        entry("home", Some("nope"), settings(HOME), KeyChange::Keep),
    ];
    for draft in refused {
        let result = env.save(vec![draft]);
        assert!(
            matches!(&result, Err(SaveError::KeyRequired(at)) if at == &["llm[0]"]),
            "{result:?}"
        );
        assert_eq!(env.snapshot(), before);
    }
    // 다른 목록의 항목은 잇지 않는다.
    let mut draft = env.draft(vec![]);
    draft.stt = vec![home(KeyChange::Keep)];
    let result = env.relay().save(draft);
    assert!(
        matches!(result, Err(SaveError::KeyRequired(_))),
        "{result:?}"
    );
    assert!(other.accept().is_err(), "the new address was contacted");

    // 끝 `/` 만 다름, 순서 바꿈, ID 바꿈.
    env.save(vec![
        entry("new", None, settings(HOME), KeyChange::None),
        entry(
            "renamed",
            Some("home"),
            settings(&format!(" {HOME}/ ")),
            KeyChange::Keep,
        ),
    ])
    .unwrap();
    assert_eq!(env.running(), ["new", "renamed"]);
    assert_eq!(env.key_values(), [KEY]);
}

/// `base_url` 을 생략한 것과 그 종류의 기본 주소를 적은 것은 같은 주소다.
#[tokio::test]
async fn the_default_address_counts_as_the_address() {
    let env = Env::with(Some(
        "llm:\n  - id: c\n    type: anthropic\n    model: m\n    allow_cloud: true\n    api_key: env:PATH\n",
    ));
    let mut draft = entry(
        "c",
        Some("c"),
        json!({ "type": "anthropic", "base_url": "https://api.anthropic.com/v1/", "model": "m" }),
        KeyChange::Keep,
    );
    draft.allow_cloud = true;
    env.save(vec![draft]).unwrap();
    let yaml = std::fs::read_to_string(env.path("relay.yaml")).unwrap();
    assert!(yaml.contains("env:PATH"), "{yaml}");
}

#[tokio::test]
async fn one_previous_key_is_not_given_to_two_entries() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    let before = env.snapshot();
    let result = env.save(vec![
        home(KeyChange::Keep),
        entry("copy", Some("home"), settings(HOME), KeyChange::Keep),
    ]);
    assert!(matches!(result, Err(SaveError::Invalid(_))), "{result:?}");
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn a_new_reference_cannot_be_written_from_the_console() {
    let env = Env::new();
    for (name, value) in [
        ("api_key", json!("file:/etc/passwd")),
        ("id", json!("other")),
        ("allow_cloud", json!(true)),
    ] {
        let mut draft = home(KeyChange::None);
        draft.settings.insert(name.to_owned(), value);
        let result = env.save(vec![draft]);
        assert!(
            matches!(result, Err(SaveError::Invalid(_))),
            "{name} {result:?}"
        );
    }
    // 칸 이름에 줄바꿈을 넣어 다른 칸을 만들 수 없다.
    let mut draft = home(KeyChange::None);
    draft
        .settings
        .insert("x: 1\n    api_key".to_owned(), json!("env:PATH"));
    assert!(matches!(env.save(vec![draft]), Err(SaveError::Invalid(_))));
    assert!(!env.path("relay.yaml").exists());
}

#[tokio::test]
async fn a_cloud_address_needs_confirmation() {
    let env = Env::new();
    let cloud = json!({ "type": "anthropic", "model": "m" });
    let result = env.save(vec![
        entry("home", None, settings(HOME), KeyChange::None),
        entry("c", None, cloud.clone(), set(KEY)),
    ]);
    assert!(
        matches!(&result, Err(SaveError::CloudNotConfirmed(at)) if at == &["llm[1]"]),
        "{result:?}"
    );
    assert!(env.keys().is_empty());
    let mut confirmed = entry("c", None, cloud, set(KEY));
    confirmed.allow_cloud = true;
    env.save(vec![confirmed]).unwrap();
    let yaml = std::fs::read_to_string(env.path("relay.yaml")).unwrap();
    assert!(yaml.contains("allow_cloud: true"), "{yaml}");
}

#[tokio::test]
async fn a_stale_revision_is_refused() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    let draft = env.draft(vec![home(set(KEY2))]);
    let seen = env.relay().revision();
    support::write_relay_yaml(env.dir.path(), "llm: []\n");
    let before = env.snapshot();
    assert!(matches!(env.relay().save(draft), Err(SaveError::Stale)));
    assert!(matches!(env.relay().restore(&seen), Err(SaveError::Stale)));
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn an_invalid_file_is_never_overwritten() {
    for yaml in ["stt: [", "llm:\n  - id: a\n"] {
        let env = Env::with(Some(yaml));
        let result = env.save(vec![home(set(KEY))]);
        assert!(matches!(result, Err(SaveError::NotEditable)), "{result:?}");
        assert_eq!(
            std::fs::read(env.path("relay.yaml")).unwrap(),
            yaml.as_bytes()
        );
        assert!(env.keys().is_empty());
    }
}

#[tokio::test]
async fn a_missing_key_can_be_fixed_by_saving() {
    let env = Env::with(Some(&format!(
        "llm:\n  - id: home\n    type: openai_compatible\n    base_url: {HOME}\n    model: m\n    api_key: env:TALKLOFT_TEST_NOPE\n"
    )));
    assert!(matches!(env.relay().state(), RelayState::MissingKeys(_)));
    env.save(vec![home(set(KEY))]).unwrap();
    assert_eq!(env.relay().state(), RelayState::Ready);
    assert_eq!(env.running(), ["home"]);
}

#[tokio::test]
async fn a_failed_save_changes_nothing() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    env.save(vec![home(set(KEY2))]).unwrap();
    let before = env.snapshot();

    // 검증 실패: 새 키 파일을 쓴 뒤다.
    let bad = entry("x", None, json!({ "type": "openai_compatible" }), set("K3"));
    let result = env.save(vec![home(KeyChange::Keep), bad]);
    assert!(
        matches!(&result, Err(SaveError::Invalid(why)) if why.iter().all(|w| !w.contains("K3"))),
        "{result:?}"
    );
    assert_eq!(env.snapshot(), before);
}

/// `keys` 자리가 폴더가 아니면 누구로 돌든 저장이 안 된다.
#[tokio::test]
async fn a_key_folder_that_cannot_be_made_refuses_the_save() {
    let env = Env::new();
    std::fs::write(env.path("keys"), b"a file").unwrap();
    let result = env.save(vec![home(set(KEY))]);
    assert!(matches!(result, Err(SaveError::Io(_))), "{result:?}");
    assert!(!env.path("relay.yaml").exists());
    assert_eq!(std::fs::read(env.path("keys")).unwrap(), b"a file");
}

/// `uchg` 는 root 도 막아, 권한 비트와 달리 누가 돌려도 거짓 통과가 없다. macOS 에만 있다.
#[cfg(target_os = "macos")]
mod locked {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    struct Lock(PathBuf);

    impl Lock {
        fn new(path: PathBuf) -> Self {
            assert!(chflags("uchg", &path));
            Self(path)
        }
    }

    impl Drop for Lock {
        fn drop(&mut self) {
            chflags("nouchg", &self.0);
        }
    }

    fn chflags(flag: &str, path: &Path) -> bool {
        std::process::Command::new("chflags")
            .arg(flag)
            .arg(path)
            .status()
            .is_ok_and(|s| s.success())
    }

    fn saved_twice() -> Env {
        let env = Env::new();
        env.save(vec![home(set(KEY))]).unwrap();
        env.save(vec![home(set(KEY2))]).unwrap();
        env
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_written_changes_nothing() {
        for name in ["keys", ""] {
            let env = saved_twice();
            let before = env.snapshot();
            let _lock = Lock::new(env.path(name));
            let result = env.save(vec![home(set("K3"))]);
            assert!(
                matches!(result, Err(SaveError::Io(_))),
                "{name:?} {result:?}"
            );
            assert_eq!(env.snapshot(), before, "{name:?}");
        }
    }

    /// 0700 으로 만들 수 없는 폴더에는 키를 쓰지 않는다. 읽기는 된다.
    #[tokio::test]
    async fn keys_are_not_written_into_a_folder_that_stays_open() {
        for name in ["keys", ""] {
            let env = saved_twice();
            let before = env.snapshot();
            let folder = env.path(name);
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
            let _lock = Lock::new(folder);
            let result = env.save(vec![home(set("K3"))]);
            assert!(
                matches!(result, Err(SaveError::Io(_))),
                "{name:?} {result:?}"
            );
            assert_eq!(env.snapshot(), before, "{name:?}");
            assert_eq!(env.relay().state(), RelayState::Ready);
        }
    }
}

#[tokio::test]
async fn restore_brings_back_the_previous_keys() {
    let (url, seen) = recording().await;
    let env = Env::new();
    let result = env.relay().restore(&env.relay().revision());
    assert!(matches!(result, Err(SaveError::NoPrevious)), "{result:?}");

    let llm = |key| vec![entry("home", Some("home"), settings(&url), key)];
    env.save(llm(set(KEY))).unwrap();
    env.save(llm(set(KEY2))).unwrap();
    ask(env.relay()).await;
    env.relay().restore(&env.relay().revision()).unwrap();
    ask(env.relay()).await;
    env.relay().restore(&env.relay().revision()).unwrap();
    ask(env.relay()).await;
    let bearer = |k| format!("Bearer {k}");
    assert_eq!(
        *seen.lock().unwrap(),
        [bearer(KEY2), bearer(KEY), bearer(KEY2)]
    );
    assert_eq!(env.key_values(), [KEY, KEY2]);
}

#[tokio::test]
async fn a_broken_file_can_be_restored_over_and_is_kept() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    env.save(vec![home(set(KEY2))]).unwrap();
    support::write_relay_yaml(env.dir.path(), "stt: [");
    let keys = env.keys();
    env.relay().restore(&env.relay().revision()).unwrap();
    assert_eq!(env.relay().state(), RelayState::Ready);
    assert_eq!(
        std::fs::read(env.path("relay.previous.yaml")).unwrap(),
        b"stt: ["
    );
    // 읽히지 않는 판이 있으면 그 판이 쓰던 키를 알 수 없어 지우지 않는다.
    assert_eq!(env.keys(), keys);

    // 틀린 판으로는 되돌리지 않는다.
    let before = env.snapshot();
    let result = env.relay().restore(&env.relay().revision());
    assert!(matches!(result, Err(SaveError::Invalid(_))), "{result:?}");
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn unused_key_files_are_deleted() {
    let env = Env::new();
    for key in ["K1", "K2", "K3"] {
        env.save(vec![home(set(key))]).unwrap();
    }
    assert_eq!(env.key_values(), ["K2", "K3"]);
    // 직전 판까지 키를 쓰지 않게 두 번 다른 내용을 저장한다.
    env.save(vec![]).unwrap();
    env.save(vec![home(KeyChange::None)]).unwrap();
    assert!(env.keys().is_empty());
}

#[tokio::test]
async fn only_files_the_console_named_are_deleted() {
    let env = Env::new();
    env.save(vec![home(set("K1"))]).unwrap();
    let mine = env.path("keys/operator-key");
    std::fs::write(&mine, "mine").unwrap();
    env.save(vec![]).unwrap();
    env.save(vec![home(KeyChange::None)]).unwrap();
    assert_eq!(env.keys().keys().collect::<Vec<_>>(), ["operator-key"]);
}

/// 운영자가 다른 꼴의 경로로 가리키는 키도 쓰는 중이다.
#[cfg(unix)]
#[tokio::test]
async fn a_key_reached_by_another_path_is_kept() {
    let env = Env::new();
    env.save(vec![home(set("K1"))]).unwrap();
    env.save(vec![home(set("K2"))]).unwrap();
    let name_of = |value: &str| {
        let keys = env.keys();
        keys.iter().find(|(_, v)| *v == value).unwrap().0.clone()
    };
    // 하나는 심볼릭 링크로, 하나는 상대 경로로.
    let link = env.dir.path().join("linked-key");
    std::os::unix::fs::symlink(env.path("keys").join(name_of("K1")), &link).unwrap();
    let relative = format!("elsewhere/../{}", name_of("K2"));
    let item = |id: &str, reference: &str| {
        format!(
            "  - id: {id}\n    type: openai_compatible\n    base_url: {HOME}\n    model: m\n    api_key: file:{reference}\n"
        )
    };
    support::write_relay_yaml(
        env.dir.path(),
        &format!(
            "llm:\n{}{}",
            item("a", &link.display().to_string()),
            item("b", &relative)
        ),
    );
    // 저장 뒤 `b` 는 직전 판에만 남는다.
    let keep = entry("a", Some("a"), settings(HOME), KeyChange::Keep);
    env.save(vec![keep]).unwrap();
    assert_eq!(env.key_values(), ["K1", "K2"]);
}

#[tokio::test]
async fn fields_the_console_does_not_know_survive() {
    let env = Env::with(Some(&format!(
        "llm:\n  - id: home\n    type: openai_compatible\n    base_url: {HOME}\n    model: m\n    reasoning_effort: none\n    timeout_ms: 1234\n"
    )));
    let kept = json!({
        "type": "openai_compatible", "base_url": HOME, "model": "other",
        "reasoning_effort": "none", "timeout_ms": 1234,
    });
    env.save(vec![entry("home", Some("home"), kept, KeyChange::Keep)])
        .unwrap();
    let (map, key) = env
        .relay()
        .resolve_draft(UpstreamRole::Llm, {
            let mut e = home(KeyChange::None);
            e.settings.insert("timeout_ms".into(), json!(1234));
            e
        })
        .unwrap();
    assert_eq!(map["timeout_ms"], json!(1234));
    assert!(key.is_none());
    let yaml = std::fs::read_to_string(env.path("relay.yaml")).unwrap();
    assert!(yaml.contains("reasoning_effort: none"), "{yaml}");
    assert!(yaml.contains("timeout_ms: 1234"), "{yaml}");
}

#[tokio::test]
async fn resolving_a_draft_writes_nothing_and_binds_the_key_to_the_address() {
    use secrecy::ExposeSecret;
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    let before = env.snapshot();
    let resolve = |e| env.relay().resolve_draft(UpstreamRole::Llm, e);

    let (map, key) = resolve(home(KeyChange::Keep)).unwrap();
    assert_eq!(key.unwrap().expose_secret(), KEY);
    assert_eq!(map["id"], json!("home"));
    assert!(!map.contains_key("api_key"), "{map:?}");
    let (_, key) = resolve(home(set(KEY2))).unwrap();
    assert_eq!(key.unwrap().expose_secret(), KEY2);

    let moved = entry(
        "home",
        Some("home"),
        settings("http://127.0.0.1:10/v1"),
        KeyChange::Keep,
    );
    assert!(matches!(resolve(moved), Err(SaveError::KeyRequired(_))));
    let mut reference = home(KeyChange::None);
    reference
        .settings
        .insert("api_key".into(), json!("env:PATH"));
    assert!(matches!(resolve(reference), Err(SaveError::Invalid(_))));
    let userinfo = entry("home", None, settings("http://u:p@127.0.0.1/v1"), set(KEY));
    assert!(matches!(resolve(userinfo), Err(SaveError::Invalid(_))));
    assert_eq!(env.snapshot(), before);
}

#[tokio::test]
async fn removing_every_upstream_is_allowed() {
    let env = Env::new();
    env.save(vec![home(set(KEY))]).unwrap();
    env.save(vec![]).unwrap();
    assert_eq!(env.relay().state(), RelayState::Empty);
    assert!(env.running().is_empty());

    let now = talkloft_sync_server::now_ms();
    let invite = NewInvite {
        account_name: "",
        note: "",
        relay_enabled: true,
        ttl_ms: 60_000,
    };
    let (_, code) = env.server.db.create_invite(now, &invite).unwrap();
    let token = env
        .server
        .db
        .redeem_invite(&code, "DEV1", "Mac", now)
        .unwrap()
        .device_token;
    let request = axum::http::Request::post("/v1/devices")
        .header("authorization", format!("Bearer {token}"))
        .body(axum::body::Body::from(r#"{"protocol":1}"#))
        .unwrap();
    let response = env.server.device_router().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
}
