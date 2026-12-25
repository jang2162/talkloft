use std::sync::atomic::Ordering;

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

fn invite(note: &str, ttl_ms: i64) -> NewInvite<'_> {
    NewInvite {
        account_name: "",
        note,
        relay_enabled: true,
        ttl_ms,
    }
}

/// 초대로 계정 하나와 첫 기기를 만든다.
fn account(db: &Db, device: &str) -> (Authed, String) {
    let (_, code) = db.create_invite(T0, &invite("", WEEK)).unwrap();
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
    let (info, code) = db.create_invite(T0, &invite("for kim", WEEK)).unwrap();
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

    let (_, late) = db.create_invite(T0, &invite("", WEEK)).unwrap();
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
    let (info, code) = db.create_invite(T0, &invite("", WEEK)).unwrap();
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
    let (_, code) = db.create_invite(T0, &invite("", WEEK)).unwrap();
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

fn wrapped() -> WrappedKey {
    WrappedKey {
        format: 1,
        key_version: 1,
        kdf: "argon2id".into(),
        memory_kib: 65536,
        iterations: 3,
        parallelism: 1,
        salt: "c2FsdA==".into(),
        nonce: "bm9uY2U=".into(),
        ciphertext: "Y3Q=".into(),
    }
}

#[test]
fn recovery_key_is_kept_as_given() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    assert_eq!(db.recovery_key(&a.account_id).unwrap(), None);
    let wrapped = wrapped();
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

/// 2판 DB 를 SQL 로 만든다. 돌려주는 값: 기기 토큰.
fn version_2(path: &std::path::Path) -> String {
    let mut conn = Connection::open(path).unwrap();
    MIGRATIONS.to_version(&mut conn, 2).unwrap();
    let token = "old-device-token".to_owned();
    conn.execute_batch(
        "INSERT INTO account (id, created_at, last_seq, recovery_key, key_version)
           VALUES ('01ZZZZZZZZMEMO', 1, 7, '{}', 3), ('01ABCDEFGHNOMEMO', 2, 0, NULL, 1);
         INSERT INTO invite (id, code_hash, note, created_at, expires_at, used_at, account_id)
           VALUES ('I1', x'01', ' 우리 집 ', 1, 2, 1, '01ZZZZZZZZMEMO');
         INSERT INTO envelope (account_id, row_id, seq, collection, key_version, nonce, ciphertext)
           VALUES ('01ZZZZZZZZMEMO', 'x', 7, 'profile', 3, 'n', 'c');",
    )
    .unwrap();
    conn.execute(
        "INSERT INTO device (account_id, id, name, token_hash, connected_at, last_seen_at)
           VALUES ('01ZZZZZZZZMEMO', 'D1', 'Mac', ?1, 1, 5)",
        params![token::hash(&token)],
    )
    .unwrap();
    // 64자를 넘는 메모, 아직 쓰지 않은 초대, 쓴 복구 초대.
    conn.execute(
        "INSERT INTO account (id, created_at) VALUES ('01LONGMEMO', 3)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO invite (id, code_hash, note, created_at, expires_at, used_at, account_id)
           VALUES ('I2', x'02', ?1, 3, 4, 3, '01LONGMEMO')",
        params!["긴".repeat(70)],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO invite (id, code_hash, note, created_at, expires_at)
           VALUES ('I3', ?1, '새 노트북', 4, ?2)",
        params![token::hash("old-invite"), T0 + WEEK],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO invite (id, code_hash, note, created_at, expires_at, used_at, recover_account_id)
           VALUES ('I4', x'04', '복구 메모', 5, 6, 5, '01ABCDEFGHNOMEMO')",
        [],
    )
    .unwrap();
    token
}

#[test]
fn version_2_data_keeps_accounts_and_gets_names() {
    let dir = tempfile::tempdir().unwrap();
    let token = version_2(&dir.path().join(DB_FILE));
    let db = Db::open_in(dir.path()).unwrap();
    let accounts = db.accounts().unwrap();
    assert_eq!(accounts[0].name, "우리 집");
    assert_eq!(accounts[1].name, "01ABCDEF");
    assert!(accounts.iter().all(|a| !a.relay_enabled));
    assert_eq!((accounts[0].last_seq, accounts[0].key_version), (7, 3));
    assert!(accounts[0].has_recovery_key);
    assert_eq!((accounts[0].rows, accounts[0].devices), (1, 1));
    assert_eq!(accounts[0].last_seen_at, Some(5));
    assert_eq!(accounts[1].last_seen_at, None);
    let who = db.authenticate(&token, 6).unwrap().unwrap();
    assert_eq!(who.device_id, "D1");
    assert_eq!(db.all_devices(None).unwrap()[0].access, Access::Full);
    assert_eq!(accounts[2].name, "긴".repeat(64));

    let joined = db.redeem_invite("old-invite", "D9", "Mac", T0).unwrap();
    let accounts = db.accounts().unwrap();
    let new = accounts.iter().find(|a| a.id == joined.account_id).unwrap();
    assert_eq!((new.name.as_str(), new.relay_enabled), ("새 노트북", false));
}

fn orgs(db: &Db) -> Vec<(String, String)> {
    let conn = db.conn();
    let mut stmt = conn
        .prepare("SELECT id, org_id FROM account ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// 계정·초대·봉투가 든 3판(0.3.0)의 DB 를 올리면 모든 계정이 기본 조직이고 나머지는 그대로다.
#[test]
fn version_3_accounts_join_the_default_organization() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    let token = version_2(&path);
    MIGRATIONS
        .to_version(&mut Connection::open(&path).unwrap(), 3)
        .unwrap();

    let db = Db::open(&path).unwrap();
    let who = db.authenticate(&token, 6).unwrap().unwrap();
    assert_eq!(
        db.pull(&who, 0, 10).unwrap().rows[0].envelope.ciphertext,
        "c"
    );
    let invited = db.redeem_invite("old-invite", "D9", "Mac", T0).unwrap();
    let created = db.create_account("relay only", true, T0).unwrap();
    // 앞 판의 서버가 이 DB 에 계정을 만드는 문장. 열을 모르므로 기본값이 채운다.
    db.conn()
        .execute(
            "INSERT INTO account (id, created_at, name, relay_enabled) VALUES ('BY030', 1, 'x', 0)",
            [],
        )
        .unwrap();

    let orgs = orgs(&db);
    assert_eq!(orgs.len(), 6);
    for id in [invited.account_id.as_str(), created.as_str(), "BY030"] {
        assert!(orgs.iter().any(|(found, _)| found == id), "{id}");
    }
    assert!(
        orgs.iter().all(|(_, org)| org == DEFAULT_ORG_ID),
        "{orgs:?}"
    );
}

/// 3판 마이그레이션(SQL)과 새 초대([`invited_name`])가 같은 메모에서 같은 이름을 만든다.
#[test]
fn the_migration_and_new_invites_name_accounts_alike() {
    let spaces = "\u{a0}\u{1680}\u{2000}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}";
    let cut_at_space = format!("{} b", "a".repeat(63));
    let padded = format!("{spaces}{}{spaces}", "가".repeat(70));
    // (메모, 이름. `None` 이면 남는 것이 없어 계정 ID 앞 8자)
    let cases: Vec<(String, Option<String>)> = vec![
        ("우리 집".into(), Some("우리 집".into())),
        ("\n".into(), None),
        ("\t \u{3000}\u{a0}\r\n".into(), None),
        (spaces.into(), None),
        ("a\nb\tc".into(), Some("a b c".into())),
        ("\u{1}x\u{7f}y\u{85}z\u{9f}".into(), Some("x y z".into())),
        (format!("{spaces}이름{spaces}"), Some("이름".into())),
        (cut_at_space, Some("a".repeat(63))),
        (padded, Some("가".repeat(64))),
        ("~!\u{200b}".into(), Some("~!\u{200b}".into())),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    let mut conn = Connection::open(&path).unwrap();
    MIGRATIONS.to_version(&mut conn, 2).unwrap();
    for (i, (note, _)) in cases.iter().enumerate() {
        let id = format!("{i:02}ACCOUNTID");
        conn.execute(
            "INSERT INTO account (id, created_at) VALUES (?1, ?2)",
            params![id, i as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO invite (id, code_hash, note, created_at, expires_at, used_at, account_id)
               VALUES (?1, ?2, ?3, 1, 2, 1, ?1)",
            params![id, token::hash(&id), note],
        )
        .unwrap();
    }
    drop(conn);
    let accounts = Db::open_in(dir.path()).unwrap().accounts().unwrap();
    assert_eq!(accounts.len(), cases.len());
    for (account, (note, name)) in accounts.iter().zip(&cases) {
        let expected = name.clone().unwrap_or_else(|| account.id[..8].to_owned());
        assert_eq!(account.name, expected, "SQL, note {note:?}");
        assert_eq!(
            invited_name("", note, &account.id),
            expected,
            "Rust, note {note:?}"
        );
    }
}

#[test]
fn an_unknown_access_value_is_an_error() {
    let (db, _dir) = db();
    account(&db, "D1");
    db.conn()
        .execute_batch("PRAGMA ignore_check_constraints = ON; UPDATE device SET access = 'admin';")
        .unwrap();
    assert!(matches!(db.all_devices(None), Err(Error::Sqlite(_))));
}

#[test]
fn a_relay_device_is_refused_by_sync_and_accepted_by_relay() {
    let (db, _dir) = db();
    let account = db.create_account("우리 집", true, T0).unwrap();
    let (device, relay) = db.create_relay_device(&account, "my phone", T0).unwrap();
    assert!(db.authenticate(&relay, T0).unwrap().is_none());
    let who = db.authenticate_relay(&relay, T0 + 60_000).unwrap().unwrap();
    assert_eq!((who.account_id, who.device_id), (account.clone(), device));
    assert_eq!(db.accounts().unwrap()[0].last_seen_at, Some(T0 + 60_000));
    assert!(matches!(
        db.create_relay_device("nope", "x", T0),
        Err(Error::NotFound)
    ));
}

#[test]
fn the_relay_follows_the_account_switch_and_revocation() {
    let (db, _dir) = db();
    let (a, token) = account(&db, "D1");
    db.set_relay_enabled(&a.account_id, false).unwrap();
    assert!(db.authenticate_relay(&token, T0).unwrap().is_none());
    db.set_relay_enabled(&a.account_id, true).unwrap();
    assert_eq!(db.authenticate_relay(&token, T0).unwrap(), Some(a.clone()));
    db.revoke(&a.account_id, "D1", T0 + 1).unwrap();
    assert!(db.authenticate(&token, T0 + 2).unwrap().is_none());
    assert!(db.authenticate_relay(&token, T0 + 2).unwrap().is_none());
    assert!(matches!(
        db.set_relay_enabled("nope", true),
        Err(Error::NotFound)
    ));
}

#[test]
fn relay_devices_show_in_the_app_list_but_not_in_the_key_change_count() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let (device, _) = db
        .create_relay_device(&a.account_id, "my phone", T0 + 1)
        .unwrap();
    let names: Vec<_> = db
        .devices(&a)
        .unwrap()
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, ["Mac", "my phone · relay"]);
    assert_eq!(db.all_devices(None).unwrap()[1].name, "my phone");
    assert_eq!(db.all_devices(None).unwrap()[1].access, Access::Relay);
    db.revoke_device(&a, &device, T0 + 2).unwrap();
    assert_eq!(db.revoked_since_key_change(&a).unwrap(), 0);
}

#[test]
fn only_relay_devices_move() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let from = db.create_account("가져온 릴레이", true, T0).unwrap();
    let (device, token) = db.create_relay_device(&from, "phone", T0).unwrap();
    assert!(matches!(
        db.move_relay_device(&a.account_id, "D1", &from),
        Err(Error::NotRelayDevice)
    ));
    assert!(matches!(
        db.move_relay_device(&from, &device, "nope"),
        Err(Error::NotFound)
    ));
    assert!(matches!(
        db.move_relay_device(&a.account_id, &device, &from),
        Err(Error::NotFound)
    ));
    db.move_relay_device(&from, &device, &a.account_id).unwrap();
    let who = db.authenticate_relay(&token, T0).unwrap().unwrap();
    assert_eq!(who.account_id, a.account_id);
}

#[test]
fn an_invite_carries_its_name_and_relay_switch_to_the_account() {
    let (db, _dir) = db();
    let join = |name: &str, note: &str, relay_enabled: bool| {
        let new = NewInvite {
            account_name: name,
            note,
            relay_enabled,
            ttl_ms: WEEK,
        };
        let (info, code) = db.create_invite(T0, &new).unwrap();
        assert_eq!(info.account_name, name.trim());
        assert_eq!(info.relay_enabled, relay_enabled);
        let id = db.redeem_invite(&code, "D1", "Mac", T0).unwrap().account_id;
        let account = db.accounts().unwrap().into_iter().find(|a| a.id == id);
        account.unwrap()
    };
    let named = join(" 동생 ", "노트북", true);
    assert_eq!((named.name.as_str(), named.relay_enabled), ("동생", true));
    let noted = join("", " 노트북 ", false);
    assert_eq!(
        (noted.name.as_str(), noted.relay_enabled),
        ("노트북", false)
    );
    let bare = join("", "", false);
    assert_eq!(bare.name, bare.id[..8]);
    assert_eq!(join("", &"가".repeat(70), false).name, "가".repeat(64));
    assert!(
        db.invites()
            .unwrap()
            .iter()
            .any(|i| i.account_name == "동생")
    );

    // 복구 초대는 계정 값을 바꾸지 않는다.
    let (who, _) = account(&db, "R1");
    db.rename_account(&who.account_id, "그대로").unwrap();
    db.put_recovery_key(&who, &wrapped()).unwrap();
    let (_, code) = db
        .create_recovery_invite(&who.account_id, T0, WEEK, "새 메모")
        .unwrap();
    db.redeem_recovery(&code, "R2", "Mac", T0).unwrap();
    let after = db.accounts().unwrap();
    let after = after.iter().find(|a| a.id == who.account_id).unwrap();
    assert_eq!((after.name.as_str(), after.relay_enabled), ("그대로", true));
}

#[test]
fn names_are_trimmed_and_1_to_64_chars() {
    let (db, _dir) = db();
    let id = db
        .create_account(&format!(" {} ", "가".repeat(64)), false, T0)
        .unwrap();
    assert_eq!(db.accounts().unwrap()[0].name, "가".repeat(64));
    for bad in ["", "  ", &"a".repeat(65), "a\nb"] {
        assert!(matches!(
            db.create_account(bad, false, T0),
            Err(Error::BadName)
        ));
        assert!(matches!(db.rename_account(&id, bad), Err(Error::BadName)));
        assert!(matches!(
            db.create_relay_device(&id, bad, T0),
            Err(Error::BadName)
        ));
        assert!(matches!(
            db.import_relay_token(&id, bad, b"h", T0, None),
            Err(Error::BadName)
        ));
    }
    let long = "a".repeat(65);
    let new = NewInvite {
        account_name: &long,
        ..invite("", WEEK)
    };
    assert!(matches!(db.create_invite(T0, &new), Err(Error::BadName)));
    assert!(matches!(
        db.rename_account("nope", "x"),
        Err(Error::NotFound)
    ));
}

#[test]
fn an_imported_relay_token_keeps_working() {
    let (db, _dir) = db();
    let id = db.create_account("가져온 릴레이 기기", true, T0).unwrap();
    db.import_relay_token(&id, "phone", &token::hash("old-1"), 10, Some(20))
        .unwrap();
    db.import_relay_token(&id, "tablet", &token::hash("old-2"), 30, None)
        .unwrap();
    let rows = db.all_devices(Some(&id)).unwrap();
    assert_eq!((rows[0].connected_at, rows[0].last_seen_at), (10, 20));
    assert_eq!((rows[1].connected_at, rows[1].last_seen_at), (30, 30));
    assert!(rows.iter().all(|r| r.access == Access::Relay));
    assert!(db.authenticate_relay("old-1", T0).unwrap().is_some());
    assert!(matches!(
        db.import_relay_token("nope", "x", b"h", 1, None),
        Err(Error::NotFound)
    ));
}

#[test]
fn a_new_admin_key_replaces_the_old_hash() {
    let (db, _dir) = db();
    assert_eq!(db.admin_key_hash().unwrap(), None);
    let first = db.set_admin_key(T0).unwrap();
    assert_eq!(first.len(), 43);
    assert_eq!(db.admin_key_hash().unwrap(), Some(token::hash(&first)));
    let second = db.set_admin_key(T0 + 1).unwrap();
    assert_ne!(first, second);
    assert_eq!(db.admin_key_hash().unwrap(), Some(token::hash(&second)));
}

/// 초대나 연결 토큰으로 붙은 기기는 동기화 기기다. 같은 ID 의 릴레이 기기가 있었어도 그렇다.
#[test]
fn attaching_over_a_relay_device_makes_it_a_full_one() {
    let (db, _dir) = db();
    let (a, _) = account(&db, "D1");
    let (device, _) = db.create_relay_device(&a.account_id, "phone", T0).unwrap();
    let (link, _) = db.create_link_token(&a, T0).unwrap();
    let joined = db.redeem_link(&link, &device, "Phone", T0 + 1).unwrap();
    assert!(
        db.authenticate(&joined.device_token, T0 + 1)
            .unwrap()
            .is_some()
    );
}

/// `path` 를 여러 스레드가 한꺼번에 연다. 돌려주는 값은 실패한 쪽의 오류다.
fn open_at_once(path: &std::path::Path) -> Vec<String> {
    const OPENERS: usize = 8;
    let start = std::sync::Barrier::new(OPENERS);
    std::thread::scope(|scope| {
        let openers: Vec<_> = (0..OPENERS)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    Db::open(path).err().map(|e| e.to_string())
                })
            })
            .collect();
        openers
            .into_iter()
            .filter_map(|o| o.join().unwrap())
            .collect()
    })
}

