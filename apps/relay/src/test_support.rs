//! 다른 크레이트의 시험이 릴레이를 띄울 때 쓰는 가짜 토큰 표. cargo 기능 `test-support` 로만 열린다.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::auth::{AuthError, Caller, TokenAuth};

/// 토큰 → [`Caller`] 표.
#[derive(Default)]
pub struct StaticTokens {
    table: Mutex<HashMap<String, Caller>>,
}

impl StaticTokens {
    fn table(&self) -> MutexGuard<'_, HashMap<String, Caller>> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn insert(&self, token: &str, caller: Caller) {
        self.table().insert(token.to_owned(), caller);
    }

    pub fn remove(&self, token: &str) {
        self.table().remove(token);
    }

    /// 새 토큰을 그 기기의 것으로 넣고 돌려준다. 연결 URI 에 실을 수 있게 토큰 꼴(`is_token`)을 지킨다.
    pub fn issue(&self, account: &str, device: &str) -> String {
        let token = format!("test-token-{}", ulid::Ulid::generate());
        self.insert(
            &token,
            Caller {
                account: account.to_owned(),
                device: device.to_owned(),
            },
        );
        token
    }
}

impl TokenAuth for StaticTokens {
    fn authenticate(&self, token: &str, _now: i64) -> Result<Option<Caller>, AuthError> {
        Ok(self.table().get(token).cloned())
    }
}
