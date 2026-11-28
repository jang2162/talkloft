//! 이 기기 칸이 없는 STT 체인(D-73 「`RemoteSttSource`」의 첫 몫, D-72 작업 C). Android 의 받아쓰기 세션
//! (`talkloft-ffi` `DictationSession`)이 녹음을 시작할 때 쓴다. 데스크톱은 이 기기 모델을 올리는 `EngineStt` 를 쓴다.
//!
//! - 방식 `local`(프로필 `stt.mode`, 없으면 기기 `stt.mode`): 녹음을 시작하지 않는다 — [`NoRemoteStt::NoLocalStt`].
//!   사람이 고른 값을 기기가 「기본 방식 따름」으로 바꿔 읽지 않는다(D-73).
//! - `remote_first`: 원격 칸만(데스크톱의 「이 기기 모델을 쓸 수 없음」과 같은 길, `info` 한 줄).
//! - `remote_only`: 원격 칸.
//! - 원격 ID 가 없거나(프로필 `stt.remote`, 없으면 기기 `stt.remote`) 그 제공자를 만들 수 없으면 [`NoRemoteStt::NoStt`]
//!   (D-75 「시작할 때 막는 것」의 「STT 가 없음」). 첫 실행에 아직 서버가 없는 경우다 — Android 검증은 원격 방식에 원격
//!   ID 가 없어도 오류로 보지 않으므로(D-72 작업 B2) 여기서 막는다.
//!
//! D-73 작업 E 가 `SttSlots`·`RemoteSttSource` 를 더할 때 이 함수를 그 안으로 옮긴다.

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

impl Assembly {
    /// 이 발화(`profile`, 없으면 기기 설정)의 원격 STT 체인. 칸은 원격 하나이고 시간 제한은 그 제공자의
    /// [`Assembly::stt_timeout`] 이다. 이 기기로 폴백하지 않으므로 그 칸이 실패하면 그 발화는 실패다(D-72 「받아쓰기 세션」).
    pub fn remote_stt_chain(&self, profile: Option<&Profile>) -> Result<SttChain, NoRemoteStt> {
        let stt = &self.config().config.stt;
        let mode = profile.and_then(|p| p.stt.mode).unwrap_or(stt.mode);
        if mode == SttMode::Local {
            return Err(NoRemoteStt::NoLocalStt);
        }
        let remote = profile
            .and_then(|p| p.stt.remote.as_deref())
            .or(stt.remote.as_deref())
            .ok_or(NoRemoteStt::NoStt)?;
        let provider = self.remote_stt(remote).map_err(|error| {
            tracing::warn!(provider = remote, %error, "remote stt unavailable");
            NoRemoteStt::NoStt
        })?;
        if mode == SttMode::RemoteFirst {
            tracing::info!(
                provider = remote,
                "remote_first without local stt on this device; remote only"
            );
        }
        Ok(self.stt_chain([provider]))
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
