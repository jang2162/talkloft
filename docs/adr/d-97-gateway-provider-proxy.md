# D-97 릴레이 토큰을 키로 쓰는 제공자는 사설망 평문 주소에서 프록시를 거치지 않는다

- 상태: 확정 (2026-12-21). 사용자 결정: 게이트웨이 제공자도 고친다. 키가 릴레이 토큰(`keychain:relay-…`)이고 주소가 사설망 IP 면 프록시를 건너뛰고, 다른 LLM·STT 제공자는 그대로 둔다(아래 「사용자 결정」). 판정의 세부(이름으로 판정, 주소 조건)는 코디네이터 판단이다. [D-96](d-96-relay-proxy-bypass.md) 결정 4(「LLM·STT 제공자의 규칙은 그대로다」)와 「대가」 첫 줄(「게이트웨이 제공자는 여전히 프록시를 거친다」)을 보완한다.
- 설계: [제공자 인터페이스](../guides/design/providers.md) 「LLM 제공자」·「2단계에서 바뀌는 것」, [모델 릴레이와 통합 처리](../guides/design/relay.md) 「`RelayPipeline`(`talkloft-llm`)」.

데스크톱의 **릴레이 주소 쓰기** 단추는 `openai_compatible` STT·LLM 제공자를 만든다. 주소는 `<릴레이 주소>/v1`, 키 참조는 `keychain:relay-<id>` 다([D-74](d-74-model-relay-and-integrated-pipeline.md) 「게이트웨이로 쓰기」). D-96 은 릴레이 요청(`RelayPipeline`, `relay_info`)만 평문 주소에서 프록시를 빼고, 이 제공자는 다른 제공자처럼 루프백만 뺐다. 그래서 사설망 `http` 릴레이(예: `http://100.64.0.1:8787`)를 게이트웨이로 쓰면, 요청마다 릴레이 토큰과 오디오·용어·받아쓴 글·프롬프트가 환경 변수 프록시(`HTTP_PROXY`·`ALL_PROXY`)나 macOS 웹 프록시(HTTP)를 평문으로 지났다.

[D-91](d-91-unified-server-admin-console.md) 「6. 앱의 연결」로 릴레이 토큰은 동기화 기기 토큰의 사본일 수 있다. D-96 이 릴레이를 고친 근거(「릴레이 쪽 평문 노출이 동기화 쪽을 고친 효과를 지운다」)가 이 길에도 그대로 맞는다. D-96 이 LLM·STT 를 바꾸지 않은 까닭은 「회사망에서 프록시를 거쳐야 닿는 내부 `http` 서버」인데, 게이트웨이의 상대는 사설망 릴레이라 그 까닭이 덜 맞는다. 게이트웨이는 기본 흐름에 없고 사람이 단추로 고르지만, 통합 처리가 실패해 단계별로 폴백한 발화도 체인에 게이트웨이 제공자가 있으면 이 길을 탄다.

## 결정

