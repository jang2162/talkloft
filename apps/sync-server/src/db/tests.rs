use talkloft_sync_proto::{Envelope, LINK_TOKEN_TTL_MS, PushRow, WrappedKey};

use super::*;

const T0: i64 = 1_800_000_000_000;
const WEEK: i64 = 7 * 24 * 3_600_000;

fn db() -> (Db, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    (Db::open_in(dir.path()).unwrap(), dir)
}

fn envelope(row_id: &str, tag: &str) -> Envelope {
    Envelope {
        row_id: row_id.to_owned(),
        collection: "profile".to_owned(),
        key_version: 1,
        nonce: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned(),
        ciphertext: tag.to_owned(),
    }
}

fn row(row_id: &str, base: Option<Seq>, tag: &str) -> PushRow {
    PushRow {
        base_seq: base,
        envelope: envelope(row_id, tag),
        replaces: None,
    }
}

/// 초대로 계정 하나와 첫 기기를 만든다.
fn account(db: &Db, device: &str) -> (Authed, String) {
    let (_, code) = db.create_invite(T0, WEEK, "").unwrap();
    let c = db.redeem_invite(&code, device, "Mac", T0).unwrap();
    (
        Authed {
            account_id: c.account_id,
            device_id: device.to_owned(),
        },
        c.device_token,
    )
}

#[test]
fn invite_works_once_and_not_after_it_expires() {
    let (db, _dir) = db();
    let (info, code) = db.create_invite(T0, WEEK, "for kim").unwrap();
    let first = db.redeem_invite(&code, "D1", "Mac", T0 + 1).unwrap();
    assert!(matches!(
        db.redeem_invite(&code, "D2", "Mac", T0 + 2),
        Err(Error::InvalidCode)
    ));
    let listed = db.invites().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, info.id);
    assert_eq!(listed[0].used_at, Some(T0 + 1));
    assert_eq!(
        listed[0].account_id.as_deref(),
        Some(first.account_id.as_str())
    );

    let (_, late) = db.create_invite(T0, WEEK, "").unwrap();
    assert!(matches!(
        db.redeem_invite(&late, "D1", "Mac", T0 + WEEK),
        Err(Error::InvalidCode)
    ));
    assert!(matches!(
        db.redeem_invite("not-a-code", "D1", "Mac", T0),
        Err(Error::InvalidCode)
    ));
}

#[test]
fn deleted_invite_cannot_be_used() {
    let (db, _dir) = db();
    let (info, code) = db.create_invite(T0, WEEK, "").unwrap();
    db.delete_invite(&info.id).unwrap();
    assert!(matches!(
        db.redeem_invite(&code, "D1", "Mac", T0),
        Err(Error::InvalidCode)
    ));
    assert!(matches!(db.delete_invite(&info.id), Err(Error::NotFound)));
}

#[test]
fn tokens_and_codes_are_stored_only_as_hashes() {
    let (db, dir) = db();
    let (_, code) = db.create_invite(T0, WEEK, "").unwrap();
    let c = db.redeem_invite(&code, "D1", "Mac", T0).unwrap();
    let who = db.authenticate(&c.device_token, T0).unwrap().unwrap();
    let (link, _) = db.create_link_token(&who, T0).unwrap();
    drop(db);
    let mut bytes = Vec::new();
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        bytes.extend(std::fs::read(entry.unwrap().path()).unwrap());
    }
    for secret in [&code, &c.device_token, &link] {
        assert!(
            !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "a secret is stored in plain text"
        );
    }
}

#[test]
fn link_token_connects_one_device_to_the_same_account_within_ten_minutes() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let (link, expires) = db.create_link_token(&a, T0).unwrap();
    assert_eq!(expires, T0 + LINK_TOKEN_TTL_MS);
    let b = db.redeem_link(&link, "D2", "Phone", T0 + 1).unwrap();
    assert_eq!(b.account_id, a.account_id);
    assert!(matches!(
        db.redeem_link(&link, "D3", "Other", T0 + 2),
        Err(Error::InvalidCode)
    ));

    let (late, _) = db.create_link_token(&a, T0).unwrap();
    assert!(matches!(
        db.redeem_link(&late, "D3", "Other", T0 + LINK_TOKEN_TTL_MS),
        Err(Error::InvalidCode)
    ));
    let (in_time, _) = db.create_link_token(&a, T0).unwrap();
    db.redeem_link(&in_time, "D3", "Other", T0 + LINK_TOKEN_TTL_MS - 1)
        .unwrap();
    let names: Vec<_> = db
        .devices(&a)
        .unwrap()
        .into_iter()
        .map(|d| (d.device_id, d.this_device))
        .collect();
    assert_eq!(
        names,
        [
            ("D1".to_owned(), true),
            ("D2".to_owned(), false),
            ("D3".to_owned(), false)
        ]
    );
}

