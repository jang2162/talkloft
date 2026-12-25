//! 녹음 길이를 매니페스트의 `duration_ms` 에 채운다(`talkloft eval durations`).
//!
//! 매니페스트는 사람이 주석을 달아 고치는 파일이라 다시 직렬화하지 않는다. 원문에서 `duration_ms:` 줄의 값만
//! 바꾸고 주석·줄 순서·나머지 줄은 바이트 그대로 둔다. 정답 문장(`verbatim`·`expected`)은 읽은 매니페스트에
//! `Sensitive` 로만 있고 어디에도 찍지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use crate::audio::read_wav;
use crate::error::EvalError;
use crate::manifest::{Manifest, Mic};

/// 바뀔 `duration_ms` 하나.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DurationChange {
    pub id: String,
    /// 지금 매니페스트의 값. `null` 이면 `None`.
    pub from: Option<u64>,
    pub to: u64,
}

/// 오디오 폴더의 내장 마이크 녹음과 매니페스트를 맞대 본 결과. 매니페스트 순서다.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DurationPlan {
    pub changes: Vec<DurationChange>,
    /// 녹음이 있고 값이 이미 같은 발화 수.
    pub unchanged: usize,
    /// 녹음 파일이 폴더에 없어 건너뛴 발화.
    pub absent: Vec<String>,
}

/// 각 발화의 `audio.builtin` 녹음 길이를 읽어 지금 값과 견준다. 형식이 틀린 녹음이 하나라도 있으면 멈춘다 —
/// 평가 실행도 그 파일에서 멈추므로 여기서 먼저 알린다.
pub fn plan_durations(manifest: &Manifest, audio_dir: &Path) -> Result<DurationPlan, EvalError> {
    if !audio_dir.is_dir() {
        return Err(EvalError::io(
            audio_dir,
            std::io::Error::new(std::io::ErrorKind::NotFound, "폴더가 없습니다"),
        ));
    }
    let mut plan = DurationPlan::default();
    for item in &manifest.items {
        let Some(file) = item.audio_file(Mic::Builtin) else {
            continue;
        };
        let path = audio_dir.join(file);
        if !path.is_file() {
            plan.absent.push(item.id.clone());
            continue;
        }
        let to = read_wav(&path)?.duration_ms();
        if item.duration_ms == Some(to) {
            plan.unchanged += 1;
        } else {
            plan.changes.push(DurationChange {
                id: item.id.clone(),
                from: item.duration_ms,
                to,
            });
        }
    }
    Ok(plan)
}

/// 매니페스트 원문에서 `changes` 의 발화마다 `duration_ms:` 줄의 값만 바꾼 원문을 돌려준다.
///
/// 발화는 `- id: <id>` 줄로 찾고, 그 항목 안에서 `id` 와 같은 들여쓰기의 `duration_ms:` 줄을 바꾼다. 값 뒤의
/// 주석과 줄 끝(`\n`·`\r\n`)은 그대로 둔다. 줄을 찾지 못한 발화가 있으면(키가 없거나 `{ … }` 한 줄 꼴) 아무것도
/// 바꾸지 않고 오류다. 바꾼 원문을 다시 읽어 바뀐 발화의 값만 달라졌는지 확인한다.
pub fn set_durations(text: &str, changes: &[DurationChange]) -> Result<String, EvalError> {
    let wanted: BTreeMap<&str, u64> = changes.iter().map(|c| (c.id.as_str(), c.to)).collect();
    let mut out = String::with_capacity(text.len());
    let mut done: BTreeSet<&str> = BTreeSet::new();
    // 지금 보고 있는 항목: (id, 키 들여쓰기).
    let mut current: Option<(String, usize)> = None;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let indent = body.len() - body.trim_start().len();
        let trimmed = body.trim_start();
        if let Some(rest) = trimmed.strip_prefix("- ")
            && let Some(id) = rest.trim_start().strip_prefix("id:")
        {
            let key_indent = indent + 2 + (rest.len() - rest.trim_start().len());
            current = Some((scalar(id).to_owned(), key_indent));
        } else if !trimmed.is_empty() && !trimmed.starts_with('#') {
            if current.as_ref().is_some_and(|(_, key)| indent < *key) {
                current = None;
            }
            if let Some((id, key)) = &current
                && indent == *key
                && let Some(value) = trimmed.strip_prefix("duration_ms:")
                && let Some((&wanted_id, &ms)) = wanted.get_key_value(id.as_str())
            {
                // 값 뒤 주석은 앞 공백까지 그대로 둔다(`null   # 메모` → `4100   # 메모`).
                let value = value.trim_start();
                let comment = value
                    .find(" #")
                    .map_or("", |i| &value[value[..i].trim_end().len()..]);
                let ending = &line[body.len()..];
                out.push_str(&format!(
                    "{}duration_ms: {ms}{comment}{ending}",
                    &body[..indent]
                ));
                done.insert(wanted_id);
                continue;
            }
        }
        out.push_str(line);
    }

    let missing: Vec<&str> = wanted
        .keys()
        .filter(|id| !done.contains(*id))
        .copied()
        .collect();
    if !missing.is_empty() {
        return Err(EvalError::ManifestEdit(format!(
            "`duration_ms:` 줄을 찾지 못한 발화: {}. 그 항목에 `duration_ms: null` 줄을 두고 다시 실행하세요",
            missing.join(", ")
        )));
    }

    let before = Manifest::parse(text)?;
    let after = Manifest::parse(&out)?;
    let same_shape = before.items.len() == after.items.len()
        && before.items.iter().zip(&after.items).all(|(b, a)| {
            let expected = wanted.get(b.id.as_str()).copied().or(b.duration_ms);
            b.id == a.id && a.duration_ms == expected
        });
    if !same_shape {
        return Err(EvalError::ManifestEdit(
            "바꾼 매니페스트를 다시 읽은 값이 계획과 다릅니다. 저장하지 않았습니다".to_owned(),
        ));
    }
    Ok(out)
}

/// YAML 스칼라 하나: 뒤 주석을 떼고 따옴표를 벗긴다.
fn scalar(value: &str) -> &str {
    let value = value.find(" #").map_or(value, |i| &value[..i]).trim();
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
        .unwrap_or(value)
}