#[test]
fn a_new_database_opened_at_once_opens_for_everyone() {
    for round in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        assert_eq!(open_at_once(&path), Vec::<String>::new(), "round {round}");
        let db = Db::open(&path).unwrap();
        db.create_account("a", true, T0).unwrap();
    }
}

#[test]
fn version_2_data_opened_at_once_is_upgraded_once() {
    for round in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DB_FILE);
        let token = version_2(&path);
        assert_eq!(open_at_once(&path), Vec::<String>::new(), "round {round}");
        let db = Db::open(&path).unwrap();
        let accounts = db.accounts().unwrap();
        assert_eq!(accounts.len(), 3);
        assert_eq!(accounts[0].name, "우리 집");
        assert_eq!((accounts[0].rows, accounts[0].devices), (1, 1));
        assert!(db.authenticate(&token, 6).unwrap().is_some());
        assert_eq!(db.invites().unwrap().len(), 4);
    }
}

/// 겹쳐 열기를 기다리는 것이 진짜 오류를 늦추거나 바꾸지 않는다.
#[test]
fn a_broken_or_newer_database_is_refused_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let newer = dir.path().join("newer.db");
    Connection::open(&newer)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let broken = dir.path().join("broken.db");
    std::fs::write(&broken, "not a database, not a database".repeat(100)).unwrap();
    for (path, why) in [(newer, "DatabaseTooFarAhead"), (broken, "NotADatabase")] {
        let started = std::time::Instant::now();
        // 두 번째는 앞이 실패한 뒤에도 잠금이 남지 않았는지 본다.
        for _ in 0..2 {
            let error = Db::open(&path).err().unwrap();
            assert!(format!("{error:?}").contains(why), "{error:?}");
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{why}"
        );
    }
}

