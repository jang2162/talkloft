//! 명령 줄: `serve`·`health` 와 관리 명령(D-91). 관리 명령은 서버가 도는 동안에도 같은 DB 파일을 연다(WAL). 링크·토큰·
//! 관리자 키는 표준 출력에 만든 때 한 번만 찍고 로그에 남기지 않는다.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand};
use talkloft_relay::{RelayConfig, Upstreams};
use talkloft_server::migrate::{MigrateSources, migrate, unfinished};
use talkloft_server::relay_store::RELAY_DIR;
use talkloft_server::{
    INVITE_DAYS, RelayStore, Server, ServerOptions, bind_admin, invite_link, invite_ttl_ms,
    is_link_base, link_base, migrate_db, open_db, refuse_legacy_folder, relay_link, run_admin,
};
use talkloft_sync_proto::path;
use talkloft_sync_server::db::{Access, NewInvite, SCHEMA_VERSION, version_in};
use talkloft_sync_server::{Db, now_ms};

use crate::account_limit;
use crate::settings::{self, Flags, PROCESS, Settings};
use crate::usage_report;

#[derive(Parser)]
#[command(
    name = "talkloft-server",
    version,
    about = "talkloft self-hosted server (sync and model relay)"
)]
pub struct Cli {
    /// 계정 DB(`server.db`)와 릴레이 설정(`relay/relay.yaml`)을 둘 폴더.
    #[arg(
        long,
        env = "TALKLOFT_DATA_DIR",
        default_value = "./data",
        global = true
    )]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// HTTP 로 듣는다. TLS 는 앞단(Tailscale, 리버스 프록시)이 맡는다. `SIGHUP` 이면 `relay.yaml` 을 다시 읽는다.
    Serve {
        /// 듣는 주소(기본 127.0.0.1:8787). 환경 변수 TALKLOFT_LISTEN, 또는 HOST 와 PORT.
        #[arg(long)]
        listen: Option<SocketAddr>,
        /// 기기가 이 서버에 닿는 주소. 환경 변수 PUBLIC_URL.
        #[arg(long)]
        public_url: Option<String>,
        /// 켜는 쪽: `sync,relay`(기본), `sync`, `relay`. 환경 변수 TALKLOFT_ROLES.
        #[arg(long)]
        roles: Option<String>,
        /// 관리자 콘솔의 듣기 주소. 없으면 콘솔을 열지 않는다. 환경 변수 TALKLOFT_ADMIN_LISTEN.
        #[arg(long)]
        admin_listen: Option<String>,
        /// 브라우저가 콘솔에 닿는 주소. `https` 이거나 루프백·Tailscale 의 `http`. 환경 변수 TALKLOFT_ADMIN_PUBLIC_URL.
        #[arg(long)]
        admin_public_url: Option<String>,
    },
    /// 서버가 응답하는지 본다(컨테이너 상태 확인). 0.0.0.0 은 127.0.0.1 로 묻는다.
    Health {
        #[arg(long)]
        listen: Option<SocketAddr>,
    },
    /// 설정을 본다. 서버를 띄우지 않는다.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// `config check` 의 옛 이름.
    #[command(hide = true)]
    CheckConfig,
    /// 관리자 콘솔의 키.
    AdminKey {
        #[command(subcommand)]
        command: AdminKeyCommand,
    },
    /// 초대(새 계정 하나, 또는 `--recover` 로 기존 계정의 복구 초대).
    Invite {
        #[command(subcommand)]
        command: InviteCommand,
    },
    /// 계정.
    Account {
        #[command(subcommand)]
        command: AccountCommand,
    },
    /// 기기.
    Device {
        #[command(subcommand)]
        command: DeviceCommand,
    },
    /// 한 달의 사용량 합계. 도는 서버의 마지막 5초는 아직 들어 있지 않다.
    Usage {
        /// 이 계정만.
        #[arg(long, value_name = "ACCOUNT_ID")]
        account: Option<String>,
        /// 달(UTC), `2026-12` 꼴. 없으면 이번 달.
        #[arg(long)]
        month: Option<String>,
        /// 기기마다 가른다.
        #[arg(long)]
        by_device: bool,
        /// 계정이 받은 것 대신 추론 서버를 부른 것(실패와 버린 결과 포함)을 보인다.
        #[arg(long)]
        upstream: bool,
        #[arg(long)]
        json: bool,
    },
    /// 데이터 폴더의 DB 를 이 서버의 판으로 올린다. `serve` 가 스스로 하므로 MIGRATE_ON_START=false 일 때만 필요하다.
    #[command(args_conflicts_with_subcommands = true)]
    Migrate {
        /// `import-legacy` 의 옛 이름. 이 옵션이 하나라도 있으면 옛 서버의 데이터를 옮긴다.
        #[command(flatten)]
        legacy: LegacySources,
        #[command(subcommand)]
        command: Option<MigrateCommand>,
    },
    /// 옛 동기화 서버와 릴레이의 데이터를 빈 데이터 폴더로 옮긴다. 원본은 고치지 않는다.
    ImportLegacy {
        #[command(flatten)]
        legacy: LegacySources,
    },
}

