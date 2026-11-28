//! 이 기기 칸이 없는 STT 소스(D-73 「`RemoteSttSource`」, D-72 작업 C 의 `remote_stt_chain` 을 옮김). Android 의 받아쓰기
//! 세션(`talkloft-ffi` `DictationSession`)이 녹음을 시작할 때 쓴다. 데스크톱은 이 기기 모델을 올리는 `EngineStt` 가
//! [`crate::SttSlots`] 를 받아 쓴다.
//!
//! - 방식 `local`(프로필 `stt.mode`, 없으면 기기 `stt.mode`): 녹음을 시작하지 않는다 — [`NoRemoteStt::NoLocalStt`].
//!   사람이 고른 값을 기기가 「기본 방식 따름」으로 바꿔 읽지 않는다(D-73).
//! - `remote_first`: 원격 칸만(데스크톱의 「이 기기 모델을 쓸 수 없음」과 같은 길, `info` 한 줄).
//! - `remote_only`: 원격 칸.
//! - 원격 ID 가 없거나(프로필 `stt.remote`, 없으면 기기 `stt.remote`) 그 제공자를 만들 수 없으면 [`NoRemoteStt::NoStt`]
//!   (D-75 「시작할 때 막는 것」의 「STT 가 없음」). 첫 실행에 아직 서버가 없는 경우다 — Android 검증은 원격 방식에 원격
//!   ID 가 없어도 오류로 보지 않으므로(D-72 작업 B2) 여기서 막는다.
//!
//! 경로 이름(`remote>local`)을 거치지 않고 방식과 원격 ID 로 바로 고른다. Android 설정에는 `stt.default` 가 가리키는 이
//! 기기 제공자가 없어 `remote_first` 의 경로 이름이 [`Assembly::stt_route`] 로 풀리지 않기 때문이다.

use talkloft_config::Profile;
use talkloft_config::config_file::SttMode;
use talkloft_core::SttChain;

use crate::Assembly;

/// 이 기기 칸 없이는 받아쓸 수 없는 까닭. [`NoRemoteStt::code`] 는 ffi 의 `NotReady { reason }` 이다.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoRemoteStt {
    /// 원격·클라우드 STT 가 설정되지 않았다(원격 ID 없음, 또는 그 ID 의 원격 제공자가 없음).
    #[error("no remote STT provider is configured")]
    NoStt,
    /// 이 발화의 STT 방식이 `local` 인데 이 기기 STT 가 없다.
    #[error("the STT mode is `local` and this device has no local STT")]
    NoLocalStt,
}

impl NoRemoteStt {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoStt => "no_stt",
            Self::NoLocalStt => "no_local_stt",
        }
    }
}

/// 이 기기 칸이 없는 STT 소스. 구성 하나를 빌려 발화마다 [`RemoteSttSource::chain`] 을 부른다.
#[derive(Debug, Clone, Copy)]
pub struct RemoteSttSource<'a> {
    assembly: &'a Assembly,
}

impl<'a> RemoteSttSource<'a> {
    pub fn new(assembly: &'a Assembly) -> Self {
        Self { assembly }
    }

    /// 이 발화(`profile`, 없으면 기기 설정)의 원격 STT 체인. 칸은 원격 하나이고 시간 제한은 그 제공자의
    /// [`Assembly::stt_timeout`] 이다. 이 기기로 폴백하지 않으므로 그 칸이 실패하면 그 발화는 실패다(D-72 「받아쓰기 세션」).
    pub fn chain(&self, profile: Option<&Profile>) -> Result<SttChain, NoRemoteStt> {
        let assembly = self.assembly;
        let mode = assembly.stt_mode(profile);
        if mode == SttMode::Local {
            return Err(NoRemoteStt::NoLocalStt);
        }
        let remote = assembly.stt_remote_id(profile).ok_or(NoRemoteStt::NoStt)?;
        let provider = assembly.remote_stt(remote).map_err(|error| {
            tracing::warn!(provider = remote, %error, "remote stt unavailable");
            NoRemoteStt::NoStt
        })?;
        if mode == SttMode::RemoteFirst {
            tracing::info!(
                provider = remote,
                "remote_first without local stt on this device; remote only"
            );
        }
        Ok(assembly.stt_chain([provider]))
    }
}