/// 다음 판의 서버가 열과 테이블을 더한 DB. 지금 서버의 마이그레이션 수와 상관없이 하나 앞선다.
fn migrate_as_the_next_server(path: &std::path::Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(
        "ALTER TABLE account ADD COLUMN later TEXT NOT NULL DEFAULT 'x';
         CREATE TABLE later (id TEXT PRIMARY KEY) STRICT;",
    )
    .unwrap();
    conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
}

/// 이미지를 바로 앞 판으로 되돌려도 서버가 뜨고 쓴다. 판은 내리지 않는다.
#[test]
fn a_database_from_the_next_server_is_used_but_not_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    let (who, token) = {
        let db = Db::open(&path).unwrap();
        account(&db, "D1")
    };
    migrate_as_the_next_server(&path);

    for db in [Db::open(&path), Db::open_migrated_in(dir.path())] {
        let db = db.unwrap();
        assert_eq!(db.authenticate(&token, T0).unwrap(), Some(who.clone()));
        let base = db.pull(&who, 0, 10).unwrap().rows.first().map(|r| r.seq);
        let pushed = db.push(&who, vec![row("r1", base, "QUFBQQ==")]).unwrap();
        assert_eq!(pushed.accepted.len(), 1);
        db.create_account("new", true, T0).unwrap();
        let ready = db.readiness();
        assert!(ready.database && ready.migrations, "{ready:?}");
    }
    let next = SCHEMA_VERSION + 1;
    assert!(matches!(
        migrate_in(dir.path()),
        Err(Error::NewerDatabase { current }) if current == next
    ));
    assert_eq!(version_in(dir.path()).unwrap(), Some(next));
}

