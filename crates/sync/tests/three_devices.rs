//! 세 기기 흉내(D-71 작업 A): 같은 행 동시 수정, 지우기 대 고치기, 같은 `position`, 시계 틀린 기기, 그리고
//! 무작위 순서의 푸시·풀 1만 회. 기기마다 실제 설정 DB(임시 폴더)와 클라이언트가 있고, 서버는 메모리 서버다.
//! 시각과 난수는 모두 주입해 결정적으로 돈다.

mod support;

use support::*;
use talkloft_store::{SettingsTable, UnixMillis, position_between};
use talkloft_sync::{AcceptAll, MemoryServer, Scope, SyncKey, pending};

const T0: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

struct World {
    server: MemoryServer,
    key: SyncKey,
    devices: Vec<Device>,
}

impl World {
    /// 기기 A(1)·B(2)·C(3). `skew` 는 기기마다 시계가 T0 에서 어긋난 정도.
    fn new(skew: [i64; 3]) -> Self {
        let server = MemoryServer::new();
        let key = shared_key();
        let devices = ["A", "B", "C"]
            .into_iter()
            .zip(skew)
            .enumerate()
            .map(|(i, (name, skew))| {
                Device::new(name, i as u8 + 1, &key, &server, ManualClock::at(T0 + skew))
            })
            .collect();
        Self {
            server,
            key,
            devices,
        }
    }

    fn sync_all(&mut self) {
        // 차례로 두 바퀴면 모두가 모두의 변경을 받는다(한 바퀴 안에서는 거절이 생기지 않는다).
        for _ in 0..2 {
            for d in &mut self.devices {
                let report = d.sync();
                assert!(!report.gave_up, "{}", d.name);
            }
        }
    }

    fn tick(&mut self, ms: i64) {
        for d in &self.devices {
            d.clock.advance(ms);
        }
    }

    /// 모든 기기와 서버가 같은 행을 갖고, 올리지 못한 변경이 없다.
    fn assert_converged(&self) {
        let server = server_rows(&self.server, &self.key);
        for d in &self.devices {
            assert_eq!(
                sorted(d.synced_rows()),
                server,
                "device {} differs from server",
                d.name
            );
            assert!(
                pending(&d.store).unwrap().is_empty(),
                "device {} has pending rows",
                d.name
            );
        }
    }

    fn a(&mut self) -> &mut Device {
        &mut self.devices[0]
    }
    fn b(&mut self) -> &mut Device {
        &mut self.devices[1]
    }
    fn c(&mut self) -> &mut Device {
        &mut self.devices[2]
    }
}

fn body(d: &Device, table: SettingsTable, key: &str) -> Option<String> {
    d.row(table, key)
        .and_then(|r| r.body)
        .map(|b| b.into_inner())
}

