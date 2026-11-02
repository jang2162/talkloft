//! 다른 STT 모델을 쓴 뒤 기본 모델로 되돌릴 때를 정한다(hotkeys-profiles.md 「프로필마다 다른 STT 모델을 쓸 때」):
//! 그 모델을 쓰는 녹음이 모두 끝나고 `stt.idle_unload_s` 동안 다시 쓰지 않으면 되돌린다.
//!
//! 「쓰는 중」은 [`Lease`] 로 센다. 녹음 하나가 STT 체인을 쥐는 동안 임대 하나를 쥔다. 마지막 임대가 끝나면 타이머를
//! 걸고, 그 사이 새 임대가 생겼다 끝났으면 그 타이머는 무시된다(세대 번호). 되돌리기 자체(지금 올라간 모델이 기본
//! 모델인지 보고 올리기)는 넘겨받은 `revert` 가 한다.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::runtime::Handle;

pub struct IdleRevert {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    runtime: Handle,
    /// 마지막 임대가 끝난 순간에 읽는다 — 설정을 다시 읽었으면 그 값을 쓴다.
    delay: Box<dyn Fn() -> Duration + Send + Sync>,
    revert: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    leases: usize,
    /// 임대가 생기거나 끝날 때마다 늘어난다. 타이머는 건 때의 값과 같을 때만 되돌린다.
    generation: u64,
}

/// STT 를 쓰는 녹음 하나. 버리면 쓰기가 끝난 것이다.
pub struct Lease(Arc<Inner>);

impl IdleRevert {
    /// 타이머는 `runtime` 에 띄운다(임대는 tokio 밖에서도 끝날 수 있다).
    pub fn new(
        runtime: Handle,
        delay: impl Fn() -> Duration + Send + Sync + 'static,
        revert: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State::default()),
                runtime,
                delay: Box::new(delay),
                revert: Box::new(revert),
            }),
        }
    }

    /// 녹음이 STT 를 쓰는 중인가(임대가 하나라도 있다). 기본 방식을 원격으로 바꿨을 때 바로 내려도 되는지 본다(D-55).
    pub fn in_use(&self) -> bool {
        self.inner.lock().leases > 0
    }

    pub fn lease(&self) -> Lease {
        let mut state = self.inner.lock();
        state.leases += 1;
        state.generation += 1;
        Lease(Arc::clone(&self.inner))
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let generation = {
            let mut state = self.0.lock();
            state.leases -= 1;
            state.generation += 1;
            if state.leases > 0 {
                return;
            }
            state.generation
        };
        // 마감은 지금 정한다. 작업이 처음 poll 될 때 재면 그만큼 밀린다. 런타임의 시계로 재려고 들어간다.
        let deadline = {
            let _entered = self.0.runtime.enter();
            tokio::time::Instant::now() + (self.0.delay)()
        };
        let inner = Arc::clone(&self.0);
        self.0.runtime.spawn(async move {
            tokio::time::sleep_until(deadline).await;
            // 그 사이 임대가 생겼으면(끝났든 아니든) 세대가 바뀌었다.
            let idle = inner.lock().generation == generation;
            if idle {
                (inner.revert)();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const IDLE: Duration = Duration::from_secs(120);

    fn idle_revert() -> (IdleRevert, Arc<AtomicUsize>) {
        let reverts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&reverts);
        let idle = IdleRevert::new(
            Handle::current(),
            || IDLE,
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
            },
        );
        (idle, reverts)
    }

    /// 멈춘 시계를 `by` 만큼 옮기고 그 사이 깬 타이머가 돌게 한다.
    async fn advance(by: Duration) {
        tokio::time::advance(by).await;
        tokio::task::yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn reverts_once_after_the_idle_time() {
        let (idle, reverts) = idle_revert();
        drop(idle.lease());

        advance(IDLE - Duration::from_secs(1)).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 0);
        advance(Duration::from_secs(1)).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
        advance(IDLE * 3).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
    }

    /// 녹음이 길어 타이머보다 오래 쓰는 중이면 되돌리지 않는다.
    #[tokio::test(start_paused = true)]
    async fn does_not_revert_while_a_recording_still_uses_the_model() {
        let (idle, reverts) = idle_revert();
        let long = idle.lease();
        drop(idle.lease());

        advance(IDLE * 2).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 0);

        drop(long);
        advance(IDLE).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
    }

    /// 다시 쓰면 기다리기를 처음부터 다시 한다. 앞 타이머가 깨도 되돌리지 않는다.
    #[tokio::test(start_paused = true)]
    async fn using_the_model_again_restarts_the_wait() {
        let (idle, reverts) = idle_revert();
        drop(idle.lease());
        advance(Duration::from_secs(60)).await;
        let again = idle.lease();
        advance(Duration::from_secs(10)).await;
        drop(again);

        // 첫 타이머가 끝나는 120초: 70초 전에 다시 썼으므로 되돌리지 않는다.
        advance(Duration::from_secs(50)).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 0);
        // 두 번째 쓰기가 끝난 70초부터 120초 뒤(190초).
        advance(Duration::from_secs(69)).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 0);
        advance(Duration::from_secs(1)).await;
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
    }

    /// 임대는 tokio 밖(단축키 스레드 등)에서 끝나도 된다.
    #[test]
    fn a_lease_can_end_outside_the_runtime() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let reverts = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&reverts);
        let idle = IdleRevert::new(
            runtime.handle().clone(),
            || Duration::ZERO,
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
            },
        );
        drop(idle.lease());
        runtime.block_on(advance(Duration::from_millis(1)));
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
    }
}
