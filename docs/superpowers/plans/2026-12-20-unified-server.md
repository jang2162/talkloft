# 통합 서버와 관리자 웹콘솔 구현 계획

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 동기화 서버와 모델 릴레이를 `talkloft-server` 하나로 합치고, 브라우저에서 계정·기기·추론 서버·API 키를 관리하는 콘솔과 앱의 한 번에 연결을 더한다.

**Architecture:** 두 서버는 라이브러리로 남고 새 크레이트 `apps/server`(lib + bin)만 둘을 안다. 계정 DB 는 동기화 라이브러리의 DB 에 3판을 더한 `server.db` 이고, 릴레이는 토큰을 trait 으로 확인한다. 콘솔은 같은 프로세스의 다른 포트에 열리는 JSON API 와, 실행 파일에 넣은 React 화면이다.

**Tech Stack:** Rust 1.99(edition 2024), axum 0.8.9, rusqlite 0.40.2, React 19.3·Vite 8.3·TypeScript 7(데스크톱 UI 와 같은 판), node 24.21.0, pnpm 10.33.0, uniffi + Kotlin(Android).

**Spec:** [D-91](../../adr/d-91-unified-server-admin-console.md). 작업자는 이 계획과 D-91 을 함께 읽는다. 지금 동작의 원본은 [sync.md](../../guides/design/sync.md)·[relay.md](../../guides/design/relay.md)다.

## Global Constraints