/// 이 서버가 쓰는 열이 사라진 새 DB 는 열지 않는다. 떠서 요청마다 실패하는 것보다 낫다.
#[test]
fn a_newer_database_without_a_used_column_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    drop(Db::open(&path).unwrap());
    migrate_as_the_next_server(&path);
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("ALTER TABLE account DROP COLUMN key_check")
        .unwrap();
    let error = Db::open(&path).err().unwrap();
    assert!(
        format!("{error:?}").contains("DatabaseTooFarAhead"),
        "{error:?}"
    );
}

#[test]
fn the_used_columns_are_the_whole_schema() {
    let (db, _dir) = db();
    let conn = db.conn();
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let mut listed: Vec<&str> = USED_COLUMNS.iter().map(|(table, _)| *table).collect();
    listed.sort_unstable();
    assert_eq!(tables, listed);
    for (table, columns) in USED_COLUMNS {
        let all = conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let mut all = all.column_names();
        let mut used: Vec<&str> = columns.split(", ").collect();
        all.sort_unstable();
        used.sort_unstable();
        assert_eq!(all, used, "{table}");
    }
}

#[test]
fn an_old_database_is_left_alone_until_it_is_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    let open = || Db::open_migrated_in(dir.path()).err();
    assert!(matches!(
        open(),
        Some(Error::PendingMigrations { current: 0 })
    ));
    assert_eq!(version_in(dir.path()).unwrap(), None);
    // 빈 `server.db` 를 남기면 옛 서버의 폴더를 알아보지 못한다.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

    let token = version_2(&path);
    let error = open().unwrap();
    assert!(matches!(error, Error::PendingMigrations { current: 2 }));
    assert!(
        error.to_string().contains("talkloft-server migrate"),
        "{error}"
    );
    assert_eq!(version_in(dir.path()).unwrap(), Some(2));

    assert_eq!(migrate_in(dir.path()).unwrap(), 2);
    assert_eq!(migrate_in(dir.path()).unwrap(), SCHEMA_VERSION);
    let db = Db::open_migrated_in(dir.path()).unwrap();
    assert!(db.authenticate(&token, 6).unwrap().is_some());
}

