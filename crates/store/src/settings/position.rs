//! 설정 DB 목록 순서(`position` 열)의 사이 값. storage.md 「설정 DB」가 이 함수를 정본으로 가리킨다.
//!
//! 값은 62진 숫자 글자(`0-9A-Za-z`, ASCII 순)로 된 소수점 아래 자리처럼 읽는다. 글자가 모두 ASCII 라
//! SQLite 의 기본 비교(BINARY, 바이트 순)와 Rust `str` 비교가 같은 순서를 낸다. 끝 글자가 `0` 인 값은
//! 만들지 않는다 — `"V0"` 과 `"V"` 는 뜻이 같은데 `"V"` 와 `"V0"` 사이에는 들어갈 값이 없기 때문이다.

use crate::error::{Error, Result};

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = DIGITS.len();

/// `before` 와 `after` 사이에 오는 새 `position` 을 만든다. `None` 은 그쪽 끝이 열려 있다는 뜻이다
/// (`before` 가 `None` 이면 맨 앞, `after` 가 `None` 이면 맨 뒤, 둘 다 `None` 이면 빈 목록의 첫 값).
///
/// 다른 행의 `position` 은 바꾸지 않는다. 길이:
/// - 맨 뒤(또는 맨 앞)에 하나씩 더하면 약 61개마다 한 글자 는다.
/// - 같은 두 값 사이에 계속 넣으면 사이가 반씩 줄어 약 6개마다 한 글자 는다. 어느 쪽으로 몰아 넣을지
///   모르는 채로 정하는 값이라 이보다 짧게 할 수 없다. 한꺼번에 여럿을 넣을 때는
///   [`positions_between`] 이 길이를 개수의 로그로 줄인다.
///
/// 두 값 중 하나가 이 함수가 만드는 꼴이 아니거나 `before >= after` 면 [`Error::InvalidPosition`].
pub fn position_between(before: Option<&str>, after: Option<&str>) -> Result<String> {
    let before = before.map(validated).transpose()?;
    let after = after.map(validated).transpose()?;
    let bytes = match (before, after) {
        (None, None) => vec![DIGITS[BASE / 2]],
        (Some(a), None) => increment(a),
        (None, Some(b)) => decrement(b),
        (Some(a), Some(b)) => {
            if a >= b {
                return Err(Error::InvalidPosition);
            }
            midpoint(a, Some(b))
        }
    };
    Ok(String::from_utf8(bytes).expect("position digits are ASCII"))
}

/// `before` 와 `after` 사이에 `count` 개를 차례로 넣을 값. 돌려준 값은 오름차순이다.
///
/// 양쪽이 다 정해져 있으면 반씩 나눠 채워 길이가 `count` 의 로그로 는다. 한쪽이 열려 있으면 그쪽으로
/// 하나씩 이어 붙인다([`position_between`] 의 맨 뒤·맨 앞과 같은 길이).
pub fn positions_between(
    before: Option<&str>,
    after: Option<&str>,
    count: usize,
) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(count);
    match (before, after) {
        (Some(_), Some(_)) => fill_between(before, after, count, &mut out)?,
        (_, None) => {
            let mut prev = before.map(str::to_owned);
            for _ in 0..count {
                let next = position_between(prev.as_deref(), None)?;
                out.push(next.clone());
                prev = Some(next);
            }
        }
        (None, Some(_)) => {
            let mut next = after.map(str::to_owned);
            for _ in 0..count {
                let prev = position_between(None, next.as_deref())?;
                out.push(prev.clone());
                next = Some(prev);
            }
            out.reverse();
        }
    }
    Ok(out)
}

fn fill_between(
    before: Option<&str>,
    after: Option<&str>,
    count: usize,
    out: &mut Vec<String>,
) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    let mid = position_between(before, after)?;
    let left = count / 2;
    fill_between(before, Some(&mid), left, out)?;
    out.push(mid.clone());
    fill_between(Some(&mid), after, count - left - 1, out)
}