- 와이어 프로토콜(`talkloft-sync-proto`·`talkloft-relay-proto`)을 바꾸지 않는다. 본문 상한·인증 순서·오류 본문은 경로마다 지금 규칙 그대로다.
- `talkloft-sync-server` 는 `talkloft-sync-proto` 만, `talkloft-relay` 는 동기화 크레이트를 모른다. 둘을 함께 아는 것은 `apps/server` 뿐이다. `scripts/check-forbidden-deps.sh` 가 통과해야 한다.
- 서버에 `argon2`·`chacha20poly1305`·`hkdf`·`hmac`·`keyring`·`tauri` 를 들이지 않는다.
- 받아쓴 글·오디오·API 키·관리자 키·링크·주소·이름은 로그에 남기지 않는다. 만든 때의 한 번을 빼고 응답에도 비밀이 없다.
- 포트: 기기 8787, 콘솔 8788. 환경 변수: `TALKLOFT_DATA_DIR`, `TALKLOFT_LISTEN`, `TALKLOFT_PUBLIC_URL`, `TALKLOFT_ROLES`(기본 `sync,relay`), `TALKLOFT_ADMIN_LISTEN`(없으면 콘솔 꺼짐), `TALKLOFT_ADMIN_PUBLIC_URL`.
- `pipeline.mode` 는 앱이 스스로 바꾸지 않는다(규칙 6). 네트워크 확인은 사람이 누르거나 연결하는 흐름에서만 한다(규칙 11).
- 검사: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`(`--all-features` 금지), `cargo test --workspace`. 보고에 실제 실행 개수를 적는다.
- 주석은 그 파일의 관례대로 한국어, 커밋 메시지는 영어. stage 는 경로로 지정하고 `git stash` 를 쓰지 않는다.
- 새 의존은 루트 `Cargo.toml` 의 `[workspace.dependencies]` 에서 판을 고정한다(규칙 16).
- 설계와 다르게 해야 하면 멈추고 보고한다.

## Review Focus

D-91 이 뜻하지만 따로 적지 않은 입력이다. 괄호의 작업이 시험을 가진다.

1. 옛 `sync.db`·`relay.db` 가 든 볼륨을 옮기기 없이 새 서버에 붙이면, 빈 서버로 뜨지 않고 `migrate` 를 안내하며 시작을 거절한다(작업 3).
2. 콘솔에 로그인한 채로 다른 프로세스(`docker compose exec`)가 관리자 키를 다시 만들면, 다음 요청부터 401 이다(작업 6).
3. 저장이 중간에 실패하면(검증, 키 파일 쓰기, 이름 바꾸기) `relay.yaml`·도는 업스트림·키 폴더가 저장 전과 같다(작업 9).
4. 옮기기를 두 번 돌리거나 이미 쓰는 폴더로 옮기면 아무것도 바꾸지 않고 거절한다(작업 4).
5. 앱이 새 릴레이 설정을 쓰지 못하면 `relay-<id>` 에 새 토큰이 남지 않고 앞 토큰으로 돌아간다(작업 14).

## 진행

- 브랜치 `feat/unified-server`, 워크트리 하나. 만들기 전에 `docs/guideline/base/06-worktree-setup.md` 와 `orca-worker` 스킬을 읽는다.
- 작업 1~5 사이에는 이미지 빌드가 깨진다(옛 실행 파일이 작업 1 에서 사라진다). 사용자 문서는 작업 17 까지 옛 서버를 설명한다. 그래서 **`main` 에는 작업 18 뒤에 한 번만 병합한다.** D-91 의 묶음(A~F)이 끝날 때마다 `main` 을 브랜치로 병합해 맞춘다.
- 묶음: A = 1~5, B = 6~7, C = 8~10, D = 11~13, E = 14~16, F = 17~18. B·C·E 는 A 뒤에 서로 기다리지 않는다. D 는 B·C 뒤다.

## 파일 구조

| 자리 | 맡는 일 |
| --- | --- |
| `apps/server/src/lib.rs` | `ServerOptions`, `run`, 기본 주소 |
| `apps/server/src/main.rs`·`cli.rs` | 명령 줄 |
| `apps/server/src/device.rs` | 기기 주소의 라우터 합치기, `DbAuth` |
| `apps/server/src/relay_store.rs` | `relay.yaml` 읽기·쓰기·되돌리기, 키 파일 |
| `apps/server/src/migrate.rs` | 옛 서버 둘에서 옮기기 |
| `apps/server/src/admin/{mod,guard,login,accounts,relay,assets}.rs` | 콘솔 라우터, 요청 검사, 로그인, API, 화면 파일 |
| `apps/server/build.rs`, `apps/server/ui/` | 화면과 그것을 실행 파일에 넣기 |
| `apps/server/tests/` | 통합 시험. 옛 두 서버의 통합 시험도 여기로 온다 |

---

### Task 1: 릴레이가 토큰을 trait 으로 확인한다

**Files:**
- Create: `apps/relay/src/auth.rs`
- Modify: `apps/relay/src/{lib,http,session,config,gateway}.rs`, `apps/relay/Cargo.toml`, `apps/relay/tests/**`, `crates/host/tests/relay_parity.rs`
- Delete: `apps/relay/src/{main,db,token}.rs`, `apps/relay/src/migrations/`

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Caller { pub account: String, pub device: String }
#[derive(Debug, thiserror::Error)]
#[error("token lookup failed")]
pub struct AuthError;
/// 막는 호출이다. 릴레이가 spawn_blocking 으로 부른다.
pub trait TokenAuth: Send + Sync + 'static {
    fn authenticate(&self, token: &str, now: i64) -> Result<Option<Caller>, AuthError>;
}
impl AppState { pub fn new(auth: Arc<dyn TokenAuth>, upstreams: Upstreams, settings: SessionSettings) -> Self }
impl RelayConfig { pub fn empty() -> Self; pub fn missing_keys(&self) -> Vec<String> }  // "llm[1].api_key: <까닭>"
```

- `Session.token: String` → `Session.owner: Caller`. `max_sessions_per_token` → `max_sessions_per_device`(값 4), `MAX_SESSIONS_PER_TOKEN` → `MAX_SESSIONS_PER_DEVICE`. 요청 로그의 토큰 이름 칸은 `account`·`device` 둘이 된다.
- `RelayConfig::load` 는 없는 파일을, `parse` 는 빈 글·주석만 있는 글·두 목록이 빈 글을 `empty()` 로 읽는다. 다른 읽기 오류(권한)는 그대로 오류다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** 시험 지원의 `TestRelay` 는 `Mutex<HashMap<String, Caller>>` 를 든 `FakeAuth` 를 쓴다. `token(name)` 은 계정 `acct`, 기기 `name` 을 넣는다.

```rust
// config/tests.rs
#[test] fn a_missing_empty_or_comment_only_file_is_an_empty_config() {
    assert_eq!(RelayConfig::load(&dir.path().join("none.yaml")).unwrap(), RelayConfig::empty());
    for text in ["", "# 주석만\n", "stt:\nllm:\n", "stt: []\n"] {
        assert_eq!(RelayConfig::parse(Path::new("relay.yaml"), text).unwrap(), RelayConfig::empty());
    }
}
// tests/http.rs — 계정 둘(a, b)에 같은 기기 ID "phone"
#[test] fn the_same_device_id_in_two_accounts_does_not_share_sessions() {
    // a 가 연 세션에 b 의 토큰으로 조각을 보내면 404 not_found
    // a 가 세션 4개를 열어도 b 는 열 수 있고, a 의 다섯째는 429 too_large
}
#[test] fn an_empty_relay_answers_info_and_refuses_sessions() {
    // GET /v1/info → 200, upstreams == []; POST /v1/pipeline/sessions → 503 no_upstream
}
#[test] fn a_failed_token_lookup_is_500_not_401() { /* AuthError → 500 internal */ }
```

- [ ] **Step 2: 실패를 본다.** `cargo test -p talkloft-relay` → 컴파일 오류 또는 위 시험 실패.
- [ ] **Step 3: 구현한다.** `rusqlite`·`rusqlite_migration`·`clap`·`anyhow`·`sha2`·`getrandom`·`base64` 가운데 남는 쓰임이 없는 의존을 뺀다. `qr::render` 는 `pub` 으로 남긴다. `relay_parity.rs` 는 시험 안의 `TokenAuth` 구현으로 바꾼다(작업 3 이 통합 서버로 다시 바꾼다).
- [ ] **Step 4: 통과를 본다.** `cargo test -p talkloft-relay && cargo test -p talkloft-host --test relay_parity`.
- [ ] **Step 5: 커밋한다.** `Let the relay look tokens up through a trait and accept an empty config`

### Task 2: 계정 DB 3판과 계정·기기 규칙

**Files:**
- Create: `apps/sync-server/src/migrations/0003_unified_server.sql`
- Modify: `apps/sync-server/src/{db,token,lib,http}.rs`, `apps/sync-server/src/db/tests.rs`

**Interfaces:**
- Produces(모두 `talkloft_sync_server::db`):

```rust
pub const DB_FILE: &str = "server.db";
pub const LEGACY_DB_FILE: &str = "sync.db";
pub const MAX_NAME_CHARS: usize = 64;
pub enum Access { Full, Relay }                       // DB 글자 "full" | "relay"
pub struct NewInvite<'a> { pub account_name: &'a str, pub note: &'a str, pub relay_enabled: bool, pub ttl_ms: i64 }
impl Db {
    pub fn create_invite(&self, now: i64, new: &NewInvite<'_>) -> Result<(InviteInfo, String)>;
    pub fn create_account(&self, name: &str, relay_enabled: bool, now: i64) -> Result<String>;   // 계정 ID
    pub fn rename_account(&self, id: &str, name: &str) -> Result<()>;
    pub fn set_relay_enabled(&self, id: &str, enabled: bool) -> Result<()>;
    pub fn create_relay_device(&self, account: &str, name: &str, now: i64) -> Result<(String, String)>; // (기기 ID, 토큰)
    pub fn move_relay_device(&self, from: &str, device: &str, to: &str) -> Result<()>;
    pub fn revoke(&self, account: &str, device: &str, now: i64) -> Result<()>;   // revoke_device 도 이것을 부른다
    pub fn authenticate(&self, token: &str, now: i64) -> Result<Option<Authed>>;       // access = full 만
    pub fn authenticate_relay(&self, token: &str, now: i64) -> Result<Option<Authed>>; // relay_enabled 이고 둘 다
    pub fn set_admin_key(&self, now: i64) -> Result<String>;          // 새 키를 돌려주고 앞 해시를 덮는다
    pub fn admin_key_hash(&self) -> Result<Option<Vec<u8>>>;
    pub fn import_relay_token(&self, account: &str, name: &str, hash: &[u8], created_at: i64, last_used_at: Option<i64>) -> Result<()>;
}
// AccountInfo 에 name·relay_enabled·last_seen_at: Option<i64>, DeviceRow 에 access,
// InviteInfo 에 account_name·relay_enabled 를 더한다. Error 에 BadName, NotRelayDevice 를 더한다.
pub fn token::hash(secret: &str) -> Vec<u8>   // 모듈을 pub 으로
```

- [ ] **Step 1: 실패하는 시험을 쓴다**(`db/tests.rs`).

```rust
#[test] fn version_2_data_keeps_accounts_and_gets_names() {
    // 2판 DB 를 만들어 연다: 초대 메모 "우리 집" 계정, 초대 없는 계정 "01ABCDEFGH…"
    assert_eq!(accounts[0].name, "우리 집");  assert_eq!(accounts[1].name, "01ABCDEF");
    assert!(accounts.iter().all(|a| !a.relay_enabled));
    // last_seq·key_version·recovery_key·봉투 수·기기 토큰이 그대로 통한다
}
#[test] fn a_relay_device_is_refused_by_sync_and_accepted_by_relay() {
    assert!(db.authenticate(&relay, now)?.is_none());  assert!(db.authenticate_relay(&relay, now)?.is_some());
}
#[test] fn the_relay_follows_the_account_switch_and_revocation() {
    // full 기기: relay_enabled=false → None, true → Some, revoke 뒤 authenticate 와 authenticate_relay 모두 None
}
#[test] fn relay_devices_show_in_the_app_list_but_not_in_the_key_change_count() {
    // devices() 의 이름이 "my phone · relay". 해제해도 revoked_since_key_change == 0
}
#[test] fn only_relay_devices_move() { /* full → Err(NotRelayDevice), relay → 새 계정에서 같은 토큰이 통함 */ }
#[test] fn an_invite_carries_its_name_and_relay_switch_to_the_account() {
    // account_name "동생" → "동생". 빈 이름이고 메모 "노트북" → "노트북". 둘 다 비면 계정 ID 앞 8자. 복구 초대는 계정 값을 바꾸지 않음
}
#[test] fn names_are_trimmed_and_1_to_64_chars() { /* "", "  ", 65자 → BadName */ }
#[test] fn a_new_admin_key_replaces_the_old_hash() { /* 43자, 해시만 저장, 다시 만들면 해시가 다름 */ }
```

- [ ] **Step 2: 실패를 본다.** `cargo test -p talkloft-sync-server --lib`.
- [ ] **Step 3: 마이그레이션을 쓴다.**

```sql
ALTER TABLE account ADD COLUMN name TEXT NOT NULL DEFAULT '';
ALTER TABLE account ADD COLUMN relay_enabled INTEGER NOT NULL DEFAULT 0;
UPDATE account SET name = substr(COALESCE(
  (SELECT NULLIF(trim(i.note), '') FROM invite i WHERE i.account_id = account.id ORDER BY i.used_at LIMIT 1),
  substr(id, 1, 8)), 1, 64);