#[test]
fn revoked_device_token_stops_working() {
    let (db, _dir) = db();
    let (a, token) = account(&db, "D1");
    let (link, _) = db.create_link_token(&a, T0).unwrap();
    let b = db.redeem_link(&link, "D2", "Phone", T0).unwrap();
    assert!(db.authenticate(&b.device_token, T0).unwrap().is_some());
    db.revoke_device(&a, "D2", T0 + 5).unwrap();
    assert_eq!(db.authenticate(&b.device_token, T0 + 6).unwrap(), None);
    assert!(db.authenticate(&token, T0 + 6).unwrap().is_some());
    assert!(matches!(
        db.revoke_device(&a, "D2", T0 + 7),
        Err(Error::NotFound)
    ));
    let listed = db.all_devices(Some(&a.account_id)).unwrap();
    assert_eq!(listed[1].revoked_at, Some(T0 + 5));
    assert_eq!(db.devices(&a).unwrap().len(), 1);
}

#[test]
fn reconnecting_the_same_device_id_replaces_its_token() {
    let (db, _dir) = db();
    let (a, old) = account(&db, "D1");
    let (link, _) = db.create_link_token(&a, T0).unwrap();
    let again = db.redeem_link(&link, "D1", "Mac (new)", T0 + 1).unwrap();
    assert_eq!(db.authenticate(&old, T0 + 2).unwrap(), None);
    assert_eq!(
        db.authenticate(&again.device_token, T0 + 2).unwrap(),
        Some(a.clone())
    );
    let devices = db.devices(&a).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Mac (new)");
}

#[test]
fn push_accepts_only_rows_whose_base_matches_and_numbers_them() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let r = db
        .push(&a, vec![row("x", None, "x1"), row("y", None, "y1")])
        .unwrap();
    assert_eq!(
        r.accepted
            .iter()
            .map(|a| (a.row_id.as_str(), a.seq))
            .collect::<Vec<_>>(),
        [("x", 1), ("y", 2)]
    );
    // x: 이미 있는 행에 None → 거절. y: 맞는 순번 → 받음. 같은 요청 안의 행은 따로 판정한다.
    let r = db
        .push(&a, vec![row("x", None, "x2"), row("y", Some(2), "y2")])
        .unwrap();
    assert_eq!(r.rejected.len(), 1);
    assert_eq!(r.rejected[0].row_id, "x");
    assert_eq!(r.rejected[0].current_seq, Some(1));
    assert_eq!(r.accepted[0].seq, 3);
    // 옛 순번으로 올리면 거절된다.
    let r = db.push(&a, vec![row("y", Some(2), "y3")]).unwrap();
    assert_eq!(r.rejected[0].current_seq, Some(3));
    // 없는 행에 순번을 주면 거절되고 지금 순번은 None.
    let r = db.push(&a, vec![row("z", Some(1), "z1")]).unwrap();
    assert_eq!(r.rejected[0].current_seq, None);
    // 같은 요청에 같은 행이 둘이면 둘째는 첫째가 바꾼 순번과 맞지 않아 거절된다(메모리 서버와 같다).
    let r = db
        .push(&a, vec![row("w", None, "w1"), row("w", None, "w2")])
        .unwrap();
    assert_eq!((r.accepted.len(), r.rejected.len()), (1, 1));
    assert_eq!(r.rejected[0].current_seq, Some(4));
}

#[test]
fn pull_returns_the_latest_envelope_per_row_in_sequence_order_by_page() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    db.push(
        &a,
        vec![
            row("x", None, "x1"),
            row("y", None, "y1"),
            row("z", None, "z1"),
        ],
    )
    .unwrap();
    db.push(&a, vec![row("x", Some(1), "x2")]).unwrap();

    let all = db.pull(&a, 0, 500).unwrap();
    let got: Vec<_> = all
        .rows
        .iter()
        .map(|r| (r.seq, r.envelope.ciphertext.as_str()))
        .collect();
    assert_eq!(got, [(2, "y1"), (3, "z1"), (4, "x2")]);
    assert!(!all.has_more);
    // 서버의 마지막 순번을 싣는다(sync.md 「되감긴 서버」). 받을 것이 없는 풀에도, 다른 계정과 따로.
    assert_eq!(all.last_seq, 4);
    assert_eq!(db.pull(&a, 4, 10).unwrap().last_seq, 4);
    let (other, _) = account(&db, "D2");
    assert_eq!(db.pull(&other, 0, 10).unwrap().last_seq, 0);

    let first = db.pull(&a, 0, 2).unwrap();
    assert_eq!(first.rows.len(), 2);
    assert!(first.has_more);
    let next = db.pull(&a, first.rows[1].seq, 2).unwrap();
    assert_eq!(next.rows.len(), 1);
    assert_eq!(next.rows[0].seq, 4);
    assert!(!next.has_more);
    // limit 0 은 1로, 상한보다 큰 값은 상한으로 줄인다.
    assert_eq!(db.pull(&a, 0, 0).unwrap().rows.len(), 1);
    assert_eq!(db.pull(&a, 4, 9999).unwrap().rows.len(), 0);
    assert_eq!(db.pull(&a, u64::MAX, 10).unwrap().rows.len(), 0);
}