#[derive(Subcommand)]
enum ConfigCommand {
    /// 환경 변수와 `relay/relay.yaml` 을 검증하고(키 참조도 읽어 본다) 정해진 값을 보인다. 키 값은 보이지 않는다.
    Check,
}

#[derive(Subcommand)]
enum MigrateCommand {
    /// DB 의 판과 남은 마이그레이션을 보인다. 아무것도 고치지 않는다.
    Status,
}

#[derive(Args)]
struct LegacySources {
    /// 옛 동기화 서버의 데이터 폴더(`sync.db`).
    #[arg(long, value_name = "DIR")]
    sync_data: Option<PathBuf>,
    /// 옛 릴레이의 데이터 폴더(`relay.db`).
    #[arg(long, value_name = "DIR")]
    relay_data: Option<PathBuf>,
    /// 옛 릴레이의 `relay.yaml`.
    #[arg(long, value_name = "FILE")]
    relay_config: Option<PathBuf>,
}

impl LegacySources {
    fn is_empty(&self) -> bool {
        self.sync_data.is_none() && self.relay_data.is_none() && self.relay_config.is_none()
    }

    fn sources(self) -> MigrateSources {
        MigrateSources {
            sync_data: self.sync_data,
            relay_data: self.relay_data,
            relay_config: self.relay_config,
        }
    }
}

#[derive(Subcommand)]
enum AdminKeyCommand {
    /// 새 관리자 키를 만든다. 이때 한 번만 보이고, 앞 키와 열린 로그인은 무효가 된다.
    Create,
}

#[derive(Args)]
struct PublicUrl {
    /// 기기가 이 서버에 닿는 주소(예: `https://talk.example.ts.net`). 링크의 앞부분이 된다. 환경 변수 PUBLIC_URL.
    #[arg(long)]
    public_url: Option<String>,
}

impl PublicUrl {
    fn get(self) -> Option<String> {
        let url = settings::public_url(self.public_url, &PROCESS);
        link_base(url.as_deref()).map(str::to_owned)
    }
}

#[derive(Subcommand)]
enum InviteCommand {
    /// 초대 링크를 만든다. 링크는 이때 한 번만 보인다.
    Create {
        #[command(flatten)]
        url: PublicUrl,
        /// 생길 계정의 이름. 없으면 메모.
        #[arg(long)]
        name: Option<String>,
        /// 관리자가 알아볼 메모(누구에게 줬는지). 서버에만 남는다.
        #[arg(long, default_value = "")]
        note: String,
        /// 생길 계정의 기기가 릴레이를 쓰지 못하게 한다.
        #[arg(long)]
        no_relay: bool,
        /// 며칠 뒤에 지나는지(1~90).
        #[arg(long, default_value_t = 7)]
        expires_in_days: u32,
        /// 새 계정 대신 이 기존 계정의 복구 초대를 만든다(모든 기기를 잃었을 때). 새 기기는 이 링크와 복구
        /// 암호문구로 동기화 키를 되찾는다. 그 계정에 복구본이 없으면 링크는 붙을 때 거절된다.
        #[arg(long, value_name = "ACCOUNT_ID", conflicts_with_all = ["name", "no_relay"])]
        recover: Option<String>,
    },
    /// 초대 목록.
    List,
    /// 초대를 지운다(쓰지 않은 링크는 더 쓰지 못한다).
    Delete { id: String },
}