#[test]
fn readiness_does_not_wait_for_a_long_write() {
    let (db, dir) = db();
    let held = db.conn();
    assert_eq!(
        db.readiness(),
        Readiness {
            database: true,
            migrations: true
        }
    );
    drop(held);
    // 도는 동안 옛 판의 파일로 바뀐 것처럼 판을 내린다.
    let other = Connection::open(dir.path().join(DB_FILE)).unwrap();
    other
        .pragma_update(None, "user_version", SCHEMA_VERSION - 1)
        .unwrap();
    assert_eq!(
        db.readiness(),
        Readiness {
            database: true,
            migrations: false
        }
    );
    other
        .execute_batch("DROP TABLE admin_key; ALTER TABLE account RENAME TO gone")
        .unwrap();
    assert!(!db.readiness().database);
}

#[test]
fn waiting_for_another_opener_gives_up_in_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    let wait = std::time::Duration::from_millis(100);
    let held = lock_for_opening(&path, wait).unwrap();
    assert!(held.is_some());
    let started = std::time::Instant::now();
    let error = lock_for_opening(&path, wait).err().unwrap();
    assert!(matches!(error, Error::OpenTimeout { .. }), "{error:?}");
    assert!(error.to_string().contains("server.db.lock"), "{error}");
    assert!(started.elapsed() >= wait);
    drop(held);
    assert!(lock_for_opening(&path, wait).unwrap().is_some());
}

