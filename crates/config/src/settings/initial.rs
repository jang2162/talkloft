//! 새 설정 DB의 처음 값(config.md 「기본 설정」).

use std::path::PathBuf;

use serde_json::Value;

use super::fill::{NO_BUILT_IN_DEFAULT, built_in_config, overlay};
use super::import::{ImportFile, ImportMode, ImportOptions, import};
use super::{Document, Part, Settings};
use crate::config_file::Config;
use crate::defaults::default_text;
use crate::platform::Platform;

/// 그 OS의 기본 YAML(`crates/config/defaults/`)을 가져오기 길로 읽고, 기기 설정에서 앱 내장 기본값과 같은 값은
/// 거른다. 사용자가 정한 값이 아니어서, 앱 판이 내장 기본값을 바꾸면 따라가게 하려는 것이다.
///
/// 내장 기본값이 없는 것(제공자 정의, `llm.chain`, 프로필, 사전)은 그대로 둔다. 제공자 정의는 정의째로 두고
/// 안의 필드(`device: auto` 등)도 거르지 않는다.
pub fn initial_settings(platform: Platform) -> Settings {
    let files: Vec<ImportFile> = [Part::Config, Part::Profiles, Part::Dictionary]
        .into_iter()
        .map(|part| {
            let kind = part.file_kind().expect("YAML 몫이다");
            ImportFile {
                part,
                path: PathBuf::from("defaults").join(part.file_name()),
                text: default_text(kind, platform)
                    .expect("세 몫은 기본 파일이 있다")
                    .into_owned(),
            }
        })
        .collect();
    let options = ImportOptions {
        mode: ImportMode::Replace,
        platform,
        home: None,
    };
    let mut settings = match import(&files, &Settings::default(), &options) {
        Ok(imported) => imported.settings,
        Err(errors) => panic!("기본 YAML 은 가져오기 검증을 통과해야 한다:\n{errors}"),
    };
    drop_built_in(&mut settings.config, platform);
    settings
}

/// 읽은 결과가 달라지지 않는 키를 위에서부터 지운다. 값을 글자로 비교하지 않고 읽은 `Config`로 비교한다 —
/// 같은 단축키를 `escape`로도 `{ keys: escape }`로도 쓸 수 있기 때문이다.
fn drop_built_in(config: &mut Document, platform: Platform) {
    let reference = read(config, platform);
    let mut path = Vec::new();
    drop_under(config, &mut path, &reference, platform);
}

fn drop_under(
    whole: &mut Document,
    path: &mut Vec<String>,
    reference: &Config,
    platform: Platform,
) {
    let keys: Vec<String> = match node(whole, path) {
        Some(map) => map.keys().cloned().collect(),
        None => return,
    };
    for key in keys {
        path.push(key);
        let exempt = NO_BUILT_IN_DEFAULT
            .iter()
            .any(|kept| kept.iter().eq(path.iter()));
        if !exempt {
            let mut without = whole.clone();
            remove(&mut without, path);
            if read(&without, platform) == *reference {
                *whole = without;
            } else if node(whole, path).is_some() {
                drop_under(whole, path, reference, platform);
            }
        }
        path.pop();
    }
    if !path.is_empty() && node(whole, path).is_some_and(|map| map.is_empty()) {
        remove(whole, path);
    }
}

fn read(config: &Document, platform: Platform) -> Config {
    let mut filled = built_in_config(platform);
    overlay(&mut filled, config);
    serde_json::from_value(Value::Object(filled)).expect("기본 YAML 은 타입으로 읽힌다")
}

fn node<'a>(document: &'a Document, path: &[String]) -> Option<&'a Document> {
    path.iter()
        .try_fold(document, |map, key| map.get(key)?.as_object())
}

fn remove(document: &mut Document, path: &[String]) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut map = document;
    for key in parents {
        match map.get_mut(key).and_then(Value::as_object_mut) {
            Some(child) => map = child,
            None => return,
        }
    }
    map.remove(last);
}