#[derive(Subcommand)]
enum AccountCommand {
    /// 계정 목록.
    List,
    /// 초대 없이 계정을 만든다(동기화 없이 릴레이만 쓰는 계정).
    Create {
        #[arg(long)]
        name: String,
        /// 릴레이를 쓰지 못하게 한다.
        #[arg(long)]
        no_relay: bool,
    },
    /// 계정 이름을 바꾼다.
    Rename { id: String, name: String },
    /// 계정의 릴레이 사용을 켜거나 끈다.
    Relay { id: String, state: Switch },
    /// 계정의 한도를 보이거나 바꾼다. 도는 서버가 다음 요청부터 따른다. 저장된 것은 지우지 않는다.
    Limit {
        id: String,
        #[command(flatten)]
        limits: account_limit::Changes,
    },
    /// 계정과 그 기기·봉투·복구본을 지운다. 되돌릴 수 없다.
    Delete {
        id: String,
        /// 지우는 것을 확인한다.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Subcommand)]
enum DeviceCommand {
    /// 기기 목록(해제한 기기 포함).
    List {
        #[arg(long)]
        account: Option<String>,
    },
    /// 릴레이만 쓰는 기기를 만든다. 토큰·연결 링크·QR 은 이때 한 번만 보인다.
    Create {
        #[arg(long, value_name = "ACCOUNT_ID")]
        account: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        url: PublicUrl,
    },
    /// 릴레이 기기를 다른 계정으로 옮긴다. 토큰은 그대로다.
    Move {
        account: String,
        device: String,
        #[arg(long, value_name = "ACCOUNT_ID")]
        to: String,
    },
    /// 기기를 해제한다. 그 기기는 다음 요청부터 401 이다.
    Revoke { account: String, device: String },
}

impl Cli {
    pub fn run(self) -> anyhow::Result<()> {
        // `serve` 는 로그를 따로 켠다.
        if !matches!(self.command, Command::Serve { .. }) {
            show_warnings();
        }
        match self.command {
            Command::Serve {
                listen,
                public_url,
                roles,
                admin_listen,
                admin_public_url,
            } => {
                let flags = Flags {
                    listen,
                    public_url,
                    roles,
                    admin_listen,
                    admin_public_url,
                };
                let settings = Settings::resolve(flags, &PROCESS).map_err(wrong_settings)?;
                serve(
                    settings.listen,
                    ServerOptions {
                        data_dir: self.data_dir,
                        roles: settings.roles,
                        public_url: settings.public_url,
                        admin: settings.admin,
                        migrate_on_start: settings.migrate_on_start,
                        max_sessions: settings.max_sessions,
                        trust_proxy: settings.trust_proxy,
                    },
                )
            }
            Command::Health { listen } => {
                health(settings::listen(listen, &PROCESS).map_err(anyhow::Error::msg)?)
            }
            Command::Config {
                command: ConfigCommand::Check,
            }
            | Command::CheckConfig => check_config(&self.data_dir),
            Command::AdminKey {
                command: AdminKeyCommand::Create,
            } => {
                let key = open(&self.data_dir)?.set_admin_key(now_ms())?;
                println!("admin key: {key}");
                println!("It is shown only now. Any earlier key no longer works.");
                Ok(())
            }
            Command::Invite { command } => invite(&open(&self.data_dir)?, command),
            Command::Account { command } => account(&open(&self.data_dir)?, command),
            Command::Device { command } => device(&open(&self.data_dir)?, command),
            Command::Usage {
                account,
                month,
                by_device,
                upstream,
                json,
            } => {
                let shown = usage_report::Shown {
                    account,
                    month,
                    by_device,
                    upstream,
                    json,
                };
                usage_report::print(&open(&self.data_dir)?, &shown)
            }
            Command::Migrate {
                command: Some(MigrateCommand::Status),
                ..
            } => migrate_status(&self.data_dir),
            Command::Migrate { legacy, .. } if legacy.is_empty() => upgrade(&self.data_dir),
            Command::Migrate { legacy, .. } | Command::ImportLegacy { legacy } => {
                move_old(&self.data_dir, &legacy.sources())
            }
        }
    }
}

fn wrong_settings(problems: Vec<String>) -> anyhow::Error {
    anyhow::anyhow!("wrong settings:\n  {}", problems.join("\n  "))
}

/// 관리 명령이 DB 를 연다. `serve` 처럼 `MIGRATE_ON_START` 를 따른다.
fn open(data_dir: &Path) -> anyhow::Result<Db> {
    let migrate = settings::migrate_on_start(&PROCESS).map_err(anyhow::Error::msg)?;
    open_db(data_dir, migrate)
}

/// 명령의 경고(잠금 없이 연 DB, 잠금을 기다림)는 표준 오류로 낸다. 표준 출력은 키·링크를 파이프로 받는 쪽의 것이다.
fn show_warnings() {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
}

fn serve(listen: SocketAddr, options: ServerOptions) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(true)
        // 컨테이너 로그(파일·수집기)에 색 코드가 섞이지 않게 터미널일 때만 색을 쓴다.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    if let Some(note) = settings::renamed(&PROCESS) {
        tracing::warn!("{note}");
    }
    let runtime = tokio::runtime::Runtime::new()?;
    let server = runtime.block_on(async { Server::open(options) })?;
    let usage = server.usage.clone();
    let result = runtime.block_on(listen_until_stopped(listen, Arc::new(server)));
    // 버려진 업스트림 호출은 런타임이 끝날 때 적히므로 그 뒤에 마지막 몫을 쓴다.
    runtime.shutdown_timeout(Duration::from_secs(5));
    if !usage.flush() {
        tracing::error!("the last usage totals were not written");
    }
    result?;
    tracing::info!("talkloft-server stopped");
    Ok(())
}

