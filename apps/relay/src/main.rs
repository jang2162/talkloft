//! `talkloft-relay` 실행 파일: `serve` 와 관리 하위 명령(D-74 「인증」: `token create --name`·`token list`·
//! `token revoke`). 웹 관리 화면은 없다. 관리 명령은 서버가 도는 동안에도 같은 DB 파일을 연다(WAL).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use talkloft_relay::{
    AppState, DEFAULT_LISTEN, Db, HealthTiming, RelayConfig, SessionSettings, Upstreams, now_ms,
};
use talkloft_relay_proto::{ConnectUri, path};

#[derive(Parser)]
#[command(name = "talkloft-relay", version, about = "talkloft model relay")]
struct Cli {
    /// SQLite 파일(`relay.db`, 토큰 해시)을 둘 폴더.
    #[arg(
        long,
        env = "TALKLOFT_RELAY_DATA_DIR",
        default_value = "./data",
        global = true
    )]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// HTTP 로 듣는다. TLS 는 앞단(Tailscale, 리버스 프록시)이 맡는다. `SIGHUP` 이면 설정 파일을 다시 읽는다.
    Serve {
        #[arg(long, env = "TALKLOFT_RELAY_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
        /// 업스트림 설정 파일(`relay.yaml`).
        #[arg(long, env = "TALKLOFT_RELAY_CONFIG", default_value = "./relay.yaml")]
        config: PathBuf,
    },
    /// 설정 파일을 읽고 검증만 한다(키 참조도 읽어 본다). 서버를 띄우지 않는다.
    CheckConfig {
        #[arg(long, env = "TALKLOFT_RELAY_CONFIG", default_value = "./relay.yaml")]
        config: PathBuf,
    },
    /// 서버가 응답하는지 본다(컨테이너 상태 확인). 0.0.0.0 은 127.0.0.1 로 묻는다.
    Health {
        #[arg(long, env = "TALKLOFT_RELAY_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
    },
    /// 기기 토큰.
    Token {
        #[command(subcommand)]
        command: TokenCommand,
    },
}

#[derive(Subcommand)]
enum TokenCommand {
    /// 기기 하나의 토큰을 만든다. 토큰·연결 URI·QR 은 이때 한 번만 보인다(서버에는 해시만 남는다).
    Create {
        /// 기기 이름(요청 로그와 `token list` 에 보인다).
        #[arg(long)]
        name: String,
        /// 기기가 이 릴레이에 닿는 주소(예: `https://relay.home.ts.net`). 연결 URI 의 뒷부분이 된다.
        #[arg(long, env = "TALKLOFT_RELAY_PUBLIC_URL")]
        public_url: Option<String>,
    },
    /// 토큰 목록(이름·만든 때·마지막으로 쓴 때). 토큰 값은 보이지 않는다.
    List,
    /// 토큰을 해제한다. 그 기기는 다음 요청부터 401 이다.
    Revoke { name: String },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve { listen, config } => serve(&cli.data_dir, listen, &config),
        Command::CheckConfig { config } => check_config(&config),
        Command::Health { listen } => health(listen),
        Command::Token { command } => token(&open(&cli.data_dir)?, command),
    }
}

fn open(data_dir: &Path) -> anyhow::Result<Db> {
    Db::open_in(data_dir).with_context(|| format!("open the database in {}", data_dir.display()))
}

fn load(config: &Path) -> anyhow::Result<Upstreams> {
    let parsed = RelayConfig::load(config)?;
    Ok(Upstreams::build(&parsed)?)
}

fn check_config(config: &Path) -> anyhow::Result<()> {
    let upstreams = load(config)?;
    for row in upstreams.info() {
        println!(
            "{:?}\t{}\t{}\t{:?}",
            row.role, row.id, row.host, row.destination
        );
    }
    println!("ok");
    Ok(())
}

fn serve(data_dir: &Path, listen: SocketAddr, config: &Path) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(true)
        // 컨테이너 로그(파일·수집기)에 색 코드가 섞이지 않게 터미널일 때만 색을 쓴다.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let db = Arc::new(open(data_dir)?);
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let upstreams = load(config)?;
        upstreams.start_checks(HealthTiming::default());
        let state = AppState::new(db, upstreams, SessionSettings::default());
        tokio::spawn(reload_on_hangup(state.clone(), config.to_path_buf()));
        let listener = talkloft_relay::bind(listen)
            .await
            .with_context(|| format!("listen on {listen}"))?;
        tracing::info!(%listen, data_dir = %data_dir.display(), "talkloft-relay listening");
        talkloft_relay::serve(state, listener, shutdown_signal()).await?;
        tracing::info!("talkloft-relay stopped");
        anyhow::Ok(())
    })
}

/// `SIGHUP` 이면 설정 파일을 다시 읽는다. 읽지 못하면 앞 묶음을 그대로 쓴다.
async fn reload_on_hangup(state: AppState, config: PathBuf) {
    #[cfg(unix)]
    {
        let Ok(mut hangup) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::hangup())
        else {
            return;
        };
        while hangup.recv().await.is_some() {
            match load(&config) {
                Ok(upstreams) => {
                    upstreams.start_checks(HealthTiming::default());
                    state.replace_upstreams(upstreams);
                    tracing::info!("relay.yaml reloaded");
                }
                Err(e) => {
                    tracing::error!(error = %e, "relay.yaml not reloaded; keeping the previous upstreams")
                }
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (state, config);
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

fn health(listen: SocketAddr) -> anyhow::Result<()> {
    let mut addr = listen;
    if addr.ip().is_unspecified() {
        addr.set_ip(std::net::Ipv4Addr::LOCALHOST.into());
    }
    let addr = addr
        .to_socket_addrs()?
        .next()
        .context("no address to check")?;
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

fn token(db: &Db, command: TokenCommand) -> anyhow::Result<()> {
    match command {
        TokenCommand::Create { name, public_url } => {
            // compose 가 빈 값으로 넘길 수 있다. 빈 주소는 「주소 없음」이다.
            let public_url = public_url.filter(|u| !u.trim().is_empty());
            let created = db.create(&name, now_ms())?;
            println!("token for `{}` (shown once):", created.name);
            println!("{}", created.token);
            match public_url {
                Some(url) => {
                    let uri = ConnectUri {
                        base_url: url.trim().trim_end_matches('/').to_owned(),
                        token: created.token.clone(),
                    }
                    .to_uri();
                    // 주소 꼴이 틀렸으면 기기가 읽지 못한다. 여기서 먼저 본다.
                    ConnectUri::parse(&uri).context("--public-url is not an http(s) address")?;
                    println!();
                    println!("connection link (paste on the desktop, or scan on Android):");
                    println!("{uri}");
                    println!();
                    print!("{}", talkloft_relay::qr::render(&uri)?);
                }
                None => println!(
                    "\nno --public-url (TALKLOFT_RELAY_PUBLIC_URL); the device takes the relay address and this token separately"
                ),
            }
            Ok(())
        }
        TokenCommand::List => {
            for row in db.list()? {
                println!(
                    "{}\tcreated {}\tlast used {}",
                    row.name,
                    timestamp(row.created_at),
                    row.last_used_at.map_or("never".to_owned(), timestamp)
                );
            }
            Ok(())
        }
        TokenCommand::Revoke { name } => {
            db.revoke(&name)?;
            println!(
                "revoked `{}`. If the device also syncs, revoke it on the sync server too.",
                name.trim()
            );
            Ok(())
        }
    }
}

fn timestamp(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(|_| ms.to_string(), |t| t.to_string())
}