pub(super) fn validated(position: &str) -> Result<&[u8]> {
    let bytes = position.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.last() != Some(&DIGITS[0])
        && bytes.iter().all(|b| b.is_ascii_alphanumeric());
    if valid {
        Ok(bytes)
    } else {
        Err(Error::InvalidPosition)
    }
}

fn digit(b: u8) -> usize {
    DIGITS
        .iter()
        .position(|d| *d == b)
        .expect("validated position digit")
}

/// `a` 보다 큰 짧은 값. 첫 자리를 하나 올리고, 첫 자리가 이미 끝(`z`)이면 그 뒤 자리를 올린다.
fn increment(a: &[u8]) -> Vec<u8> {
    match a.split_first() {
        None => vec![DIGITS[1]],
        Some((&first, rest)) => {
            let d = digit(first);
            if d + 1 < BASE {
                vec![DIGITS[d + 1]]
            } else {
                let mut out = vec![first];
                out.extend(increment(rest));
                out
            }
        }
    }
}

/// `b` 보다 작은 짧은 값. [`increment`] 의 거울이다. 끝이 `0` 이 되지 않게 `1` 아래로는 `0z` 로 내려간다.
fn decrement(b: &[u8]) -> Vec<u8> {
    let (&first, rest) = b.split_first().expect("validated position is not empty");
    match digit(first) {
        d if d >= 2 => vec![DIGITS[d - 1]],
        // "1" 은 "1V" 보다 작다(앞부분이 같으면 짧은 쪽이 먼저).
        1 if !rest.is_empty() => vec![first],
        1 => vec![DIGITS[0], DIGITS[BASE - 1]],
        _ => {
            let mut out = vec![first];
            out.extend(decrement(rest));
            out
        }
    }
}