ALTER TABLE device ADD COLUMN access TEXT NOT NULL DEFAULT 'full' CHECK (access IN ('full', 'relay'));
ALTER TABLE invite ADD COLUMN account_name TEXT NOT NULL DEFAULT '';
ALTER TABLE invite ADD COLUMN relay_enabled INTEGER NOT NULL DEFAULT 0;
CREATE TABLE admin_key (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    key_hash BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
```

- [ ] **Step 4: 메서드를 구현한다.** 릴레이 기기 ID 는 새 ULID 다. `attach_device` 는 `access` 를 `full` 로 덮는다. `revoked_since_key_change` 는 `access = 'full'` 만 센다.
- [ ] **Step 5: 통과를 보고 커밋한다.** `cargo test -p talkloft-sync-server` 뒤 `Add account names, relay access, and the admin key to the server database`

### Task 3: `apps/server` — 한 포트, 역할, 릴레이 설정 읽기

**Files:**
- Create: `apps/server/Cargo.toml`, `apps/server/src/{lib,main,cli,device,relay_store}.rs`, `apps/server/tests/support/mod.rs`, `apps/server/tests/{device,startup}.rs`
- Move(`git mv`): `apps/sync-server/tests/{http,host,key_rotation,log}.rs` → `apps/server/tests/sync_*.rs`, `apps/relay/tests/{http,log,pipeline}.rs` → `apps/server/tests/relay_*.rs`, 두 `support` 는 `apps/server/tests/support/{sync,relay}.rs`
- Delete: `apps/sync-server/src/main.rs`
- Modify: 루트 `Cargo.toml`(members, `talkloft-server`, `tower` 의 `util`), `scripts/check-forbidden-deps.sh`, `.github/workflows/ci.yml`(`CRATES` 에 `-p talkloft-server`), `crates/host/{Cargo.toml,tests/relay_parity.rs}`

**Interfaces:**
- Consumes: 작업 1 의 `TokenAuth`·`RelayConfig::missing_keys`, 작업 2 의 `Db`
- Produces:

```rust
pub const DEFAULT_LISTEN: &str = "127.0.0.1:8787";
pub struct Roles { pub sync: bool, pub relay: bool }          // FromStr: "sync,relay" | "sync" | "relay"
pub struct ServerOptions { pub data_dir: PathBuf, pub roles: Roles, pub public_url: Option<String>, pub admin: Option<AdminOptions> }
pub struct AdminOptions { pub listen: SocketAddr, pub public_url: Option<reqwest::Url> }   // 작업 6 이 쓴다
pub struct Server { pub db: Arc<Db>, pub relay: Option<Arc<RelayStore>>, pub options: ServerOptions }
impl Server {
    pub fn open(options: ServerOptions) -> anyhow::Result<Self>;   // tokio 런타임 안에서
    pub fn device_router(&self) -> axum::Router;
}
pub struct DbAuth(pub Arc<Db>);                                // impl TokenAuth
pub enum RelayState { Empty, Ready, MissingKeys(Vec<String>), Invalid(Vec<String>) }
impl RelayStore {
    pub fn open(dir: &Path, auth: Arc<dyn TokenAuth>, settings: SessionSettings, timing: HealthTiming) -> anyhow::Result<Self>;
    pub fn app(&self) -> &talkloft_relay::AppState;
    pub fn state(&self) -> RelayState;        // 지금 파일의 상태
    pub fn reload(&self) -> RelayState;       // Ready·Empty 일 때만 업스트림을 바꾼다
}
```

- `device_router` 는 경로로 가른다: `/v1/info`, `/v1/models`, `/v1/pipeline/…`, `/v1/audio/…`, `/v1/chat/…` 는 릴레이 라우터로, 나머지는 동기화 라우터로 `oneshot` 한다. 축의 `merge` 는 두 `fallback` 이 부딪혀 쓸 수 없고, 나누면 본문 상한과 로그가 저마다 남는다. 한쪽이 꺼지면 모두 켜진 쪽으로 보내고, 그 라우터의 404 가 답한다.
- 릴레이 설정 자리는 `<데이터 폴더>/relay/relay.yaml`(폴더 0700)이다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** 옮긴 시험의 서버는 모두 `Server::open(...).device_router()` 로 띄운다(옛 단정은 바꾸지 않는다. 로그 시험의 토큰 이름 칸만 작업 1 대로).

```rust
// tests/device.rs
#[test] fn one_token_works_for_both_and_revoking_stops_both() {
    // full 기기(계정 relay_enabled): /v1/devices 200, /v1/info 200 → revoke → 둘 다 401
}
#[test] fn a_relay_device_gets_401_from_every_sync_path() { /* PUSH·PULL·DEVICES·LINK_TOKEN·KEY_ROTATE */ }
#[test] fn a_role_that_is_off_is_404() { /* sync 만: /v1/info 404. relay 만: /v1/push 와 /invite/x 404. /healthz 는 늘 200 */ }
#[test] fn body_limits_stay_per_path() { /* 토큰 없는 2 MiB 푸시와 2 MiB 세션 열기가 본문을 읽기 전에 401 */ }
// tests/startup.rs
#[test] fn a_broken_relay_yaml_does_not_stop_sync() {
    // "stt: [" → open 성공, Invalid, 동기화 200, /v1/info 는 빈 목록, 파일 바이트 그대로
}
#[test] fn an_unreadable_key_leaves_the_relay_empty() { /* api_key: env:NOPE → MissingKeys(["llm[0].api_key: …"]) */ }
#[test] fn a_failed_reload_keeps_the_running_upstreams() {}
#[test] fn an_old_data_folder_is_refused_with_the_migrate_hint() {
    // 폴더에 sync.db(또는 relay.db)가 있고 server.db 가 없다 → Err, 문구에 "talkloft-server migrate", server.db 를 만들지 않음
}
```

- [ ] **Step 2: 실패를 본다.** `cargo test -p talkloft-server`.
- [ ] **Step 3: 구현한다.** `main.rs` 는 `serve`·`health` 와 `SIGHUP`·종료 신호를 옮겨 온다(`apps/sync-server/src/main.rs`, 작업 1 이 지운 릴레이 `main.rs` 는 `git show <작업 1 앞 커밋>:apps/relay/src/main.rs` 로 본다). `relay_parity.rs` 의 `RunningRelay` 는 `Server` 로 띄우고 `create_relay_device` 의 토큰을 쓴다.
- [ ] **Step 4: 금지 의존 검사에 더한다.** `check talkloft-server` 로 `argon2 chacha20poly1305 hkdf hmac keyring tauri cpal transcribe-cpp talkloft-sync talkloft-host talkloft-runtime talkloft-engine talkloft-platform` 을 막는다.
- [ ] **Step 5: 통과를 본다.** `cargo test -p talkloft-server -p talkloft-sync-server -p talkloft-relay`, `cargo test -p talkloft-host --test relay_parity`, `scripts/check-forbidden-deps.sh`. 옮긴 시험 수가 옮기기 전(`cargo test … -- --list`)과 같은지 보고에 적는다.
- [ ] **Step 6: 커밋한다.** `Serve sync and the relay from one process and one port`

### Task 4: 관리 명령과 옮기기

**Files:**
- Create: `apps/server/src/migrate.rs`, `apps/server/tests/{cli,migrate}.rs`(옛 `apps/sync-server/tests/invite_cli.rs` 는 `cli.rs` 로)
- Modify: `apps/server/src/{cli,main}.rs`

**Interfaces:**
- Produces: `pub fn migrate(target: &Path, from: &MigrateSources, now: i64) -> anyhow::Result<MigrateReport>`, `pub struct MigrateSources { pub sync_data: Option<PathBuf>, pub relay_data: Option<PathBuf>, pub relay_config: Option<PathBuf> }`, `pub struct MigrateReport { pub accounts: u64, pub relay_devices: u64, pub unreadable_keys: Vec<String> }`
- 명령:

| 명령 | 하는 일 |
| --- | --- |
| `serve`, `health`, `check-config` | 지금과 같다. `check-config` 는 `<데이터 폴더>/relay/relay.yaml` 을 본다 |
| `admin-key create` | 새 관리자 키를 한 번 보인다 |
| `invite create [--name] [--note] [--no-relay] [--expires-in-days 7] [--recover <계정>]`, `invite list`, `invite delete <id>` | 초대 |
| `account list`, `account create --name [--no-relay]`, `account rename <id> <이름>`, `account relay <id> on\|off`, `account delete <id> --yes` | 계정 |
| `device list [--account]`, `device create --account <id> --name <이름>`(링크와 QR), `device move <계정> <기기> --to <계정>`, `device revoke <계정> <기기>` | 기기 |
| `migrate [--sync-data <폴더>] [--relay-data <폴더>] [--relay-config <파일>]` | 옮기기. 셋이 모두 없으면 거절 |

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
// tests/migrate.rs — 원본은 2판 sync.db 와 1판 relay.db 를 SQL 로 만든다
#[test] fn old_tokens_keep_working_after_the_move() {
    // 옛 기기 토큰 → /v1/devices 200, pull 의 순번·봉투 그대로. 옛 릴레이 토큰 → /v1/info 200, /v1/devices 401
    // 옛 동기화 계정 relay_enabled == false. 계정 "가져온 릴레이 기기" 는 true, 기기 이름·만든 때 그대로
}
#[test] fn rows_still_in_the_wal_are_moved_and_the_sources_do_not_change() {
    // 원본 연결을 닫지 않아 -wal 에만 있는 행도 옮겨진다. 원본 파일들의 바이트 해시가 그대로다
}
#[test] fn each_source_is_optional() {}
#[test] fn a_used_target_is_refused_untouched() { /* server.db 또는 relay/relay.yaml 이 있으면 Err, 두 번째 실행도 Err, 파일 그대로 */ }
#[test] fn a_failed_move_leaves_the_target_empty() { /* relay.db 가 깨짐 → Err, server.db 와 relay/ 없음 */ }
#[test] fn references_that_cannot_be_read_are_reported() { /* unreadable_keys == ["llm[0].api_key: …"], relay.yaml 은 복사됨 */ }
// tests/cli.rs
#[test] fn device_create_prints_a_link_the_app_can_parse() { /* ConnectUri::parse(...).token 이 /v1/info 에서 200 */ }
#[test] fn admin_key_create_prints_the_key_once_and_stores_a_hash() {}
```

