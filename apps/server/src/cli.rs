//! 명령 줄: `serve` 와 `health`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use talkloft_server::{DEFAULT_LISTEN, RelayStore, Roles, Server, ServerOptions};
use talkloft_sync_proto::path;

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
        #[arg(long, env = "TALKLOFT_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
        /// 기기가 이 서버에 닿는 주소.
        #[arg(long, env = "TALKLOFT_PUBLIC_URL")]
        public_url: Option<String>,
        /// 켜는 쪽: `sync,relay`(기본), `sync`, `relay`.
        #[arg(long, env = "TALKLOFT_ROLES")]
        roles: Option<String>,
    },
    /// 서버가 응답하는지 본다(컨테이너 상태 확인). 0.0.0.0 은 127.0.0.1 로 묻는다.
    Health {
        #[arg(long, env = "TALKLOFT_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
    },
}

impl Cli {
    pub fn run(self) -> anyhow::Result<()> {
        match self.command {
            Command::Serve {
                listen,
                public_url,
                roles,
            } => {
                // compose 는 정하지 않은 값을 빈 값으로 넘긴다.
                let given = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
                let roles = given(roles)
                    .as_deref()
                    .unwrap_or("sync,relay")
                    .parse::<Roles>()
                    .map_err(anyhow::Error::msg)
                    .context("TALKLOFT_ROLES")?;
                serve(
                    listen,
                    ServerOptions {
                        data_dir: self.data_dir,
                        roles,
                        public_url: given(public_url),
                        admin: None,
                    },
                )
            }
            Command::Health { listen } => health(listen),
        }
    }
}

fn serve(listen: SocketAddr, options: ServerOptions) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(true)
        // 컨테이너 로그(파일·수집기)에 색 코드가 섞이지 않게 터미널일 때만 색을 쓴다.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let server = Server::open(options)?;
        reload_on_hangup(server.relay.clone())?;
        let listener = tokio::net::TcpListener::bind(listen)
            .await
            .with_context(|| format!("listen on {listen}"))?;
        let roles = server.options.roles;
        tracing::info!(
            %listen,
            data_dir = %server.options.data_dir.display(),
            sync = roles.sync,
            relay = roles.relay,
            "talkloft-server listening"
        );
        talkloft_server::run(&server, listener, shutdown_signal()).await?;
        tracing::info!("talkloft-server stopped");
        anyhow::Ok(())
    })
}

/// `SIGHUP` 이면 `relay.yaml` 을 다시 읽는다. 릴레이가 꺼져 있어도 받는다 — 받지 않으면 신호의 기본 동작이
/// 프로세스를 끝낸다.
#[cfg(unix)]
fn reload_on_hangup(relay: Option<std::sync::Arc<RelayStore>>) -> std::io::Result<()> {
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
fn reload_on_hangup(_: Option<std::sync::Arc<RelayStore>>) -> std::io::Result<()> {
    Ok(())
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