#[test]
fn same_row_edited_on_two_devices_converges_to_the_later_edit() {
    let mut w = World::new([0, 0, 0]);
    w.a()
        .edit(|t| t.put_profile("work", "V", r#"{"v":"base"}"#));
    w.sync_all();

    // A 가 먼저, B 가 나중에 고친다. 올리는 순서는 반대(B 먼저)라, A 의 아직 올리지 못한 변경이 진다.
    w.a().edit(|t| t.put_profile("work", "V", r#"{"v":"A"}"#));
    w.tick(1_000);
    w.b().edit(|t| t.put_profile("work", "V", r#"{"v":"B"}"#));
    w.b().sync();
    let report = w.a().sync();
    assert_eq!(report.pulls[0].overwritten.get(&Scope::Profiles), Some(&1));
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Profile, "work").as_deref(),
            Some(r#"{"v":"B"}"#),
            "{}",
            d.name
        );
    }
    w.assert_converged();

    // 같은 밀리초에 고치면 기기 ID 가 큰 쪽(C)이 이긴다 — 어느 기기에서 합쳐도 같은 답이다.
    w.tick(1_000);
    w.a()
        .edit(|t| t.put_profile("work", "V", r#"{"v":"A-tie"}"#));
    w.c()
        .edit(|t| t.put_profile("work", "V", r#"{"v":"C-tie"}"#));
    w.a().sync();
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Profile, "work").as_deref(),
            Some(r#"{"v":"C-tie"}"#),
            "{}",
            d.name
        );
    }
    w.assert_converged();
}

#[test]
fn push_between_another_devices_pull_and_push_is_rejected_then_merged() {
    let mut w = World::new([0, 0, 0]);
    w.a().edit(|t| t.put_vocabulary_term("React", "V"));
    w.sync_all();

    w.a().edit(|t| t.put_vocabulary_term("React", "W"));
    w.tick(10);
    w.b().edit(|t| t.put_vocabulary_term("React", "X"));
    // A 가 받은 뒤 올리기 전에 B 가 먼저 올린다 → A 의 올리기는 그 행에서 거절된다(행 단위 비교 후 교체).
    w.a().pull();
    w.b().sync();
    let push = w.a().push();
    assert_eq!((push.sent, push.accepted, push.rejected), (1, 0, 1));
    // 다음 동기화가 받아 합친다. B 가 나중이라 A 는 B 의 값이 되고 올릴 것이 없다.
    let report = w.a().sync();
    assert_eq!(report.pushes.last().unwrap().sent, 0);
    w.sync_all();
    assert_eq!(
        w.devices[0]
            .row(SettingsTable::VocabularyTerm, "React")
            .unwrap()
            .position
            .as_deref(),
        Some("X")
    );
    w.assert_converged();
}

#[test]
fn delete_versus_edit_is_decided_by_which_came_later() {
    let mut w = World::new([0, 0, 0]);
    w.a().edit(|t| {
        t.put_vocabulary_term("React", "V")?;
        t.put_vocabulary_term("Vue", "W")
    });
    w.sync_all();

    // React: A 가 지우고, 그 뒤에 B 가 고친다 → 되살아난다.
    w.a().edit(|t| t.delete_vocabulary_term("React"));
    w.tick(1_000);
    w.b().edit(|t| t.put_vocabulary_term("React", "X"));
    // Vue: A 가 고치고, 그 뒤에 B 가 지운다 → 지워진다.
    w.a().edit(|t| t.put_vocabulary_term("Vue", "Y"));
    w.tick(1_000);
    w.b().edit(|t| t.delete_vocabulary_term("Vue"));
    w.a().sync();
    w.b().sync();
    w.sync_all();
    for d in &w.devices {
        let react = d.row(SettingsTable::VocabularyTerm, "React").unwrap();
        assert_eq!(
            (react.deleted_at, react.position.as_deref()),
            (None, Some("X")),
            "{}",
            d.name
        );
        assert!(
            d.row(SettingsTable::VocabularyTerm, "Vue")
                .unwrap()
                .deleted_at
                .is_some(),
            "{}",
            d.name
        );
        assert_eq!(d.terms_in_order(), ["React"], "{}", d.name);
    }
    w.assert_converged();

    // 지운 뒤 다른 기기가 같은 키를 다시 더하면 되살아난다(설정 DB 의 「다시 더하면 되살린다」 그대로).
    w.tick(1_000);
    w.c().edit(|t| t.put_vocabulary_term("Vue", "Z"));
    w.sync_all();
    for d in &w.devices {
        assert_eq!(d.terms_in_order(), ["React", "Vue"], "{}", d.name);
    }
    w.assert_converged();
}

#[test]
fn same_position_from_two_devices_is_kept_and_read_in_key_order() {
    let mut w = World::new([0, 0, 0]);
    w.a().edit(|t| t.put_vocabulary_term("Go", "V"));
    w.sync_all();

    // 두 기기가 같은 끝에 동시에 더한다 → 같은 사이 값.
    let end = position_between(Some("V"), None).unwrap();
    w.a().edit(|t| t.put_vocabulary_term("Zig", &end));
    w.b().edit(|t| t.put_vocabulary_term("Rust", &end));
    w.a().sync();
    w.b().sync();
    w.sync_all();
    for d in &w.devices {
        // 동기화는 position 을 다시 매기지 않는다. 같은 값은 키 순이다.
        assert_eq!(d.terms_in_order(), ["Go", "Rust", "Zig"], "{}", d.name);
        assert_eq!(
            d.row(SettingsTable::VocabularyTerm, "Rust")
                .unwrap()
                .position,
            Some(end.clone())
        );
        assert_eq!(
            d.row(SettingsTable::VocabularyTerm, "Zig")
                .unwrap()
                .position,
            Some(end.clone())
        );
    }
    w.assert_converged();
}

#[test]
fn slow_clock_edit_after_receiving_still_wins() {
    // C 의 시계가 한 시간 늦다.
    let mut w = World::new([0, 0, -HOUR]);
    w.a()
        .edit(|t| t.put_replacement("쿠버", "V", r#"{"to":"Kubernetes"}"#));
    w.sync_all();
    let received = w.devices[2]
        .row(SettingsTable::Replacement, "쿠버")
        .unwrap();

    // C 가 받은 값을 고친다. C 의 지금은 받은 시각보다 한 시간 이르지만, 쓰기 시각은 받은 판 + 1 이다.
    w.c()
        .edit(|t| t.put_replacement("쿠버", "V", r#"{"to":"k8s"}"#));
    let edited = w.devices[2]
        .row(SettingsTable::Replacement, "쿠버")
        .unwrap();
    assert!(w.devices[2].clock.0.get() < received.updated_at.0);
    assert_eq!(edited.updated_at, UnixMillis(received.updated_at.0 + 1));
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Replacement, "쿠버").as_deref(),
            Some(r#"{"to":"k8s"}"#),
            "{}",
            d.name
        );
    }
    w.assert_converged();
}

#[test]
fn fast_clock_device_does_not_win_forever_once_others_edit_its_row() {
    // B 의 시계가 하루 앞선다.
    let mut w = World::new([0, 24 * HOUR, 0]);
    w.b().edit(|t| t.put_profile("fast", "V", r#"{"v":"B"}"#));
    w.sync_all();

    // A 가 B 의 행을 고치면 A 시계가 하루 늦어도 이긴다.
    w.tick(1_000);
    w.a().edit(|t| t.put_profile("fast", "V", r#"{"v":"A"}"#));
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Profile, "fast").as_deref(),
            Some(r#"{"v":"A"}"#),
            "{}",
            d.name
        );
    }
    w.assert_converged();

    // 받지 않은 채로 고친 쪽끼리는 시계가 이긴다: C 가 지금 시계로 다른 행을 고쳐도 B 의 앞선 행과는 겹치지 않는다.
    w.c().edit(|t| t.put_profile("slow", "V", r#"{"v":"C"}"#));
    w.sync_all();
    w.assert_converged();
}

#[test]
fn offline_changes_are_pushed_when_the_server_is_reachable_again() {
    let mut w = World::new([0, 0, 0]);
    w.a().transport.set_offline(true);
    w.a()
        .edit(|t| t.put_document("prompt_rules", r#""말투는 그대로""#));
    let a = &mut w.devices[0];
    let err = block_on(
        a.client
            .sync_now(&mut a.store, &mut a.transport, &mut AcceptAll),
    );
    assert!(err.is_err());
    assert_eq!(pending(&w.devices[0].store).unwrap().len(), 1);
    w.a().transport.set_offline(false);
    w.sync_all();
    for d in &w.devices {
        assert_eq!(
            body(d, SettingsTable::Document, "prompt_rules").as_deref(),
            Some(r#""말투는 그대로""#)
        );
    }
    w.assert_converged();
}

#[test]
fn config_document_never_leaves_the_device() {
    let mut w = World::new([0, 0, 0]);
    w.a()
        .edit(|t| t.put_document("config", r#"{"hotkeys":{}}"#));
    w.a()
        .edit(|t| t.put_document("profiles", r#"{"default":"work"}"#));
    w.sync_all();
    assert!(
        w.devices[1]
            .row(SettingsTable::Document, "config")
            .is_none()
    );
    assert!(
        w.devices[1]
            .row(SettingsTable::Document, "profiles")
            .is_some()
    );
    assert_eq!(w.server.rows().len(), 1);
}

/// D-71 「확인할 것」: 무작위 순서의 푸시·풀 1만 회 뒤 모든 기기와 서버의 행이 같다. 시계 셋은 서로 어긋나
/// 있고(늦음·앞섬), 한 기기의 풀과 푸시 사이에 다른 기기가 끼어들며, 가끔 오프라인이 된다.
#[test]
fn ten_thousand_random_pushes_and_pulls_converge() {
    let steps: usize = std::env::var("TALKLOFT_SYNC_SIM_STEPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10_000);
    for seed in [1_u64, 2, 3] {
        run_random(seed, steps.div_ceil(3));
    }
}

fn run_random(seed: u64, steps: usize) {
    let mut w = World::new([0, -2 * HOUR, 30 * 60_000]);
    let mut rng = Seeded(seed);
    let profiles = ["p1", "p2", "p3"];
    let terms = ["t1", "t2", "t3", "t4", "t5"];
    let replacements = ["r1", "r2", "r3"];
    let documents = ["profiles", "prompt_rules", "prompt_styles", "config"];
    let positions = ["V", "W", "X", "g", "k"];
    let (mut rejected, mut overwritten) = (0, 0);
    // 행마다 어느 기기에서든 쓰인 가장 나중 판. 마지막 수정 우선이면 끝에 남는 판이 이것이다 — 수렴만 보면
    // 「서버 값이 늘 이긴다」처럼 나중 쓰기를 잃는 규칙도 통과한다.
    let mut latest: std::collections::BTreeMap<
        (SettingsTable, String),
        (i64, talkloft_store::DeviceId),
    > = std::collections::BTreeMap::new();

    for step in 0..steps {
        let i = rng.below(3) as usize;
        let n = rng.below(100);
        let pos = positions[rng.below(positions.len() as u64) as usize];
        let value = format!(r#"{{"s":{step}}}"#);
        let d = &mut w.devices[i];
        match n {
            0..=34 => {
                let delete = rng.below(4) == 0;
                let (table, k) = match rng.below(4) {
                    0 => {
                        let k = profiles[rng.below(3) as usize];
                        d.edit(|t| {
                            if delete {
                                t.delete_profile(k)
                            } else {
                                t.put_profile(k, pos, &value)
                            }
                        });
                        (SettingsTable::Profile, k)
                    }
                    1 => {
                        let k = terms[rng.below(5) as usize];
                        d.edit(|t| {
                            if delete {
                                t.delete_vocabulary_term(k)
                            } else {
                                t.put_vocabulary_term(k, pos)
                            }
                        });
                        (SettingsTable::VocabularyTerm, k)
                    }
                    2 => {
                        let k = replacements[rng.below(3) as usize];
                        d.edit(|t| {
                            if delete {
                                t.delete_replacement(k)
                            } else {
                                t.put_replacement(k, pos, &value)
                            }
                        });
                        (SettingsTable::Replacement, k)
                    }
                    _ => {
                        let k = documents[rng.below(4) as usize];
                        d.edit(|t| {
                            if delete {
                                t.delete_document(k)
                            } else {
                                t.put_document(k, &value)
                            }
                        });
                        (SettingsTable::Document, k)
                    }
                };
                if let Some(row) = d.row(table, k) {
                    let stamp = (row.updated_at.0, row.updated_by);
                    let slot = latest.entry((table, k.to_owned())).or_insert(stamp);
                    *slot = (*slot).max(stamp);
                }
            }
            35..=54 => {
                if let Ok(report) = block_on(d.client.pull(
                    &mut d.store,
                    &mut d.transport,
                    &mut AcceptAll,
                )) {
                    overwritten += report.overwritten.values().sum::<usize>();
                }
            }
            55..=74 => {
                if let Ok(report) = block_on(d.client.push(&mut d.store, &mut d.transport)) {
                    rejected += report.rejected;
                }
            }
            75..=89 => {
                if let Ok(report) = block_on(d.client.sync_now(
                    &mut d.store,
                    &mut d.transport,
                    &mut AcceptAll,
                )) {
                    rejected += report.pushes.iter().map(|p| p.rejected).sum::<usize>();
                }
            }
            90..=96 => d.clock.advance(rng.below(3_000) as i64),
            _ => {
                let offline = rng.below(2) == 0;
                d.transport.set_offline(offline);
            }
        }
    }

    for d in &mut w.devices {
        d.transport.set_offline(false);
    }
    w.sync_all();
    w.assert_converged();
    let survived: std::collections::BTreeMap<_, _> = server_rows(&w.server, &w.key)
        .into_iter()
        .map(|r| ((r.table, r.key), (r.updated_at, r.updated_by)))
        .collect();
    let expected: std::collections::BTreeMap<_, _> = latest
        .into_iter()
        .filter(|((table, key), _)| Scope::of(*table, key).is_some())
        .collect();
    assert_eq!(
        survived, expected,
        "seed {seed}: the latest write of some row was lost"
    );
    // 흉내가 실제로 겨룸을 만들었는지(거절과 진 변경이 있었는지)도 본다. 없으면 이 시험은 수렴을 보이지 못한다.
    assert!(rejected > 0, "seed {seed}: no push was ever rejected");
    assert!(overwritten > 0, "seed {seed}: no local change ever lost");
    assert!(!w.server.rows().is_empty());
}