/// 연 DB 를 쥐고 있어도 잠금은 풀려 있다 — 서버가 도는 동안 관리 명령이 연다.
#[test]
fn an_open_database_does_not_keep_the_lock() {
    let (_db, dir) = db();
    let wait = std::time::Duration::from_millis(100);
    let lock = lock_for_opening(&dir.path().join(DB_FILE), wait).unwrap();
    assert!(lock.is_some());
}

#[test]
fn a_file_system_without_locks_is_opened_unlocked() {
    let wait = std::time::Duration::from_millis(100);
    let refused = |error: std::io::Error| {
        let mut error = Some(error);
        wait_for_lock(
            wait,
            move || Err(TryLockError::Error(error.take().unwrap())),
            || {},
        )
    };
    let unsupported = std::io::Error::from(std::io::ErrorKind::Unsupported);
    assert!(!refused(unsupported).unwrap().unwrap_or(true));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    assert!(
        !refused(std::io::Error::from_raw_os_error(ENOLCK))
            .unwrap()
            .unwrap_or(true)
    );
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    assert!(refused(denied).is_err());
    // macOS 의 `flock` 은 지원하지 않을 때 `ENOTSUP` 을 낸다. 리눅스는 그 값이 `EOPNOTSUPP` 라 `Unsupported` 다.
    #[cfg(target_os = "macos")]
    assert!(
        !refused(std::io::Error::from_raw_os_error(45))
            .unwrap()
            .unwrap_or(true)
    );
}