async fn listen_until_stopped(listen: SocketAddr, server: Arc<Server>) -> anyhow::Result<()> {
    reload_on_hangup(server.relay.clone())?;
    let stop_devices = shutdown_signal()?;
    let stop_admin = shutdown_signal()?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("listen on {listen}"))?;
    let console = bind_admin(&server).await?;
    if let Some(console) = &console {
        let listen = console.local_addr()?;
        tracing::info!(%listen, "admin console listening");
        if server.db.admin_key_hash()?.is_none() {
            tracing::warn!("no admin key yet; run `talkloft-server admin-key create`");
        }
    }
    let roles = server.options.roles;
    // 포트 0 으로 열었으면 실제 포트를 남긴다.
    let listen = listener.local_addr()?;
    tracing::info!(
        %listen,
        data_dir = %server.options.data_dir.display(),
        sync = roles.sync,
        relay = roles.relay,
        "talkloft-server listening"
    );
    let devices = talkloft_server::run(&server, listener, stop_devices);
    let admin = async {
        match console {
            Some(console) => run_admin(server.clone(), console, stop_admin).await,
            None => Ok(()),
        }
    };
    tokio::try_join!(devices, admin)?;
    Ok(())
}

/// `SIGHUP` 이면 `relay.yaml` 을 다시 읽는다. 릴레이가 꺼져 있어도 받는다 — 받지 않으면 신호의 기본 동작이
/// 프로세스를 끝낸다.
#[cfg(unix)]
fn reload_on_hangup(relay: Option<Arc<RelayStore>>) -> std::io::Result<()> {
    let mut hangup = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())?;
    tokio::spawn(async move {
        while hangup.recv().await.is_some() {
            if let Some(relay) = &relay {
                relay.reload();
            }
        }
    });
    Ok(())
}

#[cfg(not(unix))]
fn reload_on_hangup(_: Option<Arc<RelayStore>>) -> std::io::Result<()> {
    Ok(())
}

