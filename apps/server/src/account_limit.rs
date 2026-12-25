//! `account limit` 명령(D-99): 계정의 한도를 보이고 바꾼다.

use std::str::FromStr;

use anyhow::Context;
use clap::Args;
use talkloft_sync_server::Db;
use talkloft_sync_server::db::LimitKind;

/// `none` 이면 한도를 없앤다. 0 은 「쓰지 못함」이다.
#[derive(Clone, Copy, Debug)]
pub struct Value(Option<u64>);

impl FromStr for Value {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "none" {
            return Ok(Self(None));
        }
        // 가장 큰 단위(시간)로 곱해도 DB 의 칸(i64)에 드는 값까지만 받는다.
        match text.parse::<u64>() {
            Ok(n) if n <= 1_000_000_000_000 => Ok(Self(Some(n))),
            _ => Err("use a whole number, or `none` for no limit".to_owned()),
        }
    }
}

/// 주지 않은 한도는 그대로 둔다. 하나도 주지 않으면 지금 한도만 보인다.
#[derive(Args)]
pub struct Changes {
    /// 한 달(UTC)에 말할 수 있는 시간. `none` 은 한도 없음, 0 은 쓰지 못함.
    #[arg(long, value_name = "N|none")]
    audio_hours: Option<Value>,
    /// 한 달(UTC)에 쓸 수 있는 정리 토큰(입력 + 출력).
    #[arg(long, value_name = "N|none")]
    tokens: Option<Value>,
    /// 동시에 처리하는 발화 수.
    #[arg(long, value_name = "N|none")]
    concurrent: Option<Value>,
    /// 동기화가 저장하는 양(MB, 100만 바이트). 줄여도 저장된 것은 지우지 않는다.
    #[arg(long, value_name = "N|none")]
    storage_mb: Option<Value>,
    /// 연결한 기기 수.
    #[arg(long, value_name = "N|none")]
    devices: Option<Value>,
    /// 1분 동기화 요청 수. 첫 동기화는 짧은 때에 100번 넘게 부를 수 있다.
    #[arg(long, value_name = "N|none")]
    requests_per_minute: Option<Value>,
}

/// (종류, 보이는 이름, DB 의 값으로 바꾸는 배수).
const SHOWN: [(LimitKind, &str, u64); 6] = [
    (LimitKind::AudioMs, "audio hours per month", 3_600_000),
    (LimitKind::Tokens, "tokens per month", 1),
    (LimitKind::Concurrent, "dictations at once", 1),
    (LimitKind::StorageBytes, "storage MB", 1_000_000),
    (LimitKind::Devices, "devices", 1),
    (LimitKind::RequestsPerMinute, "sync requests per minute", 1),
];

impl Changes {
    fn given(&self, kind: LimitKind) -> Option<Value> {
        match kind {
            LimitKind::AudioMs => self.audio_hours,
            LimitKind::Tokens => self.tokens,
            LimitKind::Concurrent => self.concurrent,
            LimitKind::StorageBytes => self.storage_mb,
            LimitKind::Devices => self.devices,
            LimitKind::RequestsPerMinute => self.requests_per_minute,
        }
    }
}

pub fn run(db: &Db, id: &str, changes: &Changes) -> anyhow::Result<()> {
    let changed: Vec<(LimitKind, Option<u64>)> = SHOWN
        .iter()
        .filter_map(|(kind, _, unit)| {
            let Value(value) = changes.given(*kind)?;
            Some((*kind, value.map(|n| n * unit)))
        })
        .collect();
    // 바꿀 것이 없어도 계정이 있는지 본다.
    db.set_limits(id, &changed)
        .with_context(|| format!("change the limits of account {id}"))?;
    let limits = db.limits(id)?;
    for (kind, name, unit) in SHOWN {
        match limits.get(kind) {
            None => println!("{name}: no limit"),
            Some(value) => println!("{name}: {}", value / unit),
        }
    }
    Ok(())
}