- [ ] **Step 2: 실패를 보고 구현한다.** 대상 폴더 안의 임시 폴더에 `sync.db` 와 `sync.db-wal` 을 복사해(`-shm` 은 복사하지 않는다) 거기서 열고 판을 올린 뒤 `wal_checkpoint(TRUNCATE)` 하고 `server.db` 로 이름을 바꾼다. `relay.db` 도 사본에서 읽는다. 이름 바꾸기는 모든 단계가 성공한 뒤 마지막에 한다. 읽기 전용으로 붙인 원본에서도 된다.
- [ ] **Step 3: 출력에 안내를 적는다.** 「옛 서버를 멈춘 뒤 옮긴다」, 「새 서버를 쓴 뒤에는 옛 서버로 돌아가지 않는다」, 읽지 못한 키 참조.
- [ ] **Step 4: 통과를 보고 커밋한다.** `Add the admin commands and the migration from the two old servers`

### Task 5: 이미지, compose, 설계 문서

**Files:**
- Create: `apps/server/{Dockerfile,compose.yaml,.env.example}`, `docs/guides/design/server.md`
- Move: `apps/relay/relay.example.yaml` → `apps/server/relay.example.yaml`(시험 `the_example_file_parses` 의 경로도)
- Delete: `apps/sync-server/{Dockerfile,compose.yaml,.env.example}`, `apps/relay/Dockerfile`
- Modify: `.dockerignore`, `.gitignore`, `.github/workflows/ci.yml`(이미지 빌드 하나), `docs/guides/design/{sync,relay,workspace,logging}.md`, `docs/guides/implementation-guide.md`(읽을 순서에 `server.md`)

- [ ] **Step 1: 이미지를 쓴다.** 지금 릴레이 Dockerfile 의 꼴(ca-certificates, uid 10001, `/data` 볼륨)에 `TALKLOFT_DATA_DIR=/data`, `TALKLOFT_LISTEN=0.0.0.0:8787`, `EXPOSE 8787 8788`, `HEALTHCHECK` 는 `talkloft-server health`.
- [ ] **Step 2: compose 를 쓴다.** 서비스 하나 `server`, 볼륨 `data`. 포트 `${TALKLOFT_BIND:-127.0.0.1}:8787:8787` 과 `127.0.0.1:8788:8788`. `TALKLOFT_ADMIN_LISTEN` 은 주석으로 두고 켜는 법(`0.0.0.0:8788` 과 `admin-key create`)을 적는다.
- [ ] **Step 3: 확인한다.** `docker build -f apps/server/Dockerfile -t talkloft-server .`, `docker compose -f apps/server/compose.yaml config -q`. 임시 프로젝트 이름으로 띄워 `/healthz` 200 과 8788 이 닫혀 있는 것을 보고, 볼륨까지 지운다(`docs/guideline/base/08-shared-resources.md`).
- [ ] **Step 4: 설계 문서를 쓴다.** `server.md` 가 실행·명령·계정 DB·역할·옮기기·배포의 원본이 된다. `sync.md` 「서버 저장소」·「서버 운영」과 `relay.md` 「실행과 관리 명령」·「토큰 저장소」·「배포」는 그 절을 가리키게 줄인다. `grep -rnE 'talkloft-sync-server|talkloft-relay( |`)|TALKLOFT_(SYNC|RELAY)_' docs/guides crates apps scripts` 로 남은 옛 이름을 모두 본다. `docs/manual/` 은 작업 17 이 고친다.
- [ ] **Step 5: 묶음 A 를 검증하고 커밋한다.** 전역 검사 셋과 `scripts/check-forbidden-deps.sh`. `Ship one server image and document it`

### Task 6: 콘솔 포트, 요청 검사, 로그인

**Files:**
- Create: `apps/server/src/admin/{mod,guard,login,assets}.rs`, `apps/server/tests/admin_login.rs`
- Modify: `apps/server/src/{lib,main}.rs`

**Interfaces:**
- Produces: `pub fn admin::router(server: Arc<Server>) -> Router`, `pub fn admin::check_public_url(text: &str) -> Result<reqwest::Url, AdminUrlError>`, `struct AdminError { status, code: &'static str, problems: Vec<String> }` → 본문 `{"error": code, "problems": [...]}`
- API: `GET /api/session` → 204 또는 401, `POST /api/login {"key"}` → 204, `POST /api/logout {}` → 204, `GET /api/overview` → `{version, roles:{sync,relay}, public_url, accounts, devices, relay:{state, problems, configured, running}}`. `state` 는 `off`·`empty`·`ready`·`missing_keys`·`invalid`.
- 로그인 저장: 메모리의 `HashMap<쿠키 값의 SHA-256, {created, last_used, key_hash}>`. 요청마다 `key_hash` 를 `Db::admin_key_hash` 와 견준다 — 다른 프로세스가 키를 바꾼 것을 이렇게 안다.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn every_api_path_needs_a_login() { /* login 과 session 밖의 모든 경로가 401, 쿠키 없이 */ }
#[test] fn the_cookie_is_http_only_and_strict() { /* HttpOnly; SameSite=Strict; Path=/. Origin 이 https 면 Secure 도 */ }
#[test] fn a_login_ends_after_30_idle_minutes_or_12_hours() { /* 시각을 주입: 30분 안에 쓰면 이어짐, 12시간 뒤에는 401 */ }
#[test] fn a_new_admin_key_ends_open_logins_at_once() { /* 다른 Db 연결로 set_admin_key → 다음 요청 401 */ }
#[test] fn an_unknown_host_is_refused() {
    // Host: evil.example → 403 bad_host(화면 파일도). 127.0.0.1:9000·localhost·[::1]:8788·공개 주소의 호스트 → 통과
}
#[test] fn changes_need_json_and_a_matching_origin() {
    // Origin 없음, https://evil.example, null → 403 bad_origin. text/plain 본문 → 415
    // Host localhost:9000 + Origin http://localhost:9000 → 통과. Origin == 공개 주소의 origin → 통과
}
#[test] fn public_urls_are_https_loopback_or_tailscale() {
    // Ok: https://admin.example, http://127.0.0.1:8788, http://localhost:8788, http://100.64.0.7:8788
    // Err: http://192.168.0.10:8788, http://10.0.0.2, http://admin.example, ftp://x, https://u:p@x
}
#[test] fn the_console_is_closed_by_default() { /* admin: None 이면 포트를 열지 않는다 */ }
```

- [ ] **Step 2: 실패를 보고 구현한다.** 바꾸는 요청은 모두 `POST` + `application/json`. 모든 응답에 `Content-Security-Policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, API 에는 `Cache-Control: no-store`. 본문 상한 256 KiB. 공개 주소가 틀리면 `serve` 가 까닭을 내고 끝난다. 관리자 키가 없으면 시작 로그가 `admin-key create` 를 알린다.
- [ ] **Step 3: 감사 로그를 둔다.** `pub fn audit(action: &'static str, target: &str, ok: bool)`, target `talkloft_server::admin`. 로그인·실패한 로그인·로그아웃도 남긴다.
- [ ] **Step 4: 통과를 보고 커밋한다.** `Open the admin console on its own port behind a random key`

