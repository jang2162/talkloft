//! MCP 서버(stdio): 플레이그라운드 서비스를 에이전트에 노출한다(playground.md 「MCP 서버」, D-17·D-56 C).
//!
//! - [`serve`]: 줄 단위 JSON-RPC 2.0. 네트워크 포트를 열지 않는다. 표준 출력에는 프로토콜 메시지만 쓴다(규칙 13).
//! - 도구 11개와 리소스 둘. 도구 실행은 [`Backend`] 로 받는다 — `talkloft` CLI 가 CLI 명령과 같은 함수로 구현해
//!   결과가 `--json` 과 같다.
//! - 쓰기 도구(`apply_prompt_change`·`rollback_prompt`)는 `confirm: true` 없이 거부한다. 쓰기 메서드가 받는
//!   [`Confirmed`] 는 이 크레이트만 만든다.
//! - `--redact`([`Options::redact`]): 결과의 본문을 길이로 바꾼다(허용 목록, `redact` 모듈).
//!
//! MCP SDK 를 쓰지 않는 이유는 playground.md 「MCP 서버」에 있다.

mod backend;
mod redact;
mod resources;
mod server;
mod tools;

#[cfg(test)]
mod tests;

pub use backend::{Backend, BackendError, BackendResult, Confirmed, ProposeRequest, StatsRequest};
pub use server::{Options, PRIVACY_NOTICE, PROTOCOL_VERSIONS, REDACTED_NOTICE, serve};
