//! 프로필 결정 (hotkeys-profiles.md 「어떤 프로필을 쓰나」, config.md 「profiles.yaml」).
//!
//! 녹음을 시작할 때 한 번 정하고, 녹음 도중 포커스 앱이 바뀌어도 바꾸지 않는다. 포커스 앱은 OS 를 아는
//! 데스크톱 앱이 읽어 문자열로 넘긴다(규칙 1). 창 제목은 매칭에만 쓰고 어떤 로그에도 남기지 않는다(규칙 3).

use std::collections::HashSet;
use std::fmt;

use regex::Regex;
use talkloft_config::{Platform, ProfilesFile};

/// 프로필을 어떻게 골랐나. 녹음 알약이 「전용 단축키」와 「앱 매칭」을 작은 표시로 구분한다(floating-ui.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSource {
    /// 프로필 전용 단축키.
    Hotkey,
    /// 포커스 앱이 그 프로필의 `match` 에 맞았다.
    AppMatch,
    /// `profiles.yaml` 의 `default`.
    Default,
}

/// 고른 프로필. `index` 는 `ProfilesFile::profiles` 안의 위치다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileChoice {
    pub index: usize,
    pub id: String,
    pub source: ProfileSource,
}

/// `profiles.yaml` 하나를 매칭용으로 준비한 것(창 제목 정규식 컴파일). 설정을 다시 읽을 때 새로 만든다.
#[derive(Clone)]
pub struct ProfileMatcher {
    rules: Vec<Rule>,
    /// `default` 가 가리키는 켜진 프로필.
    default: Option<usize>,
}

#[derive(Clone)]
struct Rule {
    index: usize,
    id: String,
    enabled: bool,
    /// Android 패키지 이름은 대소문자를 가린다(D-75). 번들 ID·실행 파일 이름은 가리지 않는다.
    case_sensitive: bool,
    /// 이 OS 의 앱 조건(`macos_bundle`·`windows_exe`·`android_package` 가운데 하나).
    apps: Vec<String>,
    /// 이 OS 에서 자동 선택될 수 없다: 다른 OS 쪽 목록에만 앱 조건이 있거나, Android 에서 창 제목 조건이 있다(아래).
    unmatchable: bool,
    titles: Vec<Regex>,
}

// 창 제목 정규식에는 창 제목이 들어 있어 찍지 않는다(규칙 3). 개수만 보인다.
impl fmt::Debug for ProfileMatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rules: Vec<_> = self
            .rules
            .iter()
            .map(|r| (r.id.as_str(), r.enabled, r.apps.len(), r.titles.len()))
            .collect();
        f.debug_struct("ProfileMatcher")
            .field("rules (id, enabled, apps, titles)", &rules)
            .field("default", &self.default)
            .finish()
    }
}

impl ProfileMatcher {
    pub fn new(profiles: &ProfilesFile, platform: Platform) -> Self {
        let mut seen = HashSet::new();
        let rules: Vec<Rule> = profiles
            .profiles
            .iter()
            .enumerate()
            // 같은 `id` 가 두 번 나오면 앞의 것만 본다 — `ProfilesFile::get`, `ConfigSet::hotkeys` 와 같다.
            .filter(|(_, p)| seen.insert(p.id.as_str()))
            .map(|(index, p)| {
                let m = &p.app_match;
                // 지금 OS 의 앱 목록이 비어 있고 다른 OS 의 목록만 있으면 자동 선택하지 않는다(config.md 「profiles.yaml」).
                let others_only = |own: &[String], others: [&[String]; 2]| {
                    own.is_empty() && others.iter().any(|o| !o.is_empty())
                };
                let (apps, unmatchable) = match platform {
                    Platform::MacOs => (
                        m.macos_bundle.clone(),
                        others_only(&m.macos_bundle, [&m.windows_exe, &m.android_package]),
                    ),
                    Platform::Windows => (
                        m.windows_exe.clone(),
                        others_only(&m.windows_exe, [&m.macos_bundle, &m.android_package]),
                    ),
                    // Android 는 `android_package` 만 본다. 창 제목이 없으므로 `window_title` 이 있는 프로필은 늘 맞지
                    // 않는다(D-75 「프로필」) — 다른 뜻으로 바꾸지 않고 「맞지 않음」으로 읽는다.
                    Platform::Android => (
                        m.android_package.clone(),
                        !m.window_title.is_empty()
                            || others_only(&m.android_package, [&m.macos_bundle, &m.windows_exe]),
                    ),
                };
                Rule {
                    index,
                    id: p.id.clone(),
                    enabled: p.enabled,
                    case_sensitive: platform == Platform::Android,
                    apps,
                    unmatchable,
                    // 틀린 정규식은 설정 검증이 이미 오류로 막는다. 여기까지 왔으면 건너뛴다.
                    titles: p
                        .app_match
                        .window_title
                        .iter()
                        .filter_map(|pattern| Regex::new(pattern).ok())
                        .collect(),
                }
            })
            .collect();
        let enabled = |id: &str| rules.iter().find(|r| r.id == id && r.enabled);
        let default = profiles
            .default
            .as_deref()
            .and_then(enabled)
            .map(|r| r.index);
        Self { rules, default }
    }