### Task 7: 계정·초대·기기 API

**Files:**
- Create: `apps/server/src/admin/accounts.rs`, `apps/server/src/qr.rs`, `apps/server/tests/admin_accounts.rs`

**Interfaces:**
- Consumes: 작업 2 의 `Db` 메서드, 작업 6 의 `AdminError`·`audit`
- Produces(`link` 응답은 `{link, qr: {size, path}, …}`. `qr.path` 는 데스크톱 `qr_path` 와 같은 SVG `d` 글자다):

| 요청 | 본문 → 응답 |
| --- | --- |
| `GET /api/accounts` | → `{accounts: [{id, name, created_at, relay_enabled, has_recovery_key, rows, last_seen_at, devices: [{id, name, access, connected_at, last_seen_at}]}], invites: [{id, kind: "new"\|"recover", account_name, note, relay_enabled, recover_account_id, expires_at, expired}]}`. 해제한 기기와 쓴 초대는 뺀다 |
| `POST /api/invites` | `{account_name, relay_enabled, expires_in_days}`(1~90) → `link` + `{id, expires_at}` |
| `POST /api/invites/{id}/delete` | `{}` → 204 |
| `POST /api/accounts` | `{name, relay_enabled}` → `{id}` |
| `POST /api/accounts/{id}/update` | `{name?, relay_enabled?}` → 204 |
| `POST /api/accounts/{id}/recovery-invite` | `{expires_in_days}` → `link`. 복구본이 없으면 409 `no_recovery_key` |
| `POST /api/accounts/{id}/delete` | `{confirm_name}` → 204. 다르면 422 `name_mismatch` |
| `POST /api/accounts/{id}/relay-devices` | `{name}` → `link` + `{device_id}` |
| `POST /api/accounts/{id}/devices/{device}/move` | `{to_account}` → 204. `full` 이면 422 `not_relay_device` |
| `POST /api/accounts/{id}/devices/{device}/revoke` | `{}` → `{key_rotation_advised}`(`full` 이면 참) |

- 공개 주소가 없으면 링크를 만드는 셋은 409 `no_public_url` 이고 아무것도 만들지 않는다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** 표의 줄마다 성공 하나와 거절 하나. 그리고:

```rust
#[test] fn a_link_made_in_the_console_connects_a_real_client() { /* 초대 → 실제 동기화 클라이언트 연결, 릴레이 링크 → /v1/info 200 */ }
#[test] fn secrets_never_come_back() { /* 만든 링크의 코드·토큰이 그 뒤의 모든 GET·오류·로그에 없음 */ }
#[test] fn names_do_not_reach_the_log() { /* 계정 이름 "NAME-CANARY" */ }
```

- [ ] **Step 2: 실패를 보고 구현한 뒤 커밋한다.** `Manage accounts, invites, and devices from the console`

### Task 8: 정리 제공자 확인을 `talkloft-llm` 으로

**Files:**
- Create: `crates/llm/src/check.rs`, `crates/llm/tests/check.rs`
- Modify: `crates/llm/src/lib.rs`, `apps/desktop/src-tauri/src/settings_screen/llm.rs`

**Interfaces:**
- Produces:

```rust
pub enum LlmCheck { Connected, AuthFailed, ModelNotFound, Unreachable, Failed { detail: String }, InvalidConfig }
pub async fn check_llm(config: &LlmProviderConfig, api_key: Option<SecretString>, timeout: Duration) -> LlmCheck;
pub fn llm_check_of(result: Result<(), ProviderError>) -> LlmCheck;
```

- [ ] **Step 1: 실패하는 시험을 쓴다**(wiremock). `openai_compatible` 키 없음 200 → `Connected`(요청에 `Authorization` 없음), 401 → `AuthFailed`, 404 → `ModelNotFound`, 500 → `Failed { detail: "http 500" }`, 닫힌 포트와 시간 초과 → `Unreachable`, 빈 답 → `Connected`, `anthropic` 200 → `Connected`.
- [ ] **Step 2: 구현한다.** 데스크톱의 `KEY_CHECK_SYSTEM`·`KEY_CHECK_TEXT` 와 판정을 옮긴다. 데스크톱 `check_api_key`(`anthropic` 만 봄)·`key_check_of` 는 시그니처와 `KeyCheck` 를 그대로 두고 안에서 새 함수를 부른다.
- [ ] **Step 3: 통과를 본다.** `cargo test -p talkloft-llm`, `cargo test -p talkloft-app settings_screen`(데스크톱 시험은 고치지 않고 통과).
- [ ] **Step 4: 커밋한다.** `Share one cleanup-provider check between the app and the server`

### Task 9: `relay.yaml` 쓰기, 키 파일, 되돌리기

**Files:**
- Modify: `apps/server/src/relay_store.rs`, `apps/relay/src/config.rs`(원문 항목을 잃지 않는 `RelayDocument`)
- Test: `apps/server/tests/relay_store.rs`

**Interfaces:**
- Produces:

```rust
pub struct RelayDocument { pub stt: Vec<Map<String, Value>>, pub llm: Vec<Map<String, Value>> }  // talkloft_relay::config, 콘솔이 모르는 칸도 남는다
pub enum KeyChange { None, Keep, Set(SecretString) }
pub struct DraftEntry { pub id: String, pub previous_id: Option<String>, pub settings: Map<String, Value>, pub allow_cloud: bool, pub key: KeyChange }
pub struct Draft { pub revision: String, pub stt: Vec<DraftEntry>, pub llm: Vec<DraftEntry> }
pub enum SaveError { Stale, NotEditable, KeyRequired(Vec<String>), CloudNotConfirmed(Vec<String>), Invalid(Vec<String>), NoPrevious, Io(std::io::Error) }
impl RelayStore {
    pub fn revision(&self) -> String;                       // 파일 바이트의 SHA-256 16진수, 없으면 "none"
    pub fn save(&self, draft: Draft) -> Result<(), SaveError>;
    pub fn restore(&self, revision: &str) -> Result<(), SaveError>;
    pub fn resolve_draft(&self, role: UpstreamRole, entry: DraftEntry) -> Result<(Map<String, Value>, Option<SecretString>), SaveError>; // 시험용, 쓰지 않음
}
```

