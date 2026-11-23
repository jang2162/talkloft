# D-48 설정 화면의 「정리 방식(LLM)」 항목

- 상태: 확정 (2026-11-01). 사용자 결정(범위: 간단한 방식 고르기). [D-27](d-27-settings-store.md)의 「1단계 설정 화면은 기본 항목·사전·로그·진단, 나머지는 가져오기·내보내기」에 LLM 항목을 더한다. [D-47](d-47-feature-first-roadmap.md) 순서 1(앱에서 LLM 정리)의 화면 부분이다. [D-55](d-55-remote-stt-and-stt-chain.md)에서 보완(로컬 칸의 주소가 원격일 때: 「자체 서버」라 부르고, 메모리 경고는 루프백 주소일 때만, 루프백이 아니면 전송 표시). [D-68](d-68-desktop-ui-redesign.md)에서 보완(「정리 방식」 칸은 기본 설정의 「정리」 탭).
- 설계: [docs/guides/design/config.md](../guides/design/config.md) 「설정 화면: 정리 방식(LLM)」, [docs/guides/design/onboarding.md](../guides/design/onboarding.md) 「정리 방식(LLM)」

## 결정

- 설정 화면에 「정리 방식」 묶음을 둔다. 체인 편집기가 아니라 방식 네 가지 중 하나를 고르는 칸이다. 방식은 기기 설정 `llm.chain`의 값으로 정해진다.

    | 방식 | `llm.chain` |
    | --- | --- |
    | API 먼저, 실패하면 로컬 | `[anthropic-fast, local]` (앱 기본값) |
    | 로컬만 | `[local]` |
    | API만 | `[anthropic-fast]` |
    | LLM 없이 (사전 치환까지) | `[]` |

- 저장된 체인이 넷 중 어느 것과도 같지 않으면(가져오기로 넣은 체인) 「사용자 지정」으로 보이고, 방식을 고르기 전까지 그대로 둔다.
- 화면에서 고치는 제공자는 둘뿐이다. API는 `llm.providers.anthropic-fast`의 `model`, 로컬은 `llm.providers.local`의 `base_url`과 `model`이다. 다른 필드(`timeout_ms`·`effort`·`reasoning_effort`·다른 제공자)는 화면에 없고 가져오기로 고친다.
- 프로필이 자기 체인(`profiles.*.llm.chain`)을 가지면 그 프로필에는 이 칸이 적용되지 않는다. 화면은 그런 프로필 이름과 그 체인을 칸 아래에 보인다(기본 `ai_coding`은 `[local]`). 프로필의 체인을 고치는 화면은 순서 2(프로필 편집)다.

## 근거

- 사용자 결정(2026-11-01): 체인 편집기 대신 간단한 방식 고르기.
- 기본 조합(D-06·D-07)과 사양(D-46)이 이 네 방식으로 대부분 나뉜다. 16GB 기기는 「API만」 또는 「LLM 없이」, 24GB 이상은 「API 먼저」나 「로컬만」.

## 대가

- 제공자를 더하거나(OpenAI 등) 순서·시간 제한을 바꾸려면 여전히 내보내 고친 뒤 가져와야 한다.
- 「LLM 없이」를 골라도 자기 체인을 가진 프로필은 정리를 계속한다. 화면이 그 프로필을 보여 주는 것으로 대신한다.