/// 멈추라는 신호(`SIGTERM`, ctrl_c)를 받을 준비. 부른 때부터 받으므로 「listening」 로그보다 먼저 부른다 — 그 뒤에
/// 등록하면 사이에 온 신호가 기본 동작으로 프로세스를 끝낸다. 포트마다 하나씩 만든다.
#[cfg(unix)]
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()> + Send + 'static> {
    use tokio::signal::unix::{SignalKind, signal};
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()> + Send + 'static> {
    let mut ctrl_c = tokio::signal::windows::ctrl_c()?;
    Ok(async move {
        ctrl_c.recv().await;
    })
}

fn health(listen: SocketAddr) -> anyhow::Result<()> {
    let mut addr = listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
    }
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(
        stream,
        "GET {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n",
        path::HEALTH
    )?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply)?;
    if reply.starts_with("HTTP/1.1 200") {
        println!("ok");
        Ok(())
    } else {
        bail!(
            "unexpected health reply: {}",
            reply.lines().next().unwrap_or("")
        )
    }
}

/// 환경 변수, 데이터 폴더, `relay.yaml` 을 모두 보고 틀린 것을 한 번에 낸다.
fn check_config(data_dir: &Path) -> anyhow::Result<()> {
    let mut problems = Vec::new();
    println!("data folder: {}", data_dir.display());
    match Settings::resolve(Flags::default(), &PROCESS) {
        Ok(settings) => show_settings(&settings),
        Err(wrong) => problems.extend(wrong),
    }
    if let Some(note) = settings::renamed(&PROCESS) {
        eprintln!("note: {note}");
    }
    match refuse_legacy_folder(data_dir).and_then(|()| Ok(version_in(data_dir)?)) {
        Ok(version) => println!("database: {}", describe_version(version)),
        Err(e) => problems.push(format!("database: {e:#}")),
    }
    if let Err(e) = check_relay(data_dir) {
        problems.push(format!("{e:#}"));
    }
    if !problems.is_empty() {
        bail!("{}", problems.join("\n"));
    }
    println!("ok");
    Ok(())
}

fn show_settings(settings: &Settings) {
    let or_none = |url: Option<String>| url.unwrap_or_else(|| "not set".to_owned());
    println!("listen: {}", settings.listen);
    let public_url = settings.public_url.as_deref().map(without_login);
    println!("public address: {}", or_none(public_url));
    println!("sync: {}", on_off(settings.roles.sync));
    println!("relay: {}", on_off(settings.roles.relay));
    match &settings.admin {
        None => println!("admin console: off"),
        Some(admin) => {
            println!("admin console: {}", admin.listen);
            let url = admin.public_url.as_ref().map(ToString::to_string);
            println!("admin public address: {}", or_none(url));
        }
    }
    println!("migrate on start: {}", settings.migrate_on_start);
    println!("relay sessions at once: {}", settings.max_sessions);
    let trusted = settings.trust_proxy.is_some();
    println!("trusted proxies: {}", if trusted { "set" } else { "none" });
}

/// 주소에 적힌 사용자 이름과 비밀번호를 가린다.
fn without_login(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            match rest[..host_end].rfind('@') {
                Some(at) => format!("{scheme}://****{}", &rest[at..]),
                None => url.to_owned(),
            }
        }
        None => url.to_owned(),
    }
}

fn check_relay(data_dir: &Path) -> anyhow::Result<()> {
    let config = RelayConfig::load(&data_dir.join(RELAY_DIR).join("relay.yaml"))?;
    let missing = config.missing_keys();
    if !missing.is_empty() {
        bail!("unreadable API keys:\n{}", missing.join("\n"));
    }
    let upstreams = Upstreams::build(&config)?;
    if config == RelayConfig::empty() {
        println!("relay.yaml is missing or lists no upstream");
    }
    for row in upstreams.info() {
        println!(
            "{:?}\t{}\t{}\t{:?}",
            row.role, row.id, row.host, row.destination
        );
    }
    Ok(())
}

fn describe_version(version: Option<u32>) -> String {
    match version {
        None => "none yet; it is created when the server starts or migrates".to_owned(),
        Some(v) if v < SCHEMA_VERSION => {
            format!("version {v}, {} to apply", SCHEMA_VERSION - v)
        }
        Some(v) if v > SCHEMA_VERSION => {
            format!("version {v}, newer than this server's version {SCHEMA_VERSION}")
        }
        Some(v) => format!("version {v}, up to date"),
    }
}