- 자리: `relay/relay.yaml`, `relay/relay.previous.yaml`, `relay/keys/<ULID>`(폴더 0700, 파일 0600, `create_new`). 참조는 정규화한 절대 경로 `file:<데이터 폴더>/relay/keys/<ULID>`.
- `Keep` 은 같은 목록의 `previous_id` 항목과 `type`, 실제 주소(`base_url`, 없으면 종류의 기본 주소, 앞뒤 공백과 끝 `/` 만 뗀 글자)가 같을 때만 된다. 아니면 `KeyRequired`. `env:`·`file:` 로 직접 쓴 참조도 같다.
- `settings` 에 `id`·`api_key`·`allow_cloud` 가 있으면 `Invalid` 다(새 참조를 적는 길을 막는다).
- 저장 순서: 잠금 → 파일을 다시 읽어 `revision` 비교 → 새 키 파일 쓰기 → 문서를 만들어 `RelayConfig::parse` 와 `Upstreams::build` → 지금 파일을 `relay.previous.yaml` 로 → 임시 파일 `fsync` 후 이름 바꾸기 → 업스트림 교체 → 두 파일이 쓰지 않는 키 파일 지우기. 업스트림 교체 앞의 실패는 새 키 파일을 지우고 두 YAML 을 되돌린다. 두 파일 가운데 하나라도 읽히지 않으면 키 파일을 지우지 않는다.
- 되돌리기는 두 파일을 맞바꾼다. 지금 파일이 틀린 상태에서도 되고, 그 틀린 파일은 `relay.previous.yaml` 로 남는다.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn saving_applies_at_once_and_open_sessions_keep_the_old_upstreams() {}
#[test] fn a_key_lives_only_in_its_key_file() { /* 데이터 폴더 전체에서 "KEY-CANARY" 는 keys/ 의 한 파일뿐, 0600, 폴더 0700 */ }
#[test] fn a_changed_address_or_type_needs_the_key_again() {
    // Keep + base_url 바꿈·type 바꿈·base_url 지움 → KeyRequired(["llm[0]"]), 파일 그대로, 새 주소의 가짜 서버가 받은 요청 0
    // 끝 "/" 만 다름·순서 바꿈·id 바꿈(previous_id 로 이음) → 저장됨
}
#[test] fn a_new_reference_cannot_be_written_from_the_console() { /* settings.api_key = "file:/etc/passwd" → Invalid */ }
#[test] fn a_stale_revision_is_refused() {}
#[test] fn an_invalid_file_is_never_overwritten() { /* 틀린 YAML → NotEditable, 바이트 그대로 */ }
#[test] fn a_missing_key_can_be_fixed_by_saving() { /* MissingKeys 상태에서 Set 으로 저장 → Ready */ }
#[test] fn a_failed_save_changes_nothing() {
    // 검증 실패, keys/ 가 쓰기 금지, relay/ 가 쓰기 금지: 두 YAML·keys/ 목록·업스트림 ID 목록이 앞과 같음
}
#[test] fn restore_brings_back_the_previous_keys() { /* 저장 A(키 1) → B(키 2) → restore: 키 1 이 통함. 다시 restore: 키 2 */ }
#[test] fn unused_key_files_are_deleted() { /* 저장 세 번 뒤 keys/ 에는 지금 판과 직전 판의 것만 */ }
#[test] fn fields_the_console_does_not_know_survive() { /* reasoning_effort·timeout_ms 가 저장 뒤에도 있음 */ }
#[test] fn removing_every_upstream_is_allowed() { /* state Empty, 동기화 200 */ }
```

- [ ] **Step 2: 실패를 보고 구현한다.** YAML 은 `talkloft_config::settings::to_yaml` 로 쓴다.
- [ ] **Step 3: 통과를 보고 커밋한다.** `Write relay.yaml and its key files safely, with one step back`

### Task 10: 릴레이 API

**Files:**
- Create: `apps/server/src/admin/relay.rs`, `apps/server/tests/admin_relay.rs`

**Interfaces:**
- Consumes: 작업 8 의 `check_llm`, 작업 9 의 `RelayStore`, `talkloft_llm` 의 STT `check_connection`
- Produces:

| 요청 | 본문 → 응답 |
| --- | --- |
| `GET /api/relay` | → `{revision, state, problems, editable, previous: null\|{stt: [id], llm: [id]}, stt: [Entry], llm: [Entry]}`. `Entry` = `{id, settings, allow_cloud, key: "none"\|"saved"\|"server", place: {host, cloud, vendor, by_name}, status: "up"\|"down"\|"unchecked"}` |
| `POST /api/relay/save` | `{revision, stt: [DraftEntry], llm: [DraftEntry]}` → `GET` 과 같음. `key` 는 `{"action": "none"\|"keep"}` 또는 `{"action": "set", "value"}` |
| `POST /api/relay/restore` | `{revision}` → `GET` 과 같음 |
| `POST /api/relay/test` | `{role, entry: DraftEntry}` → `{ok, code, elapsed_ms}`. `code` 는 `connected`·`auth_failed`·`not_found`·`unreachable`·`bad_response`·`missing_key`·`failed` |

- 오류: 409 `stale`·`not_editable`·`no_previous`, 422 `key_required`·`cloud_not_confirmed`·`invalid`(모두 `problems`), 역할이 꺼졌으면 404 `relay_off`.
- `key` 가 `saved` 인 것은 참조가 `relay/keys/` 안일 때다. 그 밖의 참조는 `server` 이고 참조 이름도 보내지 않는다.
- `by_name` 은 IP·`localhost` 가 아닌 호스트다. `cloud_not_confirmed` 는 클라우드인데 `allow_cloud` 가 거짓일 때다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** 오류마다 하나, 그리고:

```rust
#[test] fn no_response_error_or_log_carries_a_key_or_reference() { /* 저장·시험·실패한 저장·GET·로그에서 키 값과 "env:"·"file:" 없음 */ }
#[test] fn testing_sends_one_request_and_saves_nothing() { /* stt 는 1초 무음, llm 은 고정 문장. 파일과 keys/ 그대로 */ }
#[test] fn testing_a_changed_address_without_the_key_sends_nothing() { /* 422 key_required, 새 주소의 가짜 서버 요청 0 */ }
#[test] fn a_failing_test_does_not_block_saving() {}
#[test] fn the_test_is_bounded() { /* 응답하지 않는 서버 → 20초 안에 unreachable. 시험은 짧은 제한을 주입 */ }
```

- [ ] **Step 2: 실패를 보고 구현한 뒤 커밋한다.** 묶음 B·C 를 합쳐 전역 검사를 돌린다. `Edit, test, and restore relay upstreams from the console`

### Task 11: 화면의 뼈대, 로그인, 개요, 실행 파일에 넣기

**Files:**
- Create: `apps/server/ui/`(`package.json` 이름 `talkloft-server-ui`, `index.html`, `vite.config.ts`, `tsconfig.json`, `public/.gitkeep`, `src/{main,App,Login,Overview}.tsx`, `src/{api,types,format}.ts`, `src/i18n/{index,ko,en}.ts`, `src/styles.css`, 시험), `apps/server/build.rs`, `apps/server/ui/dist/.gitkeep`
- Modify: `pnpm-workspace.yaml`, `pnpm-lock.yaml`, `.gitignore`·`.dockerignore`, `apps/server/Dockerfile`(Node 단계), `apps/server/src/admin/assets.rs`, `.github/workflows/ci.yml`(`ui` 잡에 typecheck·lint·test·build)

**Interfaces:**
- Produces: `api.get<T>(path)`, `api.post<T>(path, body)`(401 이면 로그인 화면, 그 밖은 `ApiError { code, problems }`), `t(key, values?)`, `types.ts` 의 작업 6·7·10 응답 타입. 화면 주소는 해시(`#/accounts`, `#/relay`)다.

- [ ] **Step 1: 넣기를 시험으로 정한다.** `build.rs` 는 `ui/dist` 의 파일을 `include_bytes!` 목록으로 만든다. `index.html` 이 없으면 빈 목록이고, `TALKLOFT_REQUIRE_UI=1` 이면 빌드가 실패한다. `dist/.gitkeep` 을 커밋하고 `public/.gitkeep` 이 빌드 뒤에도 그것을 남긴다 — `dist` 가 없으면 cargo 가 매번 다시 빌드한다.

```rust
#[test] fn without_a_built_ui_the_page_says_so() { /* 200, "console UI was not built" */ }
#[test] fn assets_have_types_and_unknown_files_are_404() { /* .js → text/javascript, /assets/none.js → 404, ../ → 404 */ }
```