    /// `forced` 는 프로필 전용 단축키(Android 는 키보드의 프로필 칩)로 고른 프로필 ID, `app_id` 는 macOS 번들 ID,
    /// Windows 실행 파일 이름, Android 패키지 이름이다. 전용 단축키도 앱 매칭도 아니고 `default` 가 없거나 꺼진 프로필을 가리키면 `None` — 그때는
    /// `config.yaml` 의 기본값으로 녹음한다(결정 7). 목록의 다른 프로필로 대신하지 않는다: 그러면 첫 프로필의
    /// 출력 설정(`press_enter` 등)이 아무 앱에서나 쓰이고, 목록 순서만 바꿔도 동작이 조용히 바뀐다.
    ///
    /// 전용 단축키의 프로필이 없거나 꺼졌으면(설정을 다시 읽은 사이) 앱 매칭으로 넘어간다.
    pub fn choose(
        &self,
        forced: Option<&str>,
        app_id: Option<&str>,
        window_title: Option<&str>,
    ) -> Option<ProfileChoice> {
        let pick = |rule: &Rule, source| ProfileChoice {
            index: rule.index,
            id: rule.id.clone(),
            source,
        };
        if let Some(rule) = forced.and_then(|id| self.enabled_rule(|r| r.id == id)) {
            return Some(pick(rule, ProfileSource::Hotkey));
        }
        if let Some(rule) = self.enabled_rule(|r| r.matches(app_id, window_title)) {
            return Some(pick(rule, ProfileSource::AppMatch));
        }
        let index = self.default?;
        self.rules
            .iter()
            .find(|r| r.index == index)
            .map(|rule| pick(rule, ProfileSource::Default))
    }

    fn enabled_rule(&self, test: impl Fn(&Rule) -> bool) -> Option<&Rule> {
        self.rules.iter().find(|r| r.enabled && test(r))
    }
}

impl Rule {
    /// 앱 조건 중 하나가 맞고, 창 제목 조건이 있으면 그것도 맞아야 한다(config.md 「profiles.yaml」).
    /// 앱 조건 없이 창 제목만 있으면 창 제목만 본다. 조건이 하나도 없으면 자동 선택하지 않는다.
    fn matches(&self, app_id: Option<&str>, window_title: Option<&str>) -> bool {
        if self.unmatchable || (self.apps.is_empty() && self.titles.is_empty()) {
            return false;
        }
        // 번들 ID 와 Windows 실행 파일 이름은 대소문자를 가리지 않는다(`OUTLOOK.EXE` 예시). Android 패키지 이름은
        // 가린다(`com.Slack`).
        let same = |a: &String, app: &str| {
            if self.case_sensitive {
                a == app
            } else {
                a.eq_ignore_ascii_case(app)
            }
        };
        let app_ok = self.apps.is_empty()
            || app_id.is_some_and(|app| self.apps.iter().any(|a| same(a, app)));
        let title_ok = self.titles.is_empty()
            || window_title.is_some_and(|title| self.titles.iter().any(|re| re.is_match(title)));
        app_ok && title_ok
    }
}

#[cfg(test)]
mod tests;
