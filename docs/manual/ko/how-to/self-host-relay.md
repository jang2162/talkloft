<!-- source: docs/manual/en/how-to/self-host-relay.md @ v0.1.0 -->
# 모델 릴레이 띄우기

Talkloft 모델 릴레이를 음성 인식·LLM 서버 옆에 띄워, 받아쓰기 하나를 한 번의 왕복으로 처리합니다. whisper 서버와 Ollama 같은 추론 서버를 이미 돌리는 사람을 위한 문서입니다.

릴레이는 모델을 돌리지 않고 GPU 도 필요 없습니다. 말한 조각마다의 압축 오디오와 그 받아쓰기의 설정을 받아, 자기 설정에 적힌 서버로 음성 인식·사전 치환·정리를 합니다. 릴레이에 닿지 못하면 Mac 이 그 받아쓰기를 평소처럼 단계별로 처리합니다.

> [!NOTE]
> 릴레이는 말한 내용을 평문으로 봅니다: 오디오, 받아쓴 글, 사전, 프로필 지시문, 맥락으로 쓴 선택 텍스트. 이것을 메모리에만 두고 디스크에 쓰지 않으며 로그에 남기지 않습니다. 믿을 수 있는 기계에서 돌리세요.

## 필요한 것

- Docker 와 Docker Compose 가 있는 기계. 추론 서버와 같은 기계나 같은 망이 좋습니다.
- 그 기계에 이 저장소를 클론한 것.
- Mac 이 릴레이에 닿는 길: Tailscale 같은 사설망, 또는 HTTPS 를 붙인 리버스 프록시.

## 1. 릴레이 설정 쓰기

```bash
cd apps/sync-server
cp ../relay/relay.example.yaml relay.yaml
```

`relay.yaml` 을 고칩니다. 음성 인식(`stt`)과 정리(`llm`) 서버를 적고, 위에서부터 시도합니다. 예시는 `192.168.0.10` 의 whisper 서버와 Ollama 서버를 가리킵니다.

- 내 서버는 사설망 IP 주소로 적습니다. `http://ollama:11434` 같은 이름 주소는 클라우드 주소로 봅니다.
- Anthropic, Deepgram, ElevenLabs 같은 클라우드 서비스는 그 항목에 `allow_cloud: true` 가 있어야 시작합니다.
- API 키는 참조로만 적습니다: `env:<VARIABLE>` 또는 `file:/run/secrets/<name>`. 평문 키는 거부합니다.

## 2. 릴레이 띄우기

릴레이는 동기화 서버와 같은 `compose.yaml` 의 `relay` 서비스입니다. `.env` 파일이 없으면 `.env.example` 을 `.env` 로 복사하세요. 그 파일의 `TALKLOFT_RELAY_PUBLIC_URL` 에 기기가 릴레이에 닿는 주소를 넣습니다. `relay.yaml` 을 다른 곳에 두면 그 경로를 `TALKLOFT_RELAY_CONFIG_FILE` 에 넣습니다. 그다음 릴레이를 띄웁니다.

```bash
docker compose --profile relay up -d --build
```

이 명령은 동기화 서버도 함께 띄웁니다. 릴레이만 띄우려면 끝에 서비스 이름을 붙이세요: `docker compose --profile relay up -d --build relay`.

릴레이는 `8790` 포트로 듣고, 예시는 `127.0.0.1` 에만 엽니다. 다른 기계에서 닿게 하려면 `.env` 의 `TALKLOFT_RELAY_BIND` 에 이 기계의 사설망 주소를 넣으세요. HTTPS 리버스 프록시를 앞에 둘 수도 있습니다. `relay.yaml` 을 고친 뒤에는 다시 시작하지 않고 다시 읽게 합니다.

```bash
docker compose kill -s HUP relay
```

## 3. 기기마다 토큰 만들기

```bash
docker compose exec relay talkloft-relay token create --name "my laptop"
```

명령은 `talkloft-relay:` 로 시작하는 연결 링크와 QR 코드를 한 번만 보입니다.

## 4. Mac 연결

1. Talkloft 설정 창에서 **릴레이** 를 엽니다.
2. **릴레이에 연결** 에 연결 링크를 붙여 넣고 **연결** 을 누릅니다.
3. **연결 확인** 을 누릅니다.
4. **통합 처리로 받아쓰기** 를 켭니다. 일부 앱에만 릴레이를 쓰려면 스위치를 끈 채, 그 프로필들의 **받아쓰기** 탭에서 **처리 방식** 을 **통합 처리** 로 정합니다.

릴레이가 일하는 동안 녹음 알약에 **릴레이에서 처리 중** 이 보입니다.

## 기기 해제

릴레이 서버에서 토큰을 보고 해제합니다.

```bash
docker compose exec relay talkloft-relay token list
docker compose exec relay talkloft-relay token revoke "my laptop"
```

그 기기가 동기화도 쓰면 **동기화** 화면의 **기기** 목록에서도 해제하세요.

## 다음 문서

- [내 서버로 설정 동기화하기](self-host-sync.md)
- [데이터가 가는 곳](../data-and-privacy.md)