- [ ] **Step 2: 화면 시험을 쓴다**(데스크톱과 같은 `node --test`). `ko`·`en` 의 키가 같다, 401 이면 로그인으로 간다, 릴레이 상태 다섯의 문구, 설정 오류가 있으면 개요가 까닭을 보인다.
- [ ] **Step 3: 구현한다.** 색·카드·버튼은 `apps/desktop/ui/src/styles.css` 의 토큰 값을 옮긴다(밝은 강조색 `#00708C`, 어두운 강조색 `#2DC2E0`). 언어는 브라우저 언어로 고르고 화면에서 바꿀 수 있다. `assetsInlineLimit: 0`, 인라인 스크립트·스타일 없음(CSP). 관리자 키는 저장하지 않는다.
- [ ] **Step 4: 이미지에 넣는다.** `node:24.21.0` 단계에서 `pnpm install --frozen-lockfile --ignore-scripts --filter talkloft-server-ui`(루트 `prepare` 가 `guideline apply` 를 부르지 않게), 빌드한 `dist` 를 Rust 단계로 복사하고 `TALKLOFT_REQUIRE_UI=1`.
- [ ] **Step 5: 확인하고 커밋한다.** `pnpm --filter talkloft-server-ui typecheck|lint|test|build`, `cargo test -p talkloft-server`(화면이 있을 때와 없을 때), `docker build`, `scripts/gen-licenses.sh --check`. `Build the console shell into the server binary`

### Task 12: 계정 화면

**Files:**
- Create: `apps/server/ui/src/{Accounts,LinkDialog,ConfirmDialog}.tsx`, `apps/server/ui/src/accountsLogic.ts`, 시험

- [ ] **Step 1: 실패하는 시험을 쓴다.** `lastSeen(now, at)` 문구(2분 전·어제·쓴 적 없음), 초대 만료 문구, 삭제 단추는 이름이 똑같을 때만 켜짐, `full` 기기에는 「옮기기」 없음, 해제 뒤 `key_rotation_advised` 면 키 교체 안내, `no_public_url` 이면 `TALKLOFT_PUBLIC_URL` 안내.
- [ ] **Step 2: 구현한다.** D-91 「관리자 콘솔」의 계정 줄에 있는 일을 모두 할 수 있다. 링크 창은 닫으면 값을 버리고 「지금만 보인다」를 알린다. 바꾸는 일은 자체 창으로 확인한다(`window.confirm` 을 쓰지 않는다).
- [ ] **Step 3: 통과를 보고 커밋한다.** `Add the accounts screen`

### Task 13: 릴레이 화면

**Files:**
- Create: `apps/server/ui/src/{Relay,UpstreamForm}.tsx`, `apps/server/ui/src/relayLogic.ts`, 시험

**Interfaces:**
- Produces(`relayLogic.ts`): `toDraft(view)`, `keyMustBeReentered(saved, edited): boolean`, `isCloud(settings): boolean`, `move(list, from, to)`, `isDirty(view, draft)`

- [ ] **Step 1: 실패하는 시험을 쓴다.** 주소·종류를 바꾸면 키 칸이 비고 「키를 다시 넣어야 한다」, 원래 값으로 돌리면 `keep` 으로 돌아감. 클라우드나 이름 주소면 「이 서버로 오디오와 글이 나간다」 확인 전에는 저장 안 됨. 이름 주소는 상태 확인을 받지 못한다는 안내. 화면이 모르는 `settings` 칸이 초안에 남음. 409 `stale` 이면 다시 읽기를 권하고 편집을 버리지 않음. `editable: false` 면 편집 단추 없음.
- [ ] **Step 2: 구현한다.** 편집하는 칸: 종류, 주소, 모델, 시간 제한, API 키, STT 의 용어 싣기·언어, LLM 의 `reasoning_effort`·`effort`. 시험 단추는 클라우드면 요금이 들 수 있다고 알린다. 되돌리기 확인 창은 직전 판의 항목 이름을 보인다. 저장하지 않은 편집이 있으면 화면을 떠날 때 묻는다.
- [ ] **Step 3: 브라우저로 본다.** 워크트리 전용 포트로 띄워 로그인 → 초대 → 추론 서버 추가 → 시험 → 저장 → 되돌리기를 밝은 모양·어두운 모양, 한국어·영어, 폭 390px·1280px 에서 본다. 콘솔에 CSP 오류가 없어야 한다(`docs/guideline/browser/00-tool-choice.md`).
- [ ] **Step 4: 묶음 D 를 검증하고 커밋한다.** `Add the relay screen`

### Task 14: host — 동기화 토큰으로 릴레이 연결

**Files:**
- Modify: `crates/host/src/relay/link.rs`, `crates/host/src/relay/link/tests.rs`, `crates/host/src/{relay,sync}.rs`, `crates/host/src/sync/tests.rs`

**Interfaces:**
- Produces:

```rust
// relay::link
pub struct Connected { pub reconnected: bool, pub replaced: Option<String>, pub keys_removed: Vec<(&'static str, String)>, pub written: SettingsWritten }
pub fn connect_token(target: &impl RelaySettings, relay_id: &str, base_url: &str, token: SecretString) -> Result<Connected, RelayLinkError>; // connect 도 이것을 부른다
pub fn synced_relays(target: &impl RelaySettings) -> Result<Vec<String>, RelayLinkError>;      // 값이 동기화 기기 토큰과 같은 릴레이
pub fn disconnect_synced(target: &impl RelaySettings) -> Result<Vec<String>, RelayLinkError>;  // 끊은 ID
// SyncDriver
pub struct RelayOffer { pub server_url: String, pub info: RelayInfo, pub preselected: bool, pub already_used: bool }
pub enum RelayOfferFailure { NotConnected, NoRelay, Check(RelayCheckError), Problem(SyncProblem) }  // code(): not_connected·no_relay·…
pub async fn relay_offer(&self) -> Result<RelayOffer, RelayOfferFailure>;
pub fn relay_credentials(&self) -> Result<(String, SecretString), SyncProblem>;               // (서버 주소, 기기 토큰)
```

- `NoRelay` 는 401·404·빈 목록이다. `preselected` 는 `pipeline.relay` 가 없을 때 참이다.
- `connect_token` 의 같은 쓰기(`Change::Batch`)가, `api_key` 가 `keychain:relay-<id>` 이면서 실제 주소의 origin(스킴·호스트·포트)이 새 주소와 다른 제공자의 `api_key` 를 지운다.

- [ ] **Step 1: 실패하는 시험을 쓴다.**

```rust
#[test] fn a_new_token_is_not_sent_to_the_old_server() {
    // 게이트웨이 제공자(stt·llm)가 서버 A 주소 + keychain:relay-home. 서버 B 로 connect_token
    // → 두 제공자의 api_key 없음, keys_removed 둘, A 의 가짜 서버가 받은 요청에 B 의 토큰 없음. 링크 연결(connect)도 같다
}
#[test] fn a_gateway_on_the_same_server_keeps_its_key() {}
#[test] fn a_failed_write_puts_the_previous_token_back() { /* 쓰기 거절 → relay-home 은 앞 토큰. 새 릴레이였으면 없음 */ }
#[test] fn connecting_does_not_change_the_pipeline_mode() {}
#[test] fn disconnecting_sync_takes_the_shared_relay_with_it() { /* 같은 토큰의 릴레이만. 다른 릴레이는 남음. 통합 처리였으면 steps */ }
#[test] fn disconnecting_only_the_relay_leaves_sync_connected() {}
#[test] fn the_offer_is_none_for_old_or_closed_servers() { /* 404, 401, 빈 목록 → NoRelay. 연결 거부 → Check(Connect) */ }
```

- [ ] **Step 2: 실패를 보고 구현한다.** 앞 토큰은 덮기 전에 읽어 두고 쓰기가 실패하면 되돌린다. 값 비교와 되돌리기에서 토큰을 로그에 남기지 않는다.
- [ ] **Step 3: 통과를 보고 커밋한다.** `cargo test -p talkloft-host`. `Connect the relay with the sync device token`

### Task 15: 데스크톱 — 연결 흐름, 릴레이 화면, 끊기

**Files:**
- Modify: `apps/desktop/src-tauri/src/{sync,relay,lib}.rs` 와 시험, `apps/desktop/ui/src/settings/{Sync,Relay}.tsx`, `apps/desktop/ui/src/settings/relayLogic.ts` 와 시험, `apps/desktop/ui/src/i18n/{ko,en}/settings/{sync,relay}.ts`, `apps/desktop/ui/src/bindings.ts`(생성: `cargo run -p talkloft-app --example export_bindings`)