fn migrate_status(data_dir: &Path) -> anyhow::Result<()> {
    refuse_legacy_folder(data_dir)?;
    println!("database: {}", describe_version(version_in(data_dir)?));
    Ok(())
}

fn upgrade(data_dir: &Path) -> anyhow::Result<()> {
    let before = migrate_db(data_dir)?;
    if before == SCHEMA_VERSION {
        println!("nothing to do; the database is at version {SCHEMA_VERSION}");
    } else {
        println!("migrated the database from version {before} to {SCHEMA_VERSION}");
    }
    Ok(())
}

fn invite(db: &Db, command: InviteCommand) -> anyhow::Result<()> {
    match command {
        InviteCommand::Create {
            url,
            name,
            note,
            no_relay,
            expires_in_days,
            recover,
        } => {
            let ttl_ms = invite_ttl_ms(expires_in_days).with_context(|| {
                format!(
                    "--expires-in-days must be {} to {}",
                    INVITE_DAYS.start(),
                    INVITE_DAYS.end()
                )
            })?;
            let (info, code, prefix) = match &recover {
                None => {
                    let new = NewInvite {
                        account_name: name.as_deref().unwrap_or(""),
                        note: &note,
                        relay_enabled: !no_relay,
                        ttl_ms,
                    };
                    let (info, code) = db.create_invite(now_ms(), &new)?;
                    (info, code, path::INVITE_LINK_PREFIX)
                }
                Some(account) => {
                    let (info, code) = db
                        .create_recovery_invite(account, now_ms(), ttl_ms, &note)
                        .with_context(|| {
                            format!("create a recovery invite for account {account}")
                        })?;
                    if !db
                        .accounts()?
                        .iter()
                        .any(|a| a.id == *account && a.has_recovery_key)
                    {
                        eprintln!(
                            "warning: account {account} has no recovery key; the device will be refused when it connects"
                        );
                    }
                    (info, code, path::RECOVER_LINK_PREFIX)
                }
            };
            let url = url.get();
            println!("invite: {}", info.id);
            println!("expires: {}", time(info.expires_at));
            match &url {
                Some(url) => println!("link: {}", invite_link(url, prefix, &code)),
                None => {
                    println!("code: {code}");
                    eprintln!(
                        "note: pass --public-url (or PUBLIC_URL) to print the full invite link: \
                         <server url>{prefix}<code>"
                    );
                }
            }
            println!("The link is shown only now. It works once.");
        }
        InviteCommand::List => {
            println!("id\tcreated\texpires\tused\taccount\trecovers\tname\trelay\tnote");
            for i in db.invites()? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    i.id,
                    time(i.created_at),
                    time(i.expires_at),
                    i.used_at.map_or("-".to_owned(), time),
                    i.account_id.as_deref().unwrap_or("-"),
                    i.recover_account_id.as_deref().unwrap_or("-"),
                    i.account_name,
                    on_off(i.relay_enabled),
                    i.note
                );
            }
        }
        InviteCommand::Delete { id } => {
            db.delete_invite(&id)
                .with_context(|| format!("delete invite {id}"))?;
            println!("deleted invite {id}");
        }
    }
    Ok(())
}

fn account(db: &Db, command: AccountCommand) -> anyhow::Result<()> {
    match command {
        AccountCommand::List => {
            println!(
                "id\tname\tcreated\tdevices\trelay\tlast_seen\trows\tlast_seq\tkey_version\trecovery_key"
            );
            for a in db.accounts()? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    a.id,
                    a.name,
                    time(a.created_at),
                    a.devices,
                    on_off(a.relay_enabled),
                    a.last_seen_at.map_or("-".to_owned(), time),
                    a.rows,
                    a.last_seq,
                    a.key_version,
                    if a.has_recovery_key { "yes" } else { "no" }
                );
            }
        }
        AccountCommand::Create { name, no_relay } => {
            let id = db.create_account(&name, !no_relay, now_ms())?;
            println!("account: {id}");
        }
        AccountCommand::Rename { id, name } => {
            db.rename_account(&id, &name)
                .with_context(|| format!("rename account {id}"))?;
            println!("renamed account {id}");
        }
        AccountCommand::Relay { id, state } => {
            let enabled = matches!(state, Switch::On);
            db.set_relay_enabled(&id, enabled)
                .with_context(|| format!("change account {id}"))?;
            println!("relay {} for account {id}", on_off(enabled));
        }
        AccountCommand::Limit { id, limits } => account_limit::run(db, &id, &limits)?,
        AccountCommand::Delete { id, yes } => {
            if !yes {
                bail!(
                    "deleting account {id} removes its devices and all its encrypted rows; pass --yes to confirm"
                );
            }
            db.delete_account(&id)
                .with_context(|| format!("delete account {id}"))?;
            println!("deleted account {id}");
        }
    }
    Ok(())
}