/// 다른 사용자가 만든 잠금 파일은 잠금 없이 연다. DB 파일을 못 여는 것은 그대로 실패다. root 로 돌리면 권한이 걸리지
/// 않아 성립하지 않는다.
#[cfg(unix)]
#[test]
fn a_lock_file_without_permission_does_not_stop_opening() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    drop(Db::open(&path).unwrap());
    let deny = |file: &str| {
        let none = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(dir.path().join(file), none).unwrap();
    };
    deny("server.db.lock");
    let wait = std::time::Duration::from_millis(100);
    assert!(lock_for_opening(&path, wait).unwrap().is_none());
    Db::open(&path).unwrap().accounts().unwrap();
    deny(DB_FILE);
    assert!(matches!(Db::open(&path), Err(Error::Sqlite(_))));
}

#[test]
fn waiting_is_announced_once() {
    let waits = |blocked: u32| {
        let mut left = blocked;
        let mut announced = 0;
        let locked = wait_for_lock(
            std::time::Duration::from_secs(5),
            || match left.checked_sub(1) {
                Some(rest) => {
                    left = rest;
                    Err(TryLockError::WouldBlock)
                }
                None => Ok(()),
            },
            || announced += 1,
        );
        assert_eq!(locked.unwrap(), Some(true));
        announced
    };
    assert_eq!(waits(0), 0);
    assert_eq!(waits(3), 1);
}

/// 폴더는 있으므로 「데이터 폴더를 만들 수 없다」로 말하지 않는다.
#[cfg(unix)]
#[test]
fn a_lock_file_error_names_the_lock_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("server.db.lock")).unwrap();
    let error = Db::open_in(dir.path()).err().unwrap();
    assert!(matches!(error, Error::Lock { .. }), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("server.db.lock"), "{message}");
    assert!(!message.contains("data directory"), "{message}");
}