**Interfaces:**
- Produces(명령): `sync_relay_offer() -> SyncRelayOfferView`(`none{code}` 또는 `offer{host, disclosure, preselected, already_used}`), `sync_use_relay() -> RelayConnected`(ID 는 `connect_flow` 와 같은 규칙: 화면이 다루는 릴레이, 없으면 `home`), `sync_shared_relays() -> Vec<String>`

- [ ] **Step 1: 실패하는 시험을 쓴다.** 연결 흐름이 제안이 있을 때만 「이 서버의 릴레이도 쓰기」와 전송 표시를 보인다. 처음 값이 `preselected` 를 따른다. 「다음」을 누르기 전에는 `sync_use_relay` 를 부르지 않는다. 제안 확인이 실패해도 동기화 연결은 이어진다. `keys_removed` 가 있으면 그 제공자를 알린다. 동기화 끊기 확인 창이 함께 끊기는 릴레이를 알린다. `sync_disconnect` 가 `disconnect_synced` 를 먼저 부른다.
- [ ] **Step 2: 구현한다.** 「릴레이」 화면에 「동기화 서버의 릴레이 쓰기」 단추를 둔다(동기화에 연결했고 그 릴레이를 쓰고 있지 않을 때). 누를 때만 묻는다. 다른 릴레이를 바꿔 쓰면 「서버 운영자에게 옛 릴레이 기기 해제를 부탁한다」를 보인다.
- [ ] **Step 3: 확인하고 커밋한다.** `cargo test -p talkloft-app`, `pnpm --filter talkloft-ui typecheck|lint|test|build`, 바인딩 diff 없음. 실제 앱 확인은 작업 18 에서 한다. `Offer the server's relay while connecting sync on the desktop`

### Task 16: ffi 와 Android

**Files:**
- Modify: `crates/ffi/src/{sync,relay,core}.rs` 와 시험, `crates/ffi/bindings/kotlin/`(생성: `scripts/gen-ffi-bindings.sh`), `apps/android/core-bridge/src/main/kotlin/dev/talkloft/android/bridge/{Talkloft,RealTalkloft,FakeTalkloft,FakeSync}.kt`, `apps/android/app/src/main/kotlin/dev/talkloft/android/ui/{SyncScreen,RelayScreen,Messages}.kt`, 한·영 문자열 자원, 시험, `docs/guides/design/{ffi,android}.md`

**Interfaces:**
- Produces(ffi): `sync_relay_offer() -> Option<SyncRelayOfferView>`(`NoRelay` 는 `None`), `sync_use_relay(relay_id: String) -> RelayUseView { written, keys_removed: Vec<String> }`, `sync_shared_relays() -> Vec<String>`. `sync_disconnect` 는 `disconnect_synced` 를 먼저 부른다.

- [ ] **Step 1: 실패하는 시험을 쓴다.** ffi: 작업 15 의 흐름 가운데 host 밖의 것(제안 없음이 `None`, 끊기의 순서). Android JVM: 연결 흐름의 제안 카드, 처음 값, 실패해도 다음으로 감, 끊기 안내.
- [ ] **Step 2: 구현하고 바인딩을 다시 만든다.** 릴레이 ID 는 쓰는 릴레이, 없으면 `home`.
- [ ] **Step 3: 확인하고 커밋한다.** `cargo test -p talkloft-ffi`, `scripts/check-ffi-sensitive.sh`, `apps/android` 에서 `./gradlew testDebugUnitTest lintDebug`. 에뮬레이터를 띄우지 않는다. `Offer the server's relay while connecting sync on Android`

### Task 17: 사용자 문서

**Files:**
- Create: `docs/manual/{ko,en}/how-to/self-host-server.md`
- Delete: `docs/manual/{ko,en}/how-to/self-host-{sync,relay}.md`
- Modify: `docs/manual/README.md`, `docs/manual/{ko,en}/{data-and-privacy,troubleshooting}.md`, `docs/manual/{ko,en}/how-to/choose-where-it-runs.md`, `README.md`, `README.ko.md`, `docs/guides/design/{relay,server,workspace}.md`, `docs/guides/manual-check.md`, `.ruler/AGENTS.md`(머리 문단에 통합 서버 한 줄, 그 뒤 `pnpm exec guideline apply`)

- [ ] **Step 1: 쓴다.** `docs/guideline/public-docs/{02-manual,03-i18n,04-style}.md` 를 먼저 읽는다. 순서: 띄우기 → 콘솔 켜고 로그인하기(루프백, SSH 터널, Tailscale, HTTPS 프록시) → 초대와 앱 연결 → 추론 서버와 키 → 릴레이만 쓰는 기기 → 기기를 잃었을 때 → **옛 서버 둘에서 옮기기**(멈추기, `migrate`, 옛 주소와 8790 포트를 8787 로 잇는 프록시 예시, 돌아가지 않기) → 백업.
- [ ] **Step 2: 경고를 그 자리에 적는다.** 운영자와 볼륨 백업을 가진 사람은 API 키를 읽을 수 있다. 콘솔에 들어온 사람은 앞으로의 받아쓰기를 빼낼 수 있다. 「서버가 내용을 모른다」는 동기화에만 참이다. 이름으로 적은 주소는 상태 확인을 받지 못한다.
- [ ] **Step 3: 확인하고 커밋한다.** 지운 문서를 가리키는 링크가 없다(`grep -rn 'self-host-\(sync\|relay\)' docs README* apps crates`). 문서의 명령을 그대로 돌려 본다. `Rewrite the self-hosting guide around one server`

### Task 18: 처음부터 끝까지

**Files:** Create: `docs/superpowers/reports/<날짜>-unified-server.md`

- [ ] **Step 1: 자동 검사.** 전역 검사 셋, `scripts/check-forbidden-deps.sh`, 두 UI 의 typecheck·lint·test·build, Android JVM 시험, `docker build`.
- [ ] **Step 2: 이미지로 확인한다**(임시 compose 프로젝트와 포트, 가짜 추론 서버). 콘솔 로그인 → 초대 → 시험용 데이터 폴더의 앱 연결 → 「이 서버의 릴레이도 쓰기」 → 추론 서버 추가 → 릴레이로 발화 하나 처리(`talkloft eval --pipeline <id>`, 합성 음성 하나, 마이크 없음) → 기기 해제 → 동기화와 릴레이 모두 401.
- [ ] **Step 3: 옮기기를 확인한다.** `main` 의 옛 이미지 둘로 만든 볼륨을 옮겨, 옛 토큰 둘이 다시 연결 없이 통하는 것을 본다.
- [ ] **Step 4: 누출을 본다.** 컨테이너 로그와 볼륨에서 API 키·관리자 키·링크·받아쓴 글의 카나리아를 찾는다. API 키만 `keys/` 에 있어야 한다.
- [ ] **Step 5: 사람에게 남긴다.** 실제 데스크톱 앱의 마이크 받아쓰기와 Android 기기 확인(D-75)은 `docs/guides/manual-check.md` 의 항목으로 적고 사용자에게 부탁한다.
- [ ] **Step 6: 판단 기록을 커밋하고** 브랜치 전체 리뷰 뒤 `main` 에 병합한다.

## 완료 조건과 작업

| D-91 완료 조건 | 작업 |
| --- | --- |
| 지금의 시험과 `relay_parity` 가 통합 서버에서 통과 | 3 |
| 옛 토큰이 그대로 통함 | 4, 18 |
| 해제하면 둘 다 401, `relay` 기기는 동기화에서 401 | 2, 3 |
| 틀린·없는·빈 `relay.yaml` 로도 뜨고 덮어쓰지 않음 | 1, 3, 9 |
| 같은 기기 ID 가 섞이지 않음 | 1 |
| A 로 B 의 토큰을 보내지 않음 | 14 |
| 카나리아 | 7, 9, 10, 18 |
| 주소를 바꾸고 키 없는 저장·시험 거절 | 9, 10 |
| 로그인·`Origin`·`Host` 거절 | 6 |
| 이미지로 처음부터 끝까지 | 18 |