1. **키가 릴레이 토큰인 `openai_compatible` STT·LLM 제공자는, 주소가 루프백이거나 스킴이 `http` 이고 호스트가 루프백·사설망 IP 면 프록시를 쓰지 않는다.** 환경 변수 프록시와 macOS 시스템 프록시를 함께 끈다(`ClientBuilder::no_proxy`). LLM 은 정리 요청의 클라이언트와 준비 운전(D-54)의 클라이언트가, STT 는 발화의 전사 요청과 설정 화면의 원격 STT 연결 확인(**Test connection**, host `SttCheckRequest`)이 같은 규칙을 따른다. 그 밖(`https` 원격, 공개망 `http`, 이름 호스트의 `http`)은 지금처럼 프록시를 따른다.
2. **릴레이 토큰은 키 참조의 이름으로 판정한다.** 참조가 `keychain:<이름>` 이고 이름이 릴레이 토큰 이름의 접두어(config `RELAY_SECRET_PREFIX`, `relay-`)로 시작하면 릴레이 토큰이다. 견줄 때 대소문자를 가리지 않는다. 보안 저장소가 이름의 대소문자를 가리지 않을 수 있어서다([D-94](d-94-reserved-secret-names.md) 결정 5). 판정은 host 의 `binding::is_token_name` 이고, D-93 이 `relay-<id>` 로 연결 기록을 찾는 규칙과 같다. `env:` 참조는 이름과 상관없이 릴레이 토큰으로 보지 않는다. 화면은 릴레이 토큰을 `keychain:` 으로만 만들고, 설정 검증도 릴레이 토큰을 `keychain:` 으로만 받는다.
3. **주소의 사설망 판정은 릴레이 주소 검사와 같은 정의를 쓴다.** `talkloft-llm` 의 `http::provider_skips_proxy` 가 스킴 `http` 인 주소를 config `relay_url_problem` 에 넘겨 문제가 없을 때만 뺀다. 받는 범위는 `localhost`, `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, Tailscale `100.64.0.0/10`, `::1`, `fc00::/7` 이다. D-96 처럼 「`http` 전부」로 하지 않는다. 제공자 `base_url` 은 `relay_url_problem` 으로 검증하지 않아(설정 검증은 `openai_compatible` 에 `base_url` 이 있는지만 본다), 사람이 게이트웨이 주소를 고치거나 YAML 로 넣으면 키는 릴레이 토큰인 채 주소만 공개망 `http` 가 될 수 있다.
4. **배선:** host 의 `build_llm_provider`·`build_remote_stt` 와 원격 STT 연결 확인(`SttCheckRequest`)이 같은 판정(`assembly::is_relay_token`)으로 정한 값을 `talkloft-llm` 의 `provider_from_config_with_relay_token`·`remote_stt_from_config_with_relay_token`·`check_connection_with_relay_token` 에 넘긴다. 연결 확인도 발화 때와 같은 생성 경로(`OpenAiCompatibleStt::from_config_with_relay_token`)로 제공자를 만들어 규칙이 두 군데서 따로 계산되지 않는다. 사람이 누르는 LLM 쪽 확인은 게이트웨이 키를 싣지 않는다: 정리 서버의 모델 목록(`list_models`)은 키 없이 보내고, 데스크톱의 키 확인(`check_llm`)은 `anthropic` 제공자에만 쓴다. `provider_from_config`·`remote_stt_from_config` 와 제공자 생성자(`OpenAiCompatibleLlm::new`, `OpenAiCompatibleStt::new`)는 그대로이고 릴레이 토큰이 아닌 것으로 만든다. 크레이트 의존 방향은 바뀌지 않는다(`talkloft-llm` 은 이미 `talkloft-config` 에 기댄다).
5. **다른 키를 쓰는 제공자는 바꾸지 않는다.** 직접 넣은 API 키(`keychain:openai` 등)나 `env:` 참조를 쓰는 제공자는 D-96 결정 4 그대로 루프백만 프록시를 뺀다. `anthropic`·`deepgram`·`elevenlabs` 제공자도 키 이름과 상관없이 그대로다. 릴레이 게이트웨이는 OpenAI 형식만 받으므로 그런 제공자는 게이트웨이가 아니다.
6. **「이 기기 밖으로 나가는가」 표시는 바꾸지 않는다.** `text_leaves_device`·`audio_leaves_device` 는 지금처럼 루프백일 때만 거짓이다. 사설망 릴레이로 가는 요청은 프록시를 거치지 않아도 이 기기 밖으로 나간다.

## 사용자 결정

- 게이트웨이 제공자도 고친다. 키가 릴레이 토큰이고 주소가 사설망 IP 면 프록시를 건너뛴다. 다른 LLM·STT 제공자는 그대로다. 고르지 않은 것: 알려진 한계로 둠.

## 검토한 대안

| 대안 | 고르지 않은 까닭 |
| --- | --- |
| D-93 의 연결 기록(`relay_origin.<id>`)으로 판정 | 기록이 없는 토큰을 놓친다. 연결 기록은 0.2.0 에 없어, 0.2.0 이하에서 연결한 토큰은 모두 기록이 없다. 기록이 있으면 「보낼 주소의 origin 이 연결할 때 `relay_url_problem` 을 지난 origin 과 같다」는 강한 보장이 따르지만, 그 보장은 결정 3 의 주소 판정이 이미 준다. `Secrets::resolve` 가 값만 돌려주므로 공개 API 도 하나 더해야 한다 |
| D-96 처럼 `http` 면 전부 뺌 | 제공자 `base_url` 은 사설망으로 제한되지 않는다(결정 3). 키가 릴레이 토큰인 제공자가 공개망 `http` 를 가리키면, 프록시를 빼도 평문은 공개망으로 가고 회사망에서는 끊긴다 |
| 알려진 한계로 둠 | 기기 토큰 하나가 동기화와 릴레이를 함께 여는 지금, 게이트웨이 쪽 평문 노출이 동기화·릴레이를 고친 효과를 지운다 |

## 대가

- **사람이 다른 키를 `relay-…` 로 이름 지었으면 그 제공자도 이 규칙을 따른다.** 이 이름은 예약어가 아니다(D-94 는 `relay_origin.` 만 막는다). 그런 제공자가 사설망 `http` 서버를 가리키면 프록시를 거치지 않는다. 그 서버에 프록시를 거쳐야만 닿는 망이면 끊긴다. 키 이름을 바꾸면 지금처럼 프록시를 따른다.
- **사설망 `http` 게이트웨이에 프록시를 거쳐야만 닿는 망에서는 게이트웨이가 끊긴다.** D-96 의 릴레이와 같다. 그런 망이면 릴레이를 `https` 주소로 연다.
- 프록시 판정이 세 곳에 있다: 동기화(`talkloft-sync`), 릴레이(`http::relay_skips_proxy`), 제공자(`http::provider_skips_proxy`). 셋의 주소 조건이 조금씩 다르다. 제공자만 사설망을 다시 본다.

## 완료 조건

- 키 이름(`relay-home`, `relay-`, `RELAY-x`, `openai`, `env:relay-home`, 키 없음)과 주소(사설망·루프백 `http`, 루프백 `https`, 이름의 `http`, 사설망 IP·이름의 `https`)의 조합마다 판정이 맞다(`crates/host/src/assembly.rs` 의 단위 시험).
- 프록시 환경 변수를 가짜 프록시로 둔 프로세스에서, 조립(`Assembly`)으로 만든 릴레이 토큰 게이트웨이 STT(전사 요청과 연결 확인)·LLM(정리 요청과 준비 운전)은 이 기계의 사설망 IPv4 에서 듣는 가짜 게이트웨이에 직접 닿고 가짜 프록시는 아무것도 받지 않는다. 같은 주소라도 직접 넣은 키를 쓰는 제공자는 가짜 프록시로 가고, 원격 `https` 게이트웨이는 가짜 프록시에 `CONNECT` 로 닿는다(`crates/host/tests/gateway_proxy.rs`). 이 기계에 사설망 IPv4 가 없으면, 환경 변수 `CI` 가 있을 때(GitHub 러너는 `CI=true`)는 그 까닭으로 실패한다. `CI` 가 없으면 직접 연결 부분만 건너뛰고 표준 오류에 한 줄을 남긴다. 시험 도구가 통과한 시험의 출력을 가리므로 그 줄은 `cargo test -p talkloft-host --test gateway_proxy -- --nocapture` 로 돌릴 때만 보인다.
