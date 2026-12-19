//! `talkloft-sync-server` 실행 파일: `serve` 와 관리 하위 명령(D-71 「서버」: 초대 만들기·지우기, 계정·기기 목록,
//! 계정 지우기). 웹 관리 화면은 없다. 관리 명령은 서버가 도는 동안에도 같은 DB 파일을 연다(WAL).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use talkloft_sync_proto::path;
use talkloft_sync_server::db::NewInvite;
use talkloft_sync_server::{DEFAULT_LISTEN, Db, now_ms};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Parser)]
#[command(
    name = "talkloft-sync-server",
    version,
    about = "talkloft self-hosted sync server"
)]
struct Cli {
    /// SQLite 파일(`server.db`)을 둘 폴더.
    #[arg(
        long,
        env = "TALKLOFT_SYNC_DATA_DIR",
        default_value = "./data",
        global = true
    )]
    data_dir: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// HTTP 로 듣는다. TLS 는 앞단(Tailscale, 리버스 프록시)이 맡는다.
    Serve {
        #[arg(long, env = "TALKLOFT_SYNC_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
    },
    /// 서버가 응답하는지 본다(컨테이너 상태 확인). 0.0.0.0 은 127.0.0.1 로 묻는다.
    Health {
        #[arg(long, env = "TALKLOFT_SYNC_LISTEN", default_value = DEFAULT_LISTEN)]
        listen: SocketAddr,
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
}

#[derive(Subcommand)]
enum InviteCommand {
    /// 초대 링크를 만든다. 링크는 이때 한 번만 보인다.
    Create {
        /// 기기가 이 서버에 닿는 주소(예: `https://sync.example.ts.net`). 초대 링크의 앞부분이 된다.
        #[arg(long, env = "TALKLOFT_SYNC_PUBLIC_URL")]
        public_url: Option<String>,
        /// 며칠 뒤에 지나는지.
        #[arg(long, default_value_t = 7)]
        expires_in_days: u32,
        /// 관리자가 알아볼 메모(누구에게 줬는지). 서버에만 남는다.
        #[arg(long, default_value = "")]
        note: String,
        /// 새 계정 대신 이 기존 계정의 복구 초대를 만든다(모든 기기를 잃었을 때). 새 기기는 이 링크와 복구
        /// 암호문구로 동기화 키를 되찾는다. 그 계정에 복구본이 없으면 링크는 붙을 때 거절된다.
        #[arg(long, value_name = "ACCOUNT_ID")]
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
    /// 계정과 그 기기·봉투·복구본을 지운다. 되돌릴 수 없다.
    Delete {
        id: String,
        /// 지우는 것을 확인한다.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum DeviceCommand {
    /// 기기 목록(해제한 기기 포함).
    List {
        #[arg(long)]
        account: Option<String>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Serve { listen } => serve(&cli.data_dir, listen),
        Command::Health { listen } => health(listen),
        Command::Invite { command } => invite(&open(&cli.data_dir)?, command),
        Command::Account { command } => account(&open(&cli.data_dir)?, command),
        Command::Device { command } => device(&open(&cli.data_dir)?, command),
    }
}

fn open(data_dir: &std::path::Path) -> anyhow::Result<Db> {
    Db::open_in(data_dir).with_context(|| format!("open the database in {}", data_dir.display()))
}

fn serve(data_dir: &std::path::Path, listen: SocketAddr) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_target(true)
        // 컨테이너 로그(파일·수집기)에 색 코드가 섞이지 않게 터미널일 때만 색을 쓴다.
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let db = Arc::new(open(data_dir)?);
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async move {
        let listener = talkloft_sync_server::bind(listen)
            .await
            .with_context(|| format!("listen on {listen}"))?;
        tracing::info!(%listen, data_dir = %data_dir.display(), "talkloft-sync-server listening");
        talkloft_sync_server::serve(db, listener, shutdown_signal()).await?;
        tracing::info!("talkloft-sync-server stopped");
        anyhow::Ok(())
    })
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

fn invite(db: &Db, command: InviteCommand) -> anyhow::Result<()> {
    match command {
        InviteCommand::Create {
            public_url,
            expires_in_days,
            note,
            recover,
        } => {
            // compose 가 빈 값으로 넘길 수 있다. 빈 주소는 「주소 없음」이다.
            let public_url = public_url.filter(|u| !u.trim().is_empty());
            let ttl = i64::from(expires_in_days) * DAY_MS;
            let (info, code, prefix) = match &recover {
                None => {
                    let new = NewInvite {
                        account_name: "",
                        note: &note,
                        relay_enabled: true,
                        ttl_ms: ttl,
                    };
                    let (info, code) = db.create_invite(now_ms(), &new)?;
                    (info, code, path::INVITE_LINK_PREFIX)
                }
                Some(account) => {
                    let (info, code) = db
                        .create_recovery_invite(account, now_ms(), ttl, &note)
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
            println!("invite: {}", info.id);
            println!("expires: {}", time(info.expires_at));
            match public_url {
                Some(url) => println!("link: {}{prefix}{code}", url.trim().trim_end_matches('/')),
                None => {
                    println!("code: {code}");
                    eprintln!(
                        "note: pass --public-url (or TALKLOFT_SYNC_PUBLIC_URL) to print the full invite link: \
                         <server url>{prefix}<code>"
                    );
                }
            }
            println!("The link is shown only now. It works once.");
        }
        InviteCommand::List => {
            println!("id\tcreated\texpires\tused\taccount\trecovers\tnote");
            for i in db.invites()? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    i.id,
                    time(i.created_at),
                    time(i.expires_at),
                    i.used_at.map_or("-".to_owned(), time),
                    i.account_id.as_deref().unwrap_or("-"),
                    i.recover_account_id.as_deref().unwrap_or("-"),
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
            println!("id\tcreated\tdevices\trows\tlast_seq\tkey_version\trecovery_key");
            for a in db.accounts()? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    a.id,
                    time(a.created_at),
                    a.devices,
                    a.rows,
                    a.last_seq,
                    a.key_version,
                    if a.has_recovery_key { "yes" } else { "no" }
                );
            }
        }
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
            println!("account\tdevice\tname\tconnected\tlast_seen\trevoked");
            for d in db.all_devices(account.as_deref())? {
                println!(
                    "{}\t{}\t{}\t{}\t{}\t{}",
                    d.account_id,
                    d.id,
                    d.name,
                    time(d.connected_at),
                    time(d.last_seen_at),
                    d.revoked_at.map_or("-".to_owned(), time)
                );
            }
        }
    }
    Ok(())
}

fn time(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map_or_else(|_| ms.to_string(), |t| t.to_string())
}
