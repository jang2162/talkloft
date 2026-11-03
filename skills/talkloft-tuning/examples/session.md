# 흐름 예시: 「~거든요」가 「~입니다」로 바뀐다

사용자: "요즘 받아쓰기하면 말투가 딱딱하게 바뀌어."

1. 프라이버시를 알린다: 트레이스를 읽으면 받아쓴 내용이 이 에이전트의 모델 제공자에게 간다. 사용자가 괜찮다고 하면 진행한다.
2. 찾기: `talkloft traces list --tone-changed --since 3d --json` → `tone_shift: "haeyo→hapsyo"` 인 발화 셋.
3. 확인: `talkloft traces diff <id> --json` → STT 원문과 치환 후는 「고쳤거든요」, 최종은 「고쳤습니다」. STT·사전 단계는 그대로이고 LLM 단계에서 바뀌었다고 설명한다.
4. 원인 층: `talkloft prompt show --layers --json` → 프로필 `messenger` 의 스타일이 `polished`(문장 다듬기 규칙)다. 사용자 공통 지침은 비어 있다.
5. 실험: 공통 지침에 어미를 지키라는 한 줄을 더한 변형(`examples/variant-keep-endings.yaml`)과 지금 설정을 문제 발화 셋 + 최근 정상 발화 다섯에 돌린다. `talkloft compare --traces <id1>,<id2>,… --variant examples/variant-keep-endings.yaml --variant now.yaml --json` → 변형 쪽은 말투 변화 0, 원래와 다름은 문제 발화 셋뿐.
6. 제안: `talkloft prompt propose examples/patch-keep-endings.yaml --json` → 회귀 확인 경고 없음, 말투 등급 유지율 62% → 100%, 영어 용어 정확도 그대로. 제안 ID 와 바뀌는 몫(`prompt_rules`·`profiles`)을 사용자에게 보인다.
7. 사용자: "좋아, 그걸로 바꿔." → `talkloft prompt apply <제안 ID> --json`. 앱이 켜져 있으면 2초 안에 다음 발화부터 적용된다.
8. 안내: "며칠 뒤 `talkloft traces list --tone-changed --since 3d` 로 다시 보자. 이상하면 `talkloft prompt history` 의 변경 기록 ID 로 되돌릴 수 있다."

용어 오인식이었다면(예: 「쿠버네티스」가 그대로) 4~6 대신 `talkloft dict add --match 쿠버네티스 --to Kubernetes --json` 으로 사전 치환 제안을 만든다. 프롬프트로 고치지 않는다.