fn device(db: &Db, command: DeviceCommand) -> anyhow::Result<()> {
    match command {
        DeviceCommand::List { account } => {
            println!("account\tdevice\tname\tkind\tconnected\tlast_seen\trevoked");
            for d in db.all_devices(account.as_deref())? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    d.account_id,
                    d.id,
                    d.name,
                    match d.access {
                        Access::Full => "full",
                        Access::Relay => "relay",
                    },
                    time(d.connected_at),
                    time(d.last_seen_at),
                    d.revoked_at.map_or("-".to_owned(), time)
                );
            }
        }
        DeviceCommand::Create { account, name, url } => {
            // 기기가 읽지 못할 주소면 기기를 만들기 전에 거절한다 — 만든 뒤에 실패하면 토큰을 볼 길이 없다.
            let url = url.get();
            if url.as_deref().is_some_and(|url| !is_link_base(url)) {
                bail!("--public-url is not an http(s) address");
            }
            let (id, token) = db
                .create_relay_device(&account, &name, now_ms())
                .with_context(|| format!("create a device in account {account}"))?;
            println!("device: {id}");
            println!("token: {token}");
            match &url {
                Some(url) => {
                    let uri = relay_link(url, &token)
                        .context("--public-url is not an http(s) address")?;
                    println!();
                    println!("connection link (paste on the desktop, or scan on Android):");
                    println!("{uri}");
                    println!();
                    print!("{}", talkloft_relay::qr::render(&uri)?);
                }
                None => println!(
                    "no --public-url (PUBLIC_URL); the device takes the server address and this token separately"
                ),
            }
            println!("The token is shown only now.");
            if db
                .accounts()?
                .iter()
                .any(|a| a.id == account && !a.relay_enabled)
            {
                eprintln!(
                    "warning: relay is off for this account, so the device will be refused; run \
                     `talkloft-server account relay {account} on`"
                );
            }
        }
        DeviceCommand::Move {
            account,
            device,
            to,
        } => {
            db.move_relay_device(&account, &device, &to)
                .with_context(|| format!("move device {device}"))?;
            println!("moved device {device} to account {to}");
        }
        DeviceCommand::Revoke { account, device } => {
            db.revoke(&account, &device, now_ms())
                .with_context(|| format!("revoke device {device}"))?;
            println!("revoked device {device}");
        }
    }
    Ok(())
}

fn move_old(data_dir: &Path, sources: &MigrateSources) -> anyhow::Result<()> {
    println!("Stop the old servers before moving, or the newest changes are left behind.");
    let report = migrate(data_dir, sources, now_ms())?;
    println!("moved into {}", data_dir.display());
    println!("accounts: {}", report.accounts);
    println!("relay devices: {}", report.relay_devices);
    if !report.unreadable_keys.is_empty() {
        println!(
            "API keys that cannot be read here (give the new server the same variables and files):"
        );
        for key in &report.unreadable_keys {
            println!("  {key}");
        }
    }
    for name in unfinished(data_dir)? {
        println!(
            "left over from an earlier move: {}; delete it if no other migrate is running",
            data_dir.join(name).display()
        );
    }
    println!(
        "After the new server has been used, do not go back to the old servers: devices would miss changes."
    );
    Ok(())
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn time(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(|_| ms.to_string(), |t| t.to_string())
}
