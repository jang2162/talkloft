//! STT 경로 이름을 칸으로 풀기(D-73 「STT 라우팅·폴백을 공통 코어로」의 `SttSlots`). 경로 이름(D-55,
//! [`Assembly::stt_provider_name`])을 [`Assembly::stt_route`] 로 풀고 원격 칸의 제공자를 만든다. 이 기기 칸은 이름만
//! 준다 — 올리는 것(엔진 워커, 필요할 때 올리기, 되돌리기)은 데스크톱 셸 `EngineStt` 몫이다.
//!
//! 이 기기 칸이 없는 플랫폼(Android)은 경로 이름 대신 방식과 원격 ID 로 바로 고르는 [`crate::RemoteSttSource`] 를 쓴다 —
//! Android 설정에는 `stt.default` 가 가리키는 이 기기 제공자가 없어 `remote>local` 이름이 풀리지 않는다.

use std::sync::Arc;

use talkloft_config::config_file::SttMode;
use talkloft_core::SttProvider;

use crate::{Assembly, AssemblyError};

/// 경로 이름 하나를 푼 칸. 체인 순서는 원격 → 이 기기다(providers.md 「STT 방식과 체인」).
#[derive(Clone)]
pub struct SttSlots {
    /// 그 경로의 방식. `remote_first` 에서 이 기기 칸을 쓸 수 없을 때 원격만으로 받아쓸지 부르는 쪽이 정한다.
    pub mode: SttMode,
    /// 원격 칸(`remote_first`·`remote_only`). 키를 얻지 못한 제공자도 키 없이 만들어 둔다(호출 때 `Auth`).
    pub remote: Option<Arc<dyn SttProvider>>,
    /// 이 기기 칸의 제공자 ID(`local`·`remote_first`). 올리는 것은 부르는 쪽이다.
    pub local: Option<String>,
}

impl std::fmt::Debug for SttSlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SttSlots")
            .field("mode", &self.mode)
            .field("remote", &self.remote.as_ref().map(|p| p.id().to_owned()))
            .field("local", &self.local)
            .finish()
    }
}

/// 경로 이름을 칸으로 풀지 못했다.
#[derive(Debug, thiserror::Error)]
pub enum SttSlotsError {
    /// 풀리지 않는 이름(그 제공자가 설정에서 사라졌다).
    #[error("`stt.providers` 에 `{0}` 가 없다")]
    UnknownRoute(String),
    /// 원격 칸의 제공자를 만들지 못했다.
    #[error(transparent)]
    Remote(#[from] AssemblyError),
}

impl Assembly {
    /// 경로 이름(`SttSource::chain` 이 받는 문자열)을 칸으로 푼다. 이 기기 칸은 이름뿐이고 원격 칸은
    /// [`Assembly::remote_stt`] 로 만든다(미리 만든 것이 있으면 그것).
    pub fn stt_slots(&self, route: &str) -> Result<SttSlots, SttSlotsError> {
        let resolved = self
            .stt_route(route)
            .ok_or_else(|| SttSlotsError::UnknownRoute(route.to_owned()))?;
        let remote = resolved
            .remote()
            .map(|remote| self.remote_stt(remote))
            .transpose()?;
        Ok(SttSlots {
            mode: resolved.mode(),
            remote,
            local: resolved.local().map(str::to_owned),
        })
    }

    /// 이 발화의 STT 방식: 프로필 `stt.mode`, 없으면 기기 `stt.mode`(D-55).
    pub fn stt_mode(&self, profile: Option<&talkloft_config::Profile>) -> SttMode {
        profile
            .and_then(|p| p.stt.mode)
            .unwrap_or(self.config().config.stt.mode)
    }

    /// 이 발화의 원격 ID: 프로필 `stt.remote`, 없으면 기기 `stt.remote`(D-73 사용자 결정 3). 방식은 보지 않는다.
    pub fn stt_remote_id<'a>(
        &'a self,
        profile: Option<&'a talkloft_config::Profile>,
    ) -> Option<&'a str> {
        profile
            .and_then(|p| p.stt.remote.as_deref())
            .or(self.config().config.stt.remote.as_deref())
    }
}

#[cfg(test)]
mod tests;