/// 볼륨이 차는 때처럼 읽기는 되고 `last_seen_at` 쓰기만 실패해도 인증은 지난다.
#[test]
fn a_failed_last_seen_write_does_not_fail_authentication() {
    let (db, _dir) = db();
    let (who, token) = account(&db, "D1");
    db.conn()
        .execute_batch(
            "CREATE TRIGGER no_write BEFORE UPDATE ON device BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .unwrap();
    let later = T0 + LAST_SEEN_GRANULARITY_MS;
    assert_eq!(db.authenticate(&token, later).unwrap(), Some(who.clone()));
    assert_eq!(db.authenticate_relay(&token, later).unwrap(), Some(who));
    // 실패가 이어져도 경고는 분마다 한 번이다.
    db.authenticate(&token, later + 1).unwrap();
    assert_eq!(db.seen_warned_at.load(Ordering::Relaxed), later);
}

/// 토큰 확인은 큰 푸시나 사용량 쓰기를 기다리지 않는다. 마지막 접속은 다음 확인 때 적는다.
#[test]
fn authentication_does_not_wait_for_a_long_write() {
    let (db, _dir) = db();
    let (who, token) = account(&db, "D1");
    let later = T0 + LAST_SEEN_GRANULARITY_MS;
    let seen = |db: &Db| db.all_devices(None).unwrap()[0].last_seen_at;
    let held = db.conn();
    std::thread::scope(|s| {
        let asked = s.spawn(|| db.authenticate(&token, later).unwrap());
        assert_eq!(asked.join().unwrap(), Some(who.clone()));
    });
    drop(held);
    assert_eq!(seen(&db), T0);
    db.authenticate(&token, later).unwrap();
    assert_eq!(seen(&db), later);
    // 짧게 줄였던 기다림이 다른 쓰기에 남지 않는다.
    let wait: i64 = db
        .conn()
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .unwrap();
    assert_eq!(wait, i64::try_from(WRITE_WAIT.as_millis()).unwrap());
}

#[test]
fn limits_are_none_until_set_and_leave_with_the_account() {
    let (db, _dir) = db();
    let (who, _) = account(&db, "D1");
    let id = who.account_id.as_str();
    assert_eq!(db.limits(id).unwrap(), AccountLimits::default());
    db.set_limits(
        id,
        &[
            (LimitKind::AudioMs, Some(5)),
            (LimitKind::Tokens, Some(0)),
            (LimitKind::Concurrent, Some(2)),
        ],
    )
    .unwrap();
    db.set_limits(
        id,
        &[(LimitKind::AudioMs, Some(7)), (LimitKind::Concurrent, None)],
    )
    .unwrap();
    // 더 새 서버가 적은 종류는 읽지 않는다.
    db.conn()
        .execute("INSERT INTO account_limit VALUES (?1, 'later', 1)", [id])
        .unwrap();
    let expected = AccountLimits {
        audio_ms: Some(7),
        tokens: Some(0),
        ..AccountLimits::default()
    };
    assert_eq!(db.limits(id).unwrap(), expected);
    assert!(matches!(db.set_limits("nope", &[]), Err(Error::NotFound)));
    db.delete_account(id).unwrap();
    assert_eq!(db.limits(id).unwrap(), AccountLimits::default());
}

/// 저장량은 판을 올릴 때 한 번 세고, 그 뒤로는 DB 가 맞춘다. 앞 판의 서버가 쓴 것도 센다.
#[test]
fn storage_is_counted_by_the_migration_and_by_the_database_itself() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DB_FILE);
    version_2(&path);
    let db = Db::open(&path).unwrap();
    let id = "01ZZZZZZZZMEMO";
    let bytes = || -> i64 {
        db.conn()
            .query_row(
                "SELECT storage_bytes FROM account WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(bytes(), 3);
    // 앞 판의 서버가 하는 문장 셋.
    let run = |sql: &str| {
        db.conn().execute(sql, []).unwrap();
        bytes()
    };
    let put =
        "INSERT INTO envelope (account_id, row_id, seq, collection, key_version, nonce, ciphertext)
         VALUES ('01ZZZZZZZZMEMO', 'y', 8, 'profile', 3, 'nn', 'cccc')
         ON CONFLICT (account_id, row_id) DO UPDATE SET ciphertext = 'cc'";
    assert_eq!(run(put), 3 + 7);
    assert_eq!(run(put), 3 + 5);
    assert_eq!(run("DELETE FROM envelope WHERE row_id = 'x'"), 5);
    db.delete_account(id).unwrap();
}

#[test]
fn only_the_newest_link_tokens_stay_alive() {
    let (db, _dir) = db();
    let (who, _) = account(&db, "D1");
    let tokens: Vec<String> = (0..=MAX_LINK_TOKENS)
        .map(|_| db.create_link_token(&who, T0).unwrap().0)
        .collect();
    let first = db.redeem_link(&tokens[0], "D2", "Mac", T0);
    assert!(matches!(first, Err(Error::InvalidCode)));
    db.redeem_link(&tokens[1], "D2", "Mac", T0).unwrap();
}

/// 모든 기기를 잃은 계정은 기기 수가 한도에 닿아 있어도 복구 초대로 되찾는다.
#[test]
fn a_recovery_invite_works_at_the_device_limit() {
    let (db, _dir) = db();
    let (who, _) = account(&db, "D1");
    db.put_recovery_key(&who, &wrapped()).unwrap();
    db.set_limits(&who.account_id, &[(LimitKind::Devices, Some(1))])
        .unwrap();
    let (_, code) = db
        .create_recovery_invite(&who.account_id, T0, WEEK, "")
        .unwrap();
    db.redeem_recovery(&code, "D2", "New Mac", T0).unwrap();
}

/// 콘솔의 집계는 푸시(`conn`)와 토큰 확인(`reader`)이 쥔 연결을 기다리지 않는다. 기다리면 이 시험은 끝나지 않는다.
#[test]
fn reports_wait_for_neither_writes_nor_token_checks() {
    let (db, _dir) = db();
    let (who, _) = account(&db, "D1");
    db.set_limits(&who.account_id, &[(LimitKind::Tokens, Some(5))])
        .unwrap();
    let _writing = db.conn();
    let _checking = db.reader();
    let range = UsageRange {
        from: "0000-01-01",
        to: "9999-12-31",
        account: None,
        by_device: true,
    };
    assert_eq!(db.accounts().unwrap().len(), 1);
    assert_eq!(db.all_devices(None).unwrap().len(), 1);
    assert_eq!(db.all_limits().unwrap()[&who.account_id].tokens, Some(5));
    assert_eq!(db.usage(&range).unwrap(), []);
    assert_eq!(db.upstream_usage(&range).unwrap(), []);
    assert_eq!(db.upstream_totals(range.from, range.to).unwrap(), []);
}
