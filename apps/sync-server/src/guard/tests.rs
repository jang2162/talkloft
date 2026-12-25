use super::*;

const MIB: usize = 1024 * 1024;

/// 함께 메모리에 드는 본문은 두 자리의 합을 넘지 않고, 큰 푸시가 막혀도 보통 푸시는 지나간다.
#[tokio::test(start_paused = true)]
async fn push_bodies_share_a_fixed_amount_of_memory() {
    let guard = Guard::new(None);
    let large = guard.push_room("A", Some(100 * MIB)).await.unwrap();
    let mut small = Vec::new();
    for i in 0..SMALL_POOL_BYTES / SMALL_PUSH_BYTES {
        let account = format!("S{i}");
        small.push(
            guard
                .push_room(&account, Some(SMALL_PUSH_BYTES))
                .await
                .unwrap(),
        );
    }
    assert!(guard.push_room("B", Some(100 * MIB)).await.is_none());
    // 크기를 알리지 않은 본문은 큰 것으로 본다.
    assert!(guard.push_room("B", None).await.is_none());
    assert!(guard.push_room("B", Some(1)).await.is_none());
    small.pop();
    assert!(guard.push_room("B", Some(1)).await.is_some());
    drop(large);
    assert!(guard.push_room("B", None).await.is_some());
}

/// 겹친 푸시는 거절하지 않고 기다리게 한다.
#[tokio::test(start_paused = true)]
async fn an_account_waits_for_its_own_pushes() {
    let guard = Arc::new(Guard::new(None));
    let mut held = Vec::new();
    for _ in 0..PUSHES_PER_ACCOUNT {
        held.push(guard.push_room("A", Some(1)).await.unwrap());
    }
    assert!(guard.push_room("B", Some(1)).await.is_some());
    let waiting = {
        let guard = Arc::clone(&guard);
        tokio::spawn(async move { guard.push_room("A", Some(1)).await.is_some() })
    };
    tokio::time::sleep(PUSH_WAIT / 2).await;
    held.pop();
    assert!(waiting.await.unwrap());
    drop(held);
    guard.push_room("C", Some(1)).await.unwrap();
    assert_eq!(lock(&guard.accounts).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn requests_are_counted_by_the_minute() {
    let guard = Guard::new(None);
    assert!(guard.request("A", 0).is_err());
    assert!(guard.request("A", 2).is_ok());
    assert!(guard.request("A", 2).is_ok());
    assert_eq!(guard.request("A", 2), Err(MINUTE));
    assert!(guard.request("B", 2).is_ok());
    tokio::time::advance(MINUTE).await;
    assert!(guard.request("A", 2).is_ok());
}

fn forwarded(values: &[&str]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for value in values {
        headers.append("x-forwarded-for", value.parse().unwrap());
    }
    headers
}

#[test]
fn the_client_address_is_read_only_from_trusted_proxies() {
    let trusted: TrustedProxies = "loopback, 10.0.0.0/8".parse().unwrap();
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    for (peer, headers, expected) in [
        ("203.0.113.9", vec!["1.1.1.1"], "203.0.113.9"),
        ("127.0.0.1", vec![], "127.0.0.1"),
        ("::ffff:127.0.0.1", vec!["1.1.1.1"], "1.1.1.1"),
        // 왼쪽은 보낸 쪽이 지어낸 것일 수 있다.
        ("127.0.0.1", vec!["9.9.9.9, 1.1.1.1, 10.0.0.2"], "1.1.1.1"),
        ("127.0.0.1", vec!["9.9.9.9", "1.1.1.1"], "1.1.1.1"),
        ("127.0.0.1", vec!["1.1.1.1, junk"], "127.0.0.1"),
    ] {
        let found = trusted.client(&forwarded(&headers), ip(peer));
        assert_eq!(found, ip(expected), "{peer} {headers:?}");
    }
    for wrong in [
        "",
        "true",
        "1",
        "0.0.0.0/0",
        "::/0",
        "10.0.0.0/33",
        "proxy",
        "loopback,",
    ] {
        assert!(wrong.parse::<TrustedProxies>().is_err(), "{wrong}");
    }
}

#[test]
fn connection_attempts_are_counted_only_behind_a_trusted_proxy() {
    let peer = Some("127.0.0.1".parse().unwrap());
    let open = Guard::new(None);
    let behind = Guard::new(Some("loopback".parse().unwrap()));
    for _ in 0..CONNECTS_PER_MINUTE {
        assert!(open.connect(&forwarded(&["1.1.1.1"]), peer).is_ok());
        assert!(behind.connect(&forwarded(&["2001:db8::1"]), peer).is_ok());
    }
    assert!(open.connect(&forwarded(&["1.1.1.1"]), peer).is_ok());
    assert!(behind.connect(&forwarded(&["2001:db8::2"]), peer).is_err());
    assert!(
        behind
            .connect(&forwarded(&["2001:db8:0:1::1"]), peer)
            .is_ok()
    );
}
