<!-- source: docs/manual/en/how-to/self-host-server.md @ v0.5.1 -->
# 내 Talkloft 서버 띄우기

서버 하나를 띄워 모든 Mac 의 설정을 같게 유지하고, 원하면 받아쓰기를 내 추론 서버에서 처리합니다. Docker 컨테이너를 돌릴 수 있는 사람을 위한 문서입니다.

서버에는 역할이 둘 있고, 기본으로 둘 다 켜지며 주소는 하나입니다.

- **동기화** 는 프로필, 사전, 프롬프트 지침을 기기 사이에서 같게 유지합니다. 서버는 암호화한 데이터만 저장합니다.
- **릴레이** 는 받아쓰기의 오디오를 받아 음성 인식, 사전 치환, 정리를 내 추론 서버에서 한 번의 왕복으로 처리합니다. 모델을 돌리지 않고 GPU 도 필요 없습니다.

브라우저에서 쓰는 **관리자 콘솔** 은 선택이며 계정, 기기, 추론 서버를 관리합니다.

> [!WARNING]
> 이 서버를 운영하는 사람이 무엇을 볼 수 있는지 알아 두세요.
>
> - 「서버가 내용을 모른다」는 **동기화에만** 맞습니다. 릴레이는 오디오, 받아쓴 글, 사전, 프로필 지시문, 선택 텍스트를 평문으로 다룹니다. 메모리에만 두고 로그에 남기지 않습니다.
> - 운영자와 데이터 볼륨의 백업을 가진 사람은 서버에 저장한 **API 키를 읽을 수 있습니다**.
> - 관리자 콘솔에 들어온 사람은 추론 서버 주소를 바꾸는 방식 등으로 **앞으로의 받아쓰기를 빼낼 수 있습니다**.