impl Assembly {
    /// [`RemoteSttSource::chain`]. ffi 의 받아쓰기 세션이 부른다.
    pub fn remote_stt_chain(&self, profile: Option<&Profile>) -> Result<SttChain, NoRemoteStt> {
        RemoteSttSource::new(self).chain(profile)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use talkloft_config::{ConfigSet, FileKind, Platform, Sources};

    use super::*;
    use crate::Secrets;
    use crate::secrets::MemorySecretStore;

    /// Android 규칙으로 읽은 구성. 기기 `stt` 절 앞부분과 프로필 목록 본문을 받는다.
    fn assembly(stt_head: &str, profiles: &str) -> Assembly {
        let config = format!(
            "version: 1\nstt:\n{stt_head}  providers:\n    home: {{ type: openai_compatible, base_url: 'http://127.0.0.1:18178/v1', model: whisper-large-v3-turbo, timeout_ms: 4321 }}\n    dg: {{ type: deepgram, api_key: 'keychain:dg' }}\nllm:\n  chain: []\n"
        );
        let set = ConfigSet::from_sources(
            &Sources::new("/cfg")
                .with(FileKind::Config, config)
                .with(
                    FileKind::Profiles,
                    format!("version: 1\nprofiles:\n{profiles}"),
                )
                .with(FileKind::Dictionary, "version: 1\n"),
            Platform::Android,
        )
        .expect("Android 규칙으로 통과한다")
        .value;
        let secrets = Secrets::new(Arc::new(MemorySecretStore::new()), |_| None);
        Assembly::build(Arc::new(set), &secrets).unwrap()
    }

    fn refusal(a: &Assembly, profile: Option<&Profile>) -> NoRemoteStt {
        a.remote_stt_chain(profile).err().expect("refused")
    }

    fn profile<'a>(a: &'a Assembly, id: &str) -> Option<&'a Profile> {
        a.config().profiles.profiles.iter().find(|p| p.id == id)
    }

    fn chain_ids(chain: &SttChain) -> Vec<(String, Option<std::time::Duration>)> {
        chain
            .entries()
            .iter()
            .map(|e| (e.provider.id().to_owned(), e.timeout))
            .collect()
    }

    #[test]
    fn remote_only_and_remote_first_give_the_remote_slot_alone() {
        let ms = Some(std::time::Duration::from_millis(4321));
        for mode in ["remote_only", "remote_first"] {
            let a = assembly(&format!("  mode: {mode}\n  remote: home\n"), "  - id: p\n");
            let chain = a.remote_stt_chain(None).unwrap();
            assert_eq!(chain_ids(&chain), [("home".to_owned(), ms)], "{mode}");
            let chain = a.remote_stt_chain(profile(&a, "p")).unwrap();
            assert_eq!(chain_ids(&chain), [("home".to_owned(), ms)], "{mode}");
        }
    }

    /// 방식은 프로필 `stt.mode`, 없으면 기기 `stt.mode` 다. `local` 은 이 기기 STT 가 없어 막는다(D-73).
    #[test]
    fn a_local_mode_is_refused_whether_it_comes_from_the_profile_or_the_device() {
        let a = assembly(
            "  mode: remote_only\n  remote: home\n",
            "  - id: local\n    stt: { mode: local }\n  - id: plain\n",
        );
        assert_eq!(refusal(&a, profile(&a, "local")), NoRemoteStt::NoLocalStt);
        assert!(a.remote_stt_chain(profile(&a, "plain")).is_ok());

        let a = assembly(
            "  mode: local\n  remote: home\n",
            "  - id: remote\n    stt: { mode: remote_only }\n  - id: plain\n",
        );
        assert_eq!(refusal(&a, None), NoRemoteStt::NoLocalStt);
        assert_eq!(refusal(&a, profile(&a, "plain")), NoRemoteStt::NoLocalStt);
        assert!(a.remote_stt_chain(profile(&a, "remote")).is_ok());
    }

    /// 원격 ID 는 프로필 `stt.remote`, 없으면 기기 `stt.remote` 다. 어디에도 없으면 「STT 가 없음」이다.
    #[test]
    fn no_remote_id_anywhere_is_no_stt_and_the_profile_remote_wins() {
        let a = assembly(
            "  mode: remote_only\n",
            "  - id: dg\n    stt: { remote: dg }\n  - id: plain\n",
        );
        assert_eq!(refusal(&a, None), NoRemoteStt::NoStt);
        assert_eq!(refusal(&a, profile(&a, "plain")), NoRemoteStt::NoStt);
        let chain = a.remote_stt_chain(profile(&a, "dg")).unwrap();
        assert_eq!(chain_ids(&chain)[0].0, "dg");
    }

    #[test]
    fn refusal_codes_are_the_not_ready_reasons() {
        assert_eq!(NoRemoteStt::NoStt.code(), "no_stt");
        assert_eq!(NoRemoteStt::NoLocalStt.code(), "no_local_stt");
    }
}
