//! 충돌 규칙(D-71 「충돌 규칙」, sync.md 「합치기」). 순수 함수이고, 모든 기기가 같은 입력에 같은 답을 낸다.

use std::cmp::Ordering;

use talkloft_store::{SettingsRow, SyncStamp};

/// 두 판의 순서: `updated_at` 이 크면 나중, 같으면 `updated_by`(기기 ID)가 큰 쪽이 나중이다. 기기 ID 는 ULID 라
/// 값 순서와 글자 순서가 같다. 설정 쓰기 경로가 한 행의 시각을 쓸 때마다 올리므로(같은 기기·같은 시각의 두 판이
/// 없으므로) 판이 같으면 내용도 같다.
pub fn compare(a: SyncStamp, b: SyncStamp) -> Ordering {
    (a.updated_at, a.updated_by).cmp(&(b.updated_at, b.updated_by))
}

/// 받은 행 하나를 이 기기의 행과 합친 결과.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Merge {
    /// 받은 판이 나중이다. 받은 판으로 바꾼다. `overwrote_local` 이면 이 기기에서 아직 올리지 못한 다른 내용이
    /// 졌다(「다른 기기의 더 나중 값으로 바뀜」에 센다).
    TakeRemote { overwrote_local: bool },
    /// 이 기기의 판이 나중이다. 그대로 두고 다음 푸시가 올린다.
    KeepLocal,
    /// 같은 판이다.
    Same,
}

/// `local` 은 톰스톤까지 포함한 이 기기의 행, `synced` 는 그 행을 서버와 마지막으로 맞춘 판(`sync_row`)이다.
///
/// 지우기도 한 판이다: 톰스톤이 나중이면 지워지고, 지운 뒤에 다른 기기가 같은 키를 다시 더했으면(그 판이 나중이면)
/// 되살아난다. `position` 은 받은 그대로 둔다 — 같은 값이 생겨도 읽는 순서 `(position, 키)` 가 정해져 있다.
pub fn merge(
    local: Option<&SettingsRow>,
    synced: Option<SyncStamp>,
    remote: &SettingsRow,
) -> Merge {
    merge_stamps(
        local.map(SettingsRow::stamp),
        synced,
        remote.stamp(),
        || local.is_some_and(|l| same_content(l, remote)),
    )
}

/// [`merge`] 의 판만 보는 꼴. 기록 몫(작업 D)처럼 행 모양이 다른 컬렉션도 같은 규칙으로 합친다. `same_content` 는
/// 이 기기의 행과 받은 행이 사람이 보기에 같은 값인지다(「진 변경」을 셀 때만 부른다).
pub fn merge_stamps(
    local: Option<SyncStamp>,
    synced: Option<SyncStamp>,
    remote: SyncStamp,
    same_content: impl FnOnce() -> bool,
) -> Merge {
    let Some(local) = local else {
        return Merge::TakeRemote {
            overwrote_local: false,
        };
    };
    match compare(remote, local) {
        Ordering::Greater => Merge::TakeRemote {
            overwrote_local: synced != Some(local) && !same_content(),
        },
        Ordering::Equal => Merge::Same,
        Ordering::Less => Merge::KeepLocal,
    }
}

/// 사람이 보기에 같은 값인가(지워짐 여부·순서·본문). 판이 다른 같은 값은 「진 변경」으로 세지 않는다.
pub(crate) fn same_content(a: &SettingsRow, b: &SettingsRow) -> bool {
    a.deleted_at.is_some() == b.deleted_at.is_some() && a.position == b.position && a.body == b.body
}

#[cfg(test)]
mod tests {
    use talkloft_store::{DeviceId, SensitiveText, SettingsTable, UnixMillis};

    use super::*;

    fn dev(n: u128) -> DeviceId {
        DeviceId::from_ulid(n.into())
    }

    fn row(at: i64, by: u128, body: &str) -> SettingsRow {
        SettingsRow {
            table: SettingsTable::Profile,
            key: "work".into(),
            device_id: dev(by),
            created_at: UnixMillis(at),
            updated_at: UnixMillis(at),
            updated_by: dev(by),
            deleted_at: None,
            position: Some("V".into()),
            body: Some(SensitiveText::new(body)),
        }
    }

    #[test]
    fn later_time_wins_then_larger_device_id() {
        let a = row(10, 1, "a");
        let b = row(11, 0, "b");
        assert_eq!(compare(b.stamp(), a.stamp()), Ordering::Greater);
        let tie_low = row(10, 1, "x");
        let tie_high = row(10, 2, "y");
        assert_eq!(
            compare(tie_high.stamp(), tie_low.stamp()),
            Ordering::Greater
        );
        // 어느 쪽에서 합쳐도 같은 답(교환 법칙).
        assert_eq!(
            merge(Some(&tie_low), None, &tie_high),
            Merge::TakeRemote {
                overwrote_local: true
            }
        );
        assert_eq!(merge(Some(&tie_high), None, &tie_low), Merge::KeepLocal);
    }

    #[test]
    fn unsynced_local_change_that_loses_is_reported() {
        let local = row(10, 1, "mine");
        let remote = row(20, 2, "theirs");
        // 서버와 맞춘 판 그대로면 진 변경이 아니다.
        assert_eq!(
            merge(Some(&local), Some(local.stamp()), &remote),
            Merge::TakeRemote {
                overwrote_local: false
            }
        );
        // 맞춘 뒤 이 기기에서 고친 것이 지면 센다.
        assert_eq!(
            merge(Some(&local), Some(row(5, 1, "old").stamp()), &remote),
            Merge::TakeRemote {
                overwrote_local: true
            }
        );
        // 같은 값으로 바뀌면 세지 않는다.
        assert_eq!(
            merge(Some(&row(10, 1, "same")), None, &row(20, 2, "same")),
            Merge::TakeRemote {
                overwrote_local: false
            }
        );
    }

    #[test]
    fn tombstone_is_one_more_version() {
        let mut deleted = row(30, 1, "a");
        deleted.deleted_at = Some(UnixMillis(30));
        let edited_before = row(20, 2, "b");
        let readded_after = row(40, 2, "c");
        assert_eq!(
            merge(Some(&edited_before), Some(edited_before.stamp()), &deleted),
            Merge::TakeRemote {
                overwrote_local: false
            }
        );
        assert_eq!(
            merge(Some(&deleted), Some(deleted.stamp()), &edited_before),
            Merge::KeepLocal
        );
        assert_eq!(
            merge(Some(&deleted), Some(deleted.stamp()), &readded_after),
            Merge::TakeRemote {
                overwrote_local: false
            }
        );
    }

    #[test]
    fn same_version_is_same() {
        let a = row(10, 1, "a");
        assert_eq!(merge(Some(&a), None, &a), Merge::Same);
        assert_eq!(
            merge(None, None, &a),
            Merge::TakeRemote {
                overwrote_local: false
            }
        );
    }
}