옛 동기화 서버나 모델 릴레이를 돌리고 있다면, 이 서버를 띄우기 전에 [옛 서버 둘에서 옮기기](#옛-서버-둘에서-옮기기)를 먼저 보세요.

## 필요한 것

- Docker 와 Docker Compose 가 있는 기계. 홈 서버, NAS, 작은 VPS 등. 릴레이를 쓰면 추론 서버와 같은 기계나 같은 망이 좋습니다.
- 그 기계에 이 저장소를 [최신 릴리스](https://github.com/jang2162/talkloft/releases/latest)의 태그로 클론한 것. 이미지는 저장소에서 빌드합니다. 클론한 뒤 그 페이지에 보이는 태그로 `git checkout <태그>` 를 실행하세요. `-preview` 와 숫자로 끝나는 태그는 쓰지 마세요. 출시 전에 앱을 시험하려는 것입니다.
- Mac 이 서버에 닿는 길: Tailscale 같은 사설망, 또는 HTTPS 를 붙인 리버스 프록시. Talkloft 는 `http` 를 같은 컴퓨터와 사설망 IP 주소에만 받습니다.

이 문서의 명령은 모두 `apps/server` 에서 실행합니다.

## 서버 띄우기

1. 설정 파일을 만듭니다.

   ```bash
   cd apps/server
   cp .env.example .env
   ```

2. `.env` 를 고칩니다.

   | 변수 | 기본값 | 정하는 것 |
   | --- | --- | --- |
   | `PUBLIC_URL` | 빈 값 | 기기가 서버에 닿는 주소. 예: `https://talk.example.ts.net`. 앱은 리디렉션을 따라가지 않으므로, 다른 주소로 넘기지 않는 최종 주소를 넣습니다. |
   | `TALKLOFT_BIND` | `127.0.0.1` | `8787` 포트를 열 이 기계의 주소. 프록시 없이 다른 기계에서 닿게 하려면 사설망 주소를 넣습니다. |
   | `TALKLOFT_ROLES` | `sync,relay` | `sync`, `relay`, 또는 둘 다 |

   > [!IMPORTANT]
   > `PUBLIC_URL` 이 비어 있으면 서버는 **초대 링크, 연결 링크, QR 을 만들지 않습니다**. 명령은 코드나 토큰만 보이고, Mac 앱은 **링크로만** 릴레이에 붙습니다.

3. 서버를 띄우고 확인합니다.

   ```bash
   docker compose up -d --build
   docker compose exec server talkloft-server health
   ```

   두 번째 명령은 `ok` 를 출력합니다.

   모니터링 도구나 로드 밸런서에는 `8787` 포트의 `GET /health`(서버가 살아 있음)와 `GET /ready`(데이터베이스까지 쓸 수 있음)를 씁니다.

## 관리자 콘솔 켜고 로그인하기

콘솔은 **기본이 꺼짐** 입니다. 기기가 쓰는 포트와 다른 `8788` 포트로 듣습니다. 데이터를 옮기는 일을 뺀 나머지는 [명령](#명령)으로도 할 수 있습니다.

1. `.env` 에서 콘솔을 켭니다.

   ```text
   TALKLOFT_ADMIN_LISTEN=0.0.0.0:8788
   ```

2. 적용하고 관리자 키를 만듭니다.

   ```bash
   docker compose up -d
   docker compose exec server talkloft-server admin-key create
   ```

   키는 한 번만 보입니다. 명령을 다시 실행하면 키가 바뀌고 열려 있는 로그인이 모두 끝납니다.

3. 아래 방법 가운데 하나로 콘솔을 엽니다. `192.168.x.x` 같은 사설망 주소의 `http` 는 거절됩니다. Tailscale 주소(`100.64.0.0/10`)는 됩니다.

   | 어디서 | 할 일 |
   | --- | --- |
   | 서버 기계 | `http://127.0.0.1:8788` 을 엽니다. |
   | 다른 컴퓨터, SSH 로 | 그 컴퓨터에서 `ssh -L 8788:127.0.0.1:8788 <user>@<server>` 를 실행하고 `http://127.0.0.1:8788` 을 엽니다. |
   | Tailscale | 아래 두 변수를 넣고 `http://<TAILSCALE_IP>:8788` 을 엽니다. |
   | 서버 기계의 HTTPS 리버스 프록시 | 프록시가 `127.0.0.1:8788` 을 가리키게 하고, `TALKLOFT_ADMIN_PUBLIC_URL` 에 그 `https` 주소를 넣은 뒤 `docker compose up -d` 를 실행합니다. |

   Tailscale 이면 `.env` 에 서버의 Tailscale IP 로 아래를 더하고 `docker compose up -d` 를 실행합니다. `*.ts.net` 같은 이름은 `https` 로만 됩니다.

   ```text
   TALKLOFT_ADMIN_BIND=<TAILSCALE_IP>
   TALKLOFT_ADMIN_PUBLIC_URL=http://<TAILSCALE_IP>:8788
   ```

   `TALKLOFT_ADMIN_BIND` 를 Tailscale IP 로 바꾸면 `127.0.0.1:8788` 은 열리지 않으므로, 위의 두 방법은 쓸 수 없습니다.

4. **관리자 키** 에 키를 붙여 넣고 **로그인** 을 누릅니다.

로그인은 30분 동안 쓰지 않거나, 12시간이 지나거나, 서버가 다시 뜨면 끝납니다. **릴레이 설정을 고치는 중에 끝나면 저장하지 않은 편집은 사라집니다.**

> [!WARNING]
>
> - 관리자 키와 API 키를 브라우저에 비밀번호로 저장하지 마세요. 관리자 키는 믿을 수 있는 비밀번호 관리자에 두세요.
> - 로그인 쿠키는 **같은 호스트 이름의 다른 포트에도** 갑니다. 그 호스트에 믿지 못하는 서비스가 있으면 콘솔에 따로 호스트 이름을 주세요.

## 추론 서버와 키 넣기

추론 서버를 넣기 전까지 릴레이에는 아무 서버도 없습니다.

### 콘솔에서

1. **릴레이** 화면을 엽니다.
2. **음성 인식** 과 **정리** 에서 **추가** 를 누르고 **종류**, **주소**, **모델** 을 채웁니다. 서버가 요구하면 **API 키** 도 넣습니다. 위에서부터 시도합니다.
3. **테스트** 를 누르고 **저장** 을 누릅니다. 저장하기 전에는 아무것도 적용되지 않습니다.

- **주소나 종류를 바꾸면 API 키를 다시 넣어야 합니다.**
- **이전 설정 복원** 은 **직전 판 하나** 만 되돌립니다.
- 콘솔에서 저장하면 `relay.yaml` 의 주석은 사라집니다.

### 파일로

```bash
cp relay.example.yaml relay.yaml
chmod 644 relay.yaml
```

`relay.yaml` 을 고친 뒤 서버에 넣고, 검사하고, 다시 읽게 합니다.

> [!WARNING]
> 복사하면 콘솔에서 저장한 설정을 덮어쓰며, 그 설정의 직전 판은 남지 않습니다.

```bash
docker compose cp relay.yaml server:/data/relay/relay.yaml
docker compose exec server talkloft-server config check
docker compose kill -s HUP server
```

복사본은 파일의 권한을 그대로 가지므로 누구나 읽을 수 있어야 합니다(`0644`). API 키는 참조로만 적습니다: `env:<VARIABLE>` 또는 `file:/run/secrets/<name>`. `env:` 키는 값을 `.env` 에 두고, `compose.override.yaml` 에서는 이름만 컨테이너에 넘깁니다.

```yaml
services:
  server:
    environment:
      ANTHROPIC_API_KEY: ${ANTHROPIC_API_KEY}
```

그 파일에 키를 직접 적지 마세요. `file:` 시크릿의 호스트 파일은 저장소 밖에 두세요.

콘솔에서 넣은 키는 데이터 볼륨의 파일입니다. `relay.yaml` 은 그 파일을 전체 경로로 가리키므로, **데이터 폴더의 경로가 바뀌면 그 `file:` 참조를 고치세요**.

### 사설망 주소와 클라우드 주소

- 내 서버는 `http://192.168.0.10:8080/v1` 처럼 **사설망 IP 주소** 로 적으세요.
- `http://ollama:11434` 나 `*.ts.net` 같은 이름 주소는 **클라우드** 주소로 봅니다. 확인(파일에서는 `allow_cloud: true`)이 필요하고, **상태 확인을 받지 못합니다**. 서버가 꺼져 있어도 받아쓰기가 그 서버를 시도하며 기다립니다.
- Anthropic, Deepgram, ElevenLabs 같은 클라우드 서비스도 확인이 필요합니다.

## 초대를 만들고 Mac 연결하기

1. 초대 링크를 만듭니다. 콘솔의 **계정** 화면에서 **초대 만들기** 를 누르거나, 아래를 실행합니다.

   ```bash
   docker compose exec server talkloft-server invite create --name "me"
   ```

   링크는 한 번만 보이고, 한 번만 쓰이며, 7일 뒤 만료됩니다. **릴레이 허용** 을 끄거나 `--no-relay` 를 붙이지 않으면 그 계정은 릴레이를 쓸 수 있습니다.

2. Talkloft 에서 **동기화** 를 엽니다. **서버에 연결** 에 초대 링크를 붙여 넣고 **연결** 을 누릅니다.
3. **동기화할 항목** 을 고릅니다. 프로필, 사전, 프롬프트 지침은 기본으로 켜져 있고, 받아쓰기 기록은 기본으로 꺼져 있습니다. 릴레이도 쓰려면 **이 서버의 릴레이도 사용** 을 켜고 무엇을 보내는지 읽으세요. 이 칸은 서버에 추론 서버가 하나 이상 있고 그 계정의 릴레이가 켜져 있을 때 보입니다. 없으면 [나중에 릴레이 쓰기](#나중에-릴레이-쓰기)를 보세요. **다음** 을 누릅니다.
4. **복구 암호문구** 를 정합니다. 건너뛰고 모든 기기를 잃으면, 서버의 데이터는 누구도 열 수 없습니다.
5. **첫 동기화 시작** 을 누릅니다.

### 다른 Mac 연결

1. 이미 연결된 Mac 에서 **동기화** 를 열고 **새 기기 연결** 의 **연결 코드 만들기** 를 누릅니다.
2. 새 Mac 에서 **동기화** 를 열고, **서버에 연결** 에 연결 코드를 붙여 넣은 뒤 **연결** 을 누릅니다. 연결 코드는 한 번만 쓰이고 10분 뒤 만료됩니다.
3. 새 Mac 에 이미 프로필이나 사전이 있으면, 서버 값과 합칠지 서버 값으로 바꿀지 고릅니다.

> [!WARNING]
> 연결 코드에는 동기화 키가 들어 있습니다. 남에게 보이지 마세요.

### 나중에 릴레이 쓰기

기기 토큰 하나로 동기화와 릴레이를 모두 씁니다. 연결한 Mac 에서 **릴레이** 를 열고 **동기화 서버의 릴레이 사용** 을 누른 뒤 **사용** 을 누릅니다.

그다음 **연결 확인** 을 누르고 **통합 처리 사용** 을 켭니다. 일부 앱에만 릴레이를 쓰려면 스위치를 끈 채, 그 프로필들의 **받아쓰기** 탭에서 **처리 방식** 을 **통합 처리** 로 정합니다. 릴레이가 일하는 동안 녹음 알약에 **릴레이에서 처리 중** 이 보입니다. 릴레이에 닿지 못하면 Mac 이 그 받아쓰기를 단계별로 처리합니다.

Talkloft 0.2.0 이하에는 이 단추가 없습니다. 그 앱은 [링크로](#기기에-릴레이만-주기) 릴레이에 연결합니다.

## 기기에 릴레이만 주기

동기화하지 않는 기기나 Talkloft 0.2.0 이하에 씁니다. `PUBLIC_URL` 이 있어야 합니다.

1. 콘솔의 **계정** 화면에서 계정의 **릴레이 기기 만들기** 를 누릅니다. 계정이 없으면 **계정 만들기** 를 먼저 누릅니다. 또는 아래를 실행합니다.

   ```bash
   docker compose exec server talkloft-server account create --name "relay only"
   docker compose exec server talkloft-server device create --account <ACCOUNT_ID> --name "my laptop"
   ```

   연결 링크는 `talkloft-relay:` 로 시작하고 한 번만 보입니다. 그 계정의 릴레이가 켜져 있어야 합니다.

2. Talkloft 에서 **릴레이** 를 엽니다. **릴레이에 연결** 에 링크를 붙여 넣고 **연결** 을 누릅니다.

## 사용량 보고 한도 정하기

콘솔의 **계정** 화면에서 계정과 기기마다 이번 달의 음성과 정리 토큰, 계정의 동기화 저장량을 봅니다. **릴레이** 화면에서는 추론 서버마다 부른 횟수를 실패까지 봅니다. 달은 UTC 로 나눕니다. 「추정 포함」은 추론 서버가 토큰 수를 알리지 않아 어림한 값이 섞였다는 뜻입니다.

정하기 전에는 한도가 없습니다.

1. 계정의 **한도 설정** 을 누릅니다.
2. 제한할 것만 채웁니다. 비워 두면 제한이 없고, `0` 이면 사용할 수 없습니다.
3. **저장** 을 누릅니다. 서버는 다음 요청부터 새 한도를 따릅니다.

이미 쓴 양보다 낮은 값을 넣으면 무엇이 멈추는지 창에서 알려 줍니다. 이미 시작한 받아쓰기는 끝까지 처리하고, 저장된 데이터는 지우지 않습니다.

> [!WARNING]
> 한도를 걸기 전에 그 계정의 모든 기기에서 Talkloft 를 업데이트하세요. Talkloft 0.4.0 이하의 앱은 한도를 넘었다고 알리지 않습니다. 그 받아쓰기를 기기에서 처리하고, 음성 인식이 원격만이면 실패합니다.

[명령](#명령) `usage` 와 `account limit` 으로도 같은 일을 할 수 있습니다.

## 서버 주소가 바뀔 때

앱은 릴레이 토큰을 받은 서버에만 보냅니다. **서버 주소가 바뀌면 릴레이에 다시 연결하세요.** IP 주소를 이름으로 바꾸거나 `http` 를 `https` 로 바꾸는 것처럼 같은 기계라도 그렇습니다.

Talkloft 가 **이 주소는 토큰을 받은 서버가 아닙니다. 릴레이에 다시 연결하세요.** 라고 알리면:

- 링크로 연결했으면: 새 링크를 만들어 **릴레이** 화면의 **다른 링크로 다시 연결** 에 붙여 넣습니다.
- 동기화 서버의 릴레이면: **릴레이** 화면에서 **동기화 서버의 릴레이 사용** 을 누릅니다. 이 단추는 릴레이를 **동기화가 연결한 주소** 로 잇습니다. 쓰는 릴레이가 그 주소로 동기화의 토큰을 보낼 수 없으면 보입니다. 주소가 다르거나 토큰을 읽지 못할 때 모두 그렇습니다. 동기화 서버의 주소 자체가 바뀌었으면 먼저 [동기화를 다시 연결](#동기화를-새-주소로-옮기기)하세요.

알아 둘 것:

- 다시 연결하면 **릴레이 토큰을 키로 쓰면서 새 서버를 가리키지 않는 제공자는 모두 키 연결이 지워집니다**. 일부러 옮겼든, 게이트웨이 제공자의 주소를 고치지 않았든 같습니다. 키를 다시 정하세요.
- `relay-home` 처럼 **릴레이 토큰이 든 줄에 새 API 키를 넣지 마세요.** 토큰이 덮여 릴레이를 못 쓰게 됩니다.
- `talkloft-sync-` 나 `relay_origin.` 으로 시작하는 이름은 앱이 씁니다. API 키 이름으로 쓸 수 없습니다.

### 동기화를 새 주소로 옮기기

동기화는 연결할 때의 주소를 계속 쓰며, 앱에서 그 주소를 고칠 수 없습니다. 되도록 그 주소가 계속 통하게 두세요. 바꾸려면 Mac 마다 다시 연결합니다.

1. `PUBLIC_URL` 에 새 주소를 넣고 `docker compose up -d` 를 실행합니다.
2. Mac 하나에서 복구 암호문구를 확실히 알고 있는지 확인합니다. 확실하지 않으면 **동기화** 화면의 **복구 암호문구 변경** 에서 새로 정합니다.
3. 그 Mac 의 **동기화** 화면에서 **연결 해제** 를 누릅니다. 같은 기기 토큰을 쓰는 릴레이도 함께 끊깁니다.
4. 같은 계정의 [복구 초대](#모든-기기를-잃었을-때)를 만들어 그 Mac 에서 씁니다. 값을 어떻게 합칠지 물으면 **병합** 을 고릅니다.
5. 다른 Mac 은 저마다 **연결 해제** 를 누른 뒤, 첫 Mac 의 [연결 코드로 연결](#다른-mac-연결)합니다. **병합** 을 고르세요. **서버 값으로 덮어쓰기** 를 고르면 그 Mac 이 올리지 못한 편집이 지금 값에서 빠집니다.
6. [릴레이를 다시 씁니다](#나중에-릴레이-쓰기).

**새** 초대를 쓰면 빈 새 계정이 생기므로 복구 초대를 쓰세요.

옛 주소가 이미 죽었고 암호문구**도** 모르면, 새 계정으로 다시 시작합니다.

1. `PUBLIC_URL` 에 새 주소를 넣고 `docker compose up -d` 를 실행한 뒤 [새 초대를 만듭니다](#초대를-만들고-mac-연결하기).
2. Mac 하나에서 **연결 해제** 를 누르고, 그 초대로 연결한 뒤 복구 암호문구를 정합니다.
3. 다른 Mac 은 저마다 **연결 해제** 를 누른 뒤 [연결 코드로 연결](#다른-mac-연결)하고 **병합** 을 고릅니다.

Mac 마다 자기 값이 남아 있으므로 그 값들이 합쳐집니다. 서버에만 있고 어느 Mac 에도 없는 것과 **삭제한 기록**은 **잃습니다**. 지웠던 것이 아직 갖고 있던 Mac 에서 되살아날 수 있습니다. 옛 계정은 지울 때까지 서버에 남습니다.

## 기기를 잃었을 때

1. 그 기기를 해제합니다. 앱의 **동기화** > **기기** > **기기 목록 불러오기** > **해제**, 콘솔 **계정** 화면의 **해제**, 또는 아래를 씁니다.

   ```bash
   docker compose exec server talkloft-server device list
   docker compose exec server talkloft-server device revoke <ACCOUNT_ID> <DEVICE_ID>
   ```

   해제하면 그 기기 토큰의 동기화와 릴레이가 함께 끊깁니다. 따로 링크로 연결한 릴레이는 다른 기기이므로 그것도 해제하세요.

2. 잃은 기기는 동기화 키를 아직 압니다. **동기화** 화면의 **동기화 키 변경** 에서 키를 바꾸고 다른 기기를 다시 연결하세요.

### 모든 기기를 잃었을 때

처음 연결할 때 정한 복구 암호문구가 필요합니다.

1. 콘솔에서 그 계정의 **복구 초대** 를 누르거나, 계정 ID 를 찾아 아래를 실행합니다.

   ```bash
   docker compose exec server talkloft-server account list
   docker compose exec server talkloft-server invite create --recover <ACCOUNT_ID>
   ```

2. 새 Mac 에서 **동기화** 를 엽니다. **모든 기기를 잃었을 때 복구** 에 **복구 초대 링크** 를 붙여 넣고 **복구 암호문구** 를 넣은 뒤 **복구** 를 누릅니다.

## 옛 서버 둘에서 옮기기

0.2.0 이하의 동기화 서버(`sync-server`, `8787` 포트)와 모델 릴레이(`relay`, `8790` 포트)는 이 서버 하나가 됐습니다. 옛 주소가 계속 통하면 기기는 다시 연결하지 않습니다.

> [!WARNING]
>
> - **옛 서버를 먼저 멈추세요.** 명령은 도는 서버를 거절하지만 알아채지 못하는 환경이 있고, 그때는 복사한 뒤의 변경이 빠집니다.
> - **새 서버를 쓴 뒤에는 옛 서버로 돌아가지 마세요.** 기기가 변경을 놓칩니다.
> - 옛 컨테이너를 멈출 때 **`-v` 를 붙이지 마세요.** 옮길 데이터가 지워집니다.

1. 클론을 새로 받고 `apps/server` 에 새 설정 파일을 만듭니다([서버 띄우기](#서버-띄우기)의 1·2단계). 아직 서버를 띄우지 마세요. 옛 설정은 이렇게 바뀝니다.

   | 0.2.0 의 `.env` | 지금 |
   | --- | --- |
   | `TALKLOFT_SYNC_PUBLIC_URL`, `TALKLOFT_RELAY_PUBLIC_URL` | `PUBLIC_URL`(주소 하나. 동기화 주소를 쓰고, 릴레이만 돌렸으면 릴레이 주소를 씁니다) |
   | `TALKLOFT_SYNC_BIND`, `TALKLOFT_RELAY_BIND` | `TALKLOFT_BIND` |
   | `TALKLOFT_RELAY_CONFIG_FILE` | 없음. `relay.yaml` 은 데이터 볼륨에 있습니다. 옛 파일을 옮기기 명령(3단계)에 붙이고, `--relay-config` 에는 컨테이너 안의 경로를 줍니다. |

   `relay.yaml` 이 `env:` 나 `file:` 키를 쓰면, 같은 변수와 파일을 `compose.override.yaml` 로 새 컨테이너에도 주세요. 값은 `.env` 에 둡니다.

2. 옛 컨테이너를 멈추고 지웁니다. `sync-server` 는 옛 Compose 프로젝트 이름입니다. 내 이름은 `docker compose ls -a` 로 봅니다.

   ```bash
   docker compose -p sync-server down --remove-orphans
   ```

3. 옛 볼륨 이름을 확인하고 데이터를 옮깁니다. 기본 이름은 `sync-server_sync-data` 와 `sync-server_relay-data` 입니다.

   ```bash
   docker volume ls
   docker compose run --rm --build \
     -v sync-server_sync-data:/old/sync:ro \
     -v sync-server_relay-data:/old/relay:ro \
     -v "$PWD/../sync-server/relay.yaml":/old/relay.yaml:ro \
     server import-legacy --sync-data /old/sync --relay-data /old/relay --relay-config /old/relay.yaml
   ```

   - `TALKLOFT_RELAY_CONFIG_FILE` 을 두었다면 그 파일을 대신 붙입니다.
   - 두 서버 가운데 하나만 돌렸다면 다른 쪽의 줄과 옵션을 뺍니다.
   - 명령은 계정 수와 릴레이 기기 수, 읽지 못한 API 키를 출력합니다.

4. 새 서버를 띄웁니다.

   ```bash
   docker compose up -d
   ```

5. 필요한 계정의 릴레이를 켭니다. **옮긴 동기화 계정은 릴레이가 꺼져 있습니다**. 옮기기 전에 만든 초대로 생기는 계정도 그렇습니다. 콘솔에서 **릴레이 켜기** 를 누르거나 아래를 실행합니다.

   ```bash
   docker compose exec server talkloft-server account list
   docker compose exec server talkloft-server account relay <ACCOUNT_ID> on
   ```

   옛 릴레이 토큰은 새 계정 `가져온 릴레이 기기` 로 옮겨지며, 이 계정은 릴레이가 켜져 있습니다.

6. 옛 주소 둘이 계속 통하게 합니다. 앱이 그 주소를 저장하고 있습니다.

   - 리버스 프록시를 쓰면 둘 다 `8787` 포트로 잇습니다. 예를 들어 Caddy 는 이렇습니다.

     ```text
     sync.example.com, relay.example.com {
         reverse_proxy 127.0.0.1:8787
     }
     ```

   - 기기가 포트에 직접 붙는다면 `compose.override.yaml` 에 옛 릴레이 포트를 더하고 `docker compose up -d` 를 실행합니다.

     ```yaml
     services:
       server:
         ports:
           - "<PRIVATE_IP>:8790:8787"
     ```

     그 파일이 이미 있으면 덮어쓰지 말고 이 줄들을 합치세요.

Talkloft 0.2.0 이하도 새 서버와 계속 동작합니다. 앱과 서버 사이의 프로토콜은 바뀌지 않았습니다.

옛 릴레이 명령은 이렇게 바뀌었습니다: `token create` 는 `device create`, `token list` 는 `device list`, `token revoke` 는 `device revoke`.

### 옮기기가 실패하면

- **`the old server is still running`**: 옛 컨테이너를 멈추고 다시 실행합니다.
- **새 데이터 폴더가 이미 쓰이고 있다며 거절**: 앞선 `import-legacy` 가 성공했거나 어떤 기기든 이 서버를 쓴 적이 있으면 **아무것도 하지 마세요**. 데이터는 이미 옮겨져 있습니다. 옛 볼륨에서 다시 옮기면 서버가 되돌아가, 기기는 변경을 놓치고 해제한 기기가 되살아납니다.

  옮기기를 한 번도 마친 적이 없고 어떤 기기도 이 서버를 쓰지 않았을 때만(옮기기 전에 새 서버를 띄운 경우) `docker compose down` 뒤 `docker volume rm server_data` 를 실행하고 다시 옮깁니다. 콘솔에서 넣은 API 키, `relay.yaml`, 관리자 키, 초대도 함께 지워집니다. 이름은 `docker volume ls` 로 확인하고, `sync-server_` 볼륨은 지우지 마세요.
- **서버가 뜨지 않고 `docker compose logs server` 에 `did not finish or is still running` 이 보임**: 앞선 옮기기가 중간에 멈췄습니다. 볼륨을 비우지 마세요. 다른 옮기기가 돌고 있지 않은지 확인합니다. 먼저 서버를 멈추세요. 서버가 계속 다시 뜨고 있어, 남은 것이 지워지면 빈 `server.db` 를 만들고 옮기기가 거절됩니다.

  ```bash
  docker compose stop
  ```

  남은 폴더를 지운 뒤 다시 옮깁니다.

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm -rf /data/.migrate-*'
  ```

  그 뒤 옮기기가 ``already has `relay/relay.yaml` `` 라고 하면, 멈춘 옮기기가 그 파일까지 놓은 것입니다. 그 파일만 지우고 다시 옮깁니다.

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm /data/relay/relay.yaml'
  ```

  옮기기가 성공하면 `docker compose up -d` 를 실행합니다.

  치우는 사이에 서버가 다시 떠서 옮기기가 ``already has `server.db` `` 라고 하면, **이 서버에 기기나 계정을 한 번도 만든 적이 없을 때만** 빈 DB 를 지워도 됩니다. 서버를 멈춘 채 확인합니다.

  ```bash
  docker compose stop
  docker compose run --rm --no-deps server account list
  ```

  계정이 하나라도 보이면 **아무것도 지우지 마세요**. 하나도 없으면 DB 를 지우고 다시 옮깁니다.

  ```bash
  docker compose run --rm --no-deps --entrypoint sh server -c 'rm -f /data/server.db /data/server.db-wal /data/server.db-shm'
  ```

## 서버 백업하기

서버를 멈추고 데이터 폴더를 복사한 뒤 다시 띄웁니다.

```bash
docker compose stop
docker compose cp server:/data "$HOME/talkloft-backup"
docker compose start
```

그 폴더는 아직 없어야 합니다. 복사본에는 계정 DB 와 API 키가 들어 있으니 서버만큼 안전하게 두세요. **저장소 밖에 두세요.** 안에 두면 다음 이미지 빌드가 그것까지 읽습니다.

백업은 `relay.yaml` 과 API 키(`relay` 폴더)를 되찾을 때 쓰며, 동기화를 되돌리는 데 쓰지 않습니다. `.env` 와 `compose.override.yaml` 은 **들어 있지 않으니** 따로 보관하세요.

`relay` 폴더를 되찾으려면 서버를 멈추고, 서버가 쓰는 소유자로 복사해 넣은 뒤 다시 띄웁니다. **지금의 추론 서버 설정은 덮어써집니다.**

```bash
docker compose stop
docker compose run --rm --no-deps --user root --entrypoint sh \
  -v "$HOME/talkloft-backup/relay:/backup:ro" server -c 'mkdir -p /data/relay && cp -a /backup/. /data/relay/ && chown -R talkloft /data/relay'
docker compose up -d
```

> [!WARNING]
> **`server.db` 를 백업이나 스냅숏에서 되돌리지 마세요.** 볼륨, VM, NAS 스냅숏도 같습니다. 기기는 서버의 순번이 늘기만 한다고 믿으므로, 되돌린 서버에서는 변경을 놓칩니다. 해제한 기기도 되살아납니다. 서버 데이터를 잃었거나 되돌렸으면 `docker compose exec server talkloft-server account delete <ACCOUNT_ID> --yes` 로 계정을 지우고 새 초대로 다시 연결하세요. 각 기기에는 자기 값이 그대로 있습니다.

### 다른 기계로 옮기기

1. 기기가 새 기계에 다른 주소로 닿게 되면, 옛 서버가 도는 동안 복구 암호문구를 알고 있는지 먼저 확인합니다([동기화를 새 주소로 옮기기](#동기화를-새-주소로-옮기기) 2단계).
2. 옛 기계에서 서버를 멈추고, 데이터를 **새** 폴더로 복사한 뒤, 다시 뜨지 않게 컨테이너를 지웁니다.

   ```bash
   docker compose stop
   docker compose cp server:/data "$HOME/talkloft-move"
   docker compose down
   ```

3. 폴더를 새 기계로 복사합니다. 새 기계에는 `talkloft-move` 가 아직 없어야 합니다.

   ```bash
   scp -rp "$HOME/talkloft-move" <user>@<new-server>:
   ```

4. 새 기계에서 저장소를 클론하고 `.env`, `compose.override.yaml`, 그 둘이 가리키는 시크릿 파일을 옮깁니다. `.env` 의 IP 주소는 새 기계의 것으로 바꿉니다.
5. 거기서 서버를 한 번도 띄우기 전에 데이터를 넣고 띄웁니다.

   ```bash
   docker compose run --rm --build --no-deps --user root --entrypoint sh \
     -v "$HOME/talkloft-move:/backup:ro" server -c 'cp -a /backup/. /data/ && chown -R talkloft /data'
   docker compose up -d
   ```

**예전 백업이 아니라** 이 복사본을 넣고, 옛 서버를 다시 띄우지 마세요. 둘 다 동기화를 되돌립니다. 두 기계의 `talkloft-move` 폴더에는 API 키가 있으니 옮긴 뒤 지우세요. 기기가 새 기계에 다른 주소로 닿게 되면 [서버 주소가 바뀔 때](#서버-주소가-바뀔-때)를 보세요.

## 명령

`docker compose exec server talkloft-server <command>` 로 부릅니다. 옵션은 `--help` 로 봅니다.

| 명령 | 하는 일 |
| --- | --- |
| `invite create`, `invite list`, `invite delete <id>` | 초대 관리. `--recover <account id>` 는 복구 초대를 만듭니다. |
| `account list`, `account create`, `account rename`, `account relay <id> on\|off`, `account delete <id> --yes` | 계정 관리 |
| `account limit <id>` | 계정의 한도를 보거나 정합니다. 한 달(UTC)마다 `--audio-hours 30`, `--tokens 500000`, 동시에 처리하는 받아쓰기 `--concurrent 2`, 동기화 저장량 `--storage-mb 200`, 기기 수 `--devices 5`, 1분 동기화 요청 `--requests-per-minute 300`. `none` 은 한도를 없애고 `0` 은 쓰지 못하게 합니다. 정하기 전에는 한도가 없습니다. 이미 시작한 받아쓰기는 끝까지 처리합니다. 한도를 낮춰도 데이터는 지워지지 않습니다. 저장량의 대부분은 받아쓰기 기록이고, 짧은 받아쓰기 하나가 약 1 KB입니다. 설정과 사전은 작습니다. 삭제한 항목은 작은 기록을 남기므로 자리의 일부만 비고, 그것도 Talkloft 0.4.0 보다 새 버전에서만입니다. `--devices` 를 정해도 이미 연결한 기기는 그대로입니다. **한도를 걸기 전에 그 계정의 모든 기기에서 Talkloft 를 업데이트하세요.** Talkloft 0.4.0 이하는 한도에 닿았다고 알리지 않습니다. 그 받아쓰기를 Mac 에서 처리하고, 음성 인식이 원격만이면 실패합니다. |
| `usage` | 이번 달의 계정별 합계(말한 시간, 토큰, 요청 수). `--by-device`, `--account <id>`, `--month 2026-12`, `--json` 을 붙일 수 있습니다. `--upstream` 은 대신 추론 서버를 부른 횟수를 실패까지 보입니다. 날과 달은 UTC 입니다. [이 합계에 든 것](../data-and-privacy.md#서버-운영자가-보는-것)을 보세요. |
| `device list`, `device create`, `device move`, `device revoke` | 기기 관리 |
| `admin-key create` | 콘솔 키 만들기 |
| `config check` | 설정과 `relay.yaml` 을 검사하고 쓰는 값을 보임 |
| `import-legacy` | 옛 서버 둘에서 데이터 옮기기 |
| `migrate`, `migrate status` | 데이터베이스 판 올리기, 지금 판 보기. 서버가 시작할 때 스스로 올리므로 `MIGRATE_ON_START=false` 로 두었을 때만 씁니다. |
| `health` | 서버가 응답하는지 확인 |

## 다음 문서

- [데이터가 가는 곳](../data-and-privacy.md)
- [음성 인식과 정리를 어디서 돌릴지 고르기](choose-where-it-runs.md)
- [문제 해결](../troubleshooting.md)