#[test]
fn accounts_are_separate() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "A1");
    let (b, _) = account(&db, "B1");
    assert_ne!(a.account_id, b.account_id);
    db.push(&a, vec![row("x", None, "a")]).unwrap();
    // 계정마다 순번은 따로 1부터, 같은 row_id 도 따로다.
    let r = db.push(&b, vec![row("x", None, "b")]).unwrap();
    assert_eq!(r.accepted[0].seq, 1);
    assert_eq!(db.pull(&a, 0, 10).unwrap().rows[0].envelope.ciphertext, "a");
    assert_eq!(db.pull(&b, 0, 10).unwrap().rows[0].envelope.ciphertext, "b");
    // 다른 계정의 기기는 해제하지 못한다.
    assert!(matches!(
        db.revoke_device(&b, "A1", T0),
        Err(Error::NotFound)
    ));
    assert_eq!(db.devices(&a).unwrap().len(), 1);
}

#[test]
fn sequence_and_rows_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let a = {
        let db = Db::open_in(dir.path()).unwrap();
        let (a, _) = account(&db, "D1");
        db.push(&a, vec![row("x", None, "x1")]).unwrap();
        a
    };
    let db = Db::open_in(dir.path()).unwrap();
    let r = db.push(&a, vec![row("y", None, "y1")]).unwrap();
    assert_eq!(r.accepted[0].seq, 2);
    assert_eq!(db.pull(&a, 0, 10).unwrap().rows.len(), 2);
}

#[test]
fn deleting_an_account_removes_its_devices_rows_and_links() {
    let (db, _dir) = db();
    let (a, token) = account(&db, "D1");
    let (keep, _) = account(&db, "K1");
    db.push(&a, vec![row("x", None, "x1")]).unwrap();
    db.push(&keep, vec![row("x", None, "k1")]).unwrap();
    let (link, _) = db.create_link_token(&a, T0).unwrap();
    db.delete_account(&a.account_id).unwrap();
    assert_eq!(db.authenticate(&token, T0).unwrap(), None);
    assert!(matches!(
        db.redeem_link(&link, "D2", "Phone", T0),
        Err(Error::InvalidCode)
    ));
    let accounts = db.accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, keep.account_id);
    assert_eq!(accounts[0].rows, 1);
    assert!(db.all_devices(Some(&a.account_id)).unwrap().is_empty());
    // 계정을 만든 초대는 남지만 가리키는 계정은 지워진다.
    assert!(
        db.invites()
            .unwrap()
            .iter()
            .all(|i| i.account_id.as_deref() != Some(a.account_id.as_str()))
    );
    assert!(matches!(
        db.delete_account(&a.account_id),
        Err(Error::NotFound)
    ));
}

#[test]
fn recovery_key_is_kept_as_given() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    assert_eq!(db.recovery_key(&a.account_id).unwrap(), None);
    let wrapped = WrappedKey {
        format: 1,
        key_version: 1,
        kdf: "argon2id".into(),
        memory_kib: 65536,
        iterations: 3,
        parallelism: 1,
        salt: "c2FsdA==".into(),
        nonce: "bm9uY2U=".into(),
        ciphertext: "Y3Q=".into(),
    };
    db.put_recovery_key(&a, &wrapped).unwrap();
    assert_eq!(db.recovery_key(&a.account_id).unwrap(), Some(wrapped));
    assert!(db.accounts().unwrap()[0].has_recovery_key);
}

#[test]
fn last_seen_is_written_at_most_once_a_minute() {
    let (db, _dir) = db();
    let (a, token) = account(&db, "D1");
    db.authenticate(&token, T0 + 30_000).unwrap();
    assert_eq!(db.devices(&a).unwrap()[0].last_seen_at, T0);
    db.authenticate(&token, T0 + 60_000).unwrap();
    assert_eq!(db.devices(&a).unwrap()[0].last_seen_at, T0 + 60_000);
}

#[test]
fn revoking_a_device_drops_the_link_tokens_it_made() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let (link, _) = db.create_link_token(&a, T0).unwrap();
    let b = db.redeem_link(&link, "D2", "Phone", T0).unwrap();
    let b = db.authenticate(&b.device_token, T0).unwrap().unwrap();
    // 해제될 기기(D2)가 미리 만들어 둔 토큰 둘과 남는 기기(D1)의 토큰 하나.
    let (by_b, _) = db.create_link_token(&b, T0).unwrap();
    let (by_b_again, _) = db.create_link_token(&b, T0).unwrap();
    let (by_a, _) = db.create_link_token(&a, T0).unwrap();
    db.revoke_device(&b, "D2", T0 + 1).unwrap();
    // 자기 자신을 해제한 뒤 미리 만든 토큰으로 같은 ID·새 ID 로 다시 붙지 못한다.
    assert!(matches!(
        db.redeem_link(&by_b, "D2", "Phone", T0 + 2),
        Err(Error::InvalidCode)
    ));
    assert!(matches!(
        db.redeem_link(&by_b_again, "D9", "Other", T0 + 2),
        Err(Error::InvalidCode)
    ));
    assert_eq!(db.devices(&a).unwrap().len(), 1);
    // 다른 기기가 만든 토큰은 그대로다.
    db.redeem_link(&by_a, "D3", "Tablet", T0 + 2).unwrap();
}