/// `a < b` 인 두 값의 가운데. `a` 가 비었으면 0, `b` 가 `None` 이면 1(소수로 읽어)로 본다.
fn midpoint(a: &[u8], b: Option<&[u8]>) -> Vec<u8> {
    if let Some(b) = b {
        // 같은 앞부분은 그대로 두고 그 뒤에서 가운데를 찾는다. `a` 가 짧으면 뒤를 0으로 채워 비교한다.
        let common = b
            .iter()
            .enumerate()
            .take_while(|(i, d)| a.get(*i).copied().unwrap_or(DIGITS[0]) == **d)
            .count();
        if common > 0 {
            let mut out = b[..common].to_vec();
            out.extend(midpoint(
                a.get(common..).unwrap_or_default(),
                Some(&b[common..]),
            ));
            return out;
        }
    }
    let da = a.first().map_or(0, |d| digit(*d));
    let db = b.map_or(BASE, |b| digit(b[0]));
    if db - da > 1 {
        return vec![DIGITS[(da + db) / 2]];
    }
    match b {
        // 첫 자리가 이웃이고 `b` 가 더 길면 `b` 의 첫 자리 하나가 둘 사이에 온다.
        Some(b) if b.len() > 1 => vec![b[0]],
        _ => {
            let mut out = vec![DIGITS[da]];
            out.extend(midpoint(a.get(1..).unwrap_or_default(), None));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험마다 같은 순서가 나오는 작은 난수(xorshift64).
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    fn insert_at(list: &mut Vec<String>, index: usize) {
        let before = index.checked_sub(1).map(|i| list[i].as_str());
        let after = list.get(index).map(String::as_str);
        let p = position_between(before, after).unwrap();
        if let Some(b) = before {
            assert!(b < p.as_str(), "{b} < {p}");
        }
        if let Some(a) = after {
            assert!(p.as_str() < a, "{p} < {a}");
        }
        list.insert(index, p);
    }

    fn assert_strictly_sorted(list: &[String]) {
        for w in list.windows(2) {
            assert!(w[0] < w[1], "{} < {}", w[0], w[1]);
        }
    }

    #[test]
    fn random_inserts_keep_the_intended_order() {
        for seed in [1_u64, 7, 42, 0x9E37_79B9_7F4A_7C15] {
            let mut rng = Rng(seed);
            let mut list = Vec::new();
            for _ in 0..2000 {
                let index = rng.below(list.len() + 1);
                insert_at(&mut list, index);
            }
            // 목록의 순서가 곧 삽입 의도다. 값으로 정렬해도 같은 순서여야 한다.
            let mut sorted = list.clone();
            sorted.sort();
            assert_eq!(sorted, list);
            assert_strictly_sorted(&list);
            let longest = list.iter().map(String::len).max().unwrap();
            assert!(longest <= 12, "seed {seed}: longest {longest}");
        }
    }

    #[test]
    fn appending_grows_about_one_char_per_61() {
        let mut list = Vec::new();
        for _ in 0..1000 {
            let end = list.len();
            insert_at(&mut list, end);
        }
        assert_strictly_sorted(&list);
        assert!(list.last().unwrap().len() <= 1000 / 61 + 2);

        let mut list = Vec::new();
        for _ in 0..1000 {
            insert_at(&mut list, 0);
        }
        assert_strictly_sorted(&list);
        assert!(list[0].len() <= 1000 / 61 + 3);
    }

    #[test]
    fn inserting_at_the_same_spot_stays_bounded() {
        // 「A 바로 뒤」에 계속 넣기와 「B 바로 앞」에 계속 넣기. 사이가 반씩 줄어 약 6개마다 한 글자.
        for pick in [|_: usize| 1, |len: usize| len - 1] {
            let mut list = vec![
                position_between(None, None).unwrap(),
                position_between(Some("V"), None).unwrap(),
            ];
            for _ in 0..1000 {
                let index = pick(list.len());
                insert_at(&mut list, index);
            }
            assert_strictly_sorted(&list);
            let longest = list.iter().map(String::len).max().unwrap();
            assert!(longest <= 1000 / 5 + 3, "longest {longest}");
        }
    }

    #[test]
    fn bulk_positions_are_sorted_and_short() {
        let all = positions_between(Some("V"), Some("W"), 1000).unwrap();
        assert_eq!(all.len(), 1000);
        assert!("V" < all[0].as_str() && all[999].as_str() < "W");
        assert_strictly_sorted(&all);
        assert!(all.iter().all(|p| p.len() <= 4));

        let tail = positions_between(Some("V"), None, 100).unwrap();
        assert!("V" < tail[0].as_str());
        assert_strictly_sorted(&tail);
        let head = positions_between(None, Some("V"), 100).unwrap();
        assert!(head[99].as_str() < "V");
        assert_strictly_sorted(&head);
        assert!(positions_between(None, None, 0).unwrap().is_empty());
    }

    #[test]
    fn edge_cases() {
        assert_eq!(position_between(None, None).unwrap(), "V");
        assert_eq!(position_between(Some("V"), Some("W")).unwrap(), "VV");
        // 첫 자리가 이웃이고 뒤가 더 길면 뒤의 첫 자리 하나로 끝난다("VV" 보다 짧다).
        assert_eq!(position_between(Some("V"), Some("W1")).unwrap(), "W");
        assert_eq!(position_between(Some("z"), None).unwrap(), "z1");
        assert_eq!(position_between(None, Some("1")).unwrap(), "0z");
        assert_eq!(position_between(None, Some("1V")).unwrap(), "1");
        assert_eq!(position_between(None, Some("01")).unwrap(), "00z");
        // `a` 가 짧아 0으로 채워 비교하는 앞부분.
        let p = position_between(Some("1"), Some("10V")).unwrap();
        assert!("1" < p.as_str() && p.as_str() < "10V", "{p}");
    }

    #[test]
    fn rejects_values_it_would_not_make() {
        for bad in ["", "V0", "a-b", "가"] {
            assert!(matches!(
                position_between(Some(bad), None),
                Err(Error::InvalidPosition)
            ));
        }
        assert!(matches!(
            position_between(Some("W"), Some("V")),
            Err(Error::InvalidPosition)
        ));
        assert!(matches!(
            position_between(Some("V"), Some("V")),
            Err(Error::InvalidPosition)
        ));
    }
}
