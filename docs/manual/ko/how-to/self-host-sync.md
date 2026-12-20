<!-- source: docs/manual/en/how-to/self-host-sync.md @ v0.2.0 -->
# 내 서버로 설정 동기화하기

Talkloft 동기화 서버를 Docker 로 띄워, 모든 Mac 에서 프로필·사전·프롬프트 지침을 같게 유지합니다. 여러 기기에서 Talkloft 를 쓰고 Docker 컨테이너를 돌릴 수 있는 사람을 위한 문서입니다.

서버는 암호화한 데이터만 저장합니다. 프로필이나 사전을 읽지 못하고, 저장한 항목의 이름도 모릅니다. 공개 회원가입은 없습니다. 계정은 서버에서 만든 초대 링크로만 생깁니다.

## 필요한 것

- Docker 와 Docker Compose 가 있는 기계. 홈 서버, NAS, 작은 VPS 등.
- 그 기계에 이 저장소를 클론한 것. 이미지는 저장소에서 빌드합니다.
- Mac 이 서버에 닿는 길: Tailscale 같은 사설망, 또는 HTTPS 를 붙인 리버스 프록시. Talkloft 는 `http` 를 같은 컴퓨터와 사설망 주소에만 받습니다.

## 1. 서버 띄우기

기기가 서버에 닿는 주소를 정하고 컨테이너를 띄웁니다.

```bash
cd apps/sync-server
cp .env.example .env   # TALKLOFT_SYNC_PUBLIC_URL 에 그 주소를 넣습니다
docker compose up -d --build
```

서버는 `8787` 포트로 듣습니다. 예시 `compose.yaml` 은 이 포트를 `127.0.0.1` 에만 엽니다. 다른 기계에서 닿게 하려면 `.env` 의 `TALKLOFT_SYNC_BIND` 에 이 기계의 사설망 주소를 넣거나 HTTPS 리버스 프록시를 앞에 둡니다.

## 2. 초대 링크 만들기

```bash
docker compose exec sync-server talkloft-sync-server invite create --note "my laptop"
```

명령은 초대 링크를 한 번만 보입니다. 복사해 두세요.

## 3. 첫 Mac 연결

1. Talkloft 설정 창에서 **동기화** 를 엽니다.
2. **서버에 연결** 에 초대 링크를 붙여 넣고 **연결** 을 누릅니다.
3. **무엇을 동기화할지** 를 고릅니다. 프로필, 사전, 프롬프트 지침은 기본으로 켜져 있습니다. 받아쓰기 기록은 기본으로 꺼져 있습니다.
4. **복구 암호문구** 를 정합니다. 건너뛰고 모든 기기를 잃으면, 서버의 데이터는 누구도 열 수 없습니다.
5. **첫 동기화 시작** 을 누릅니다.

## 4. 다른 Mac 연결

1. 이미 연결된 Mac 에서 **동기화** 를 열고 **새 기기 연결** 의 **연결 코드 만들기** 를 누릅니다.
2. 새 Mac 에서 **동기화** 를 열고, **서버에 연결** 에 연결 코드를 붙여 넣은 뒤 **연결** 을 누릅니다. 연결 코드는 한 번만 쓰이고 10분 뒤 만료됩니다.
3. 새 Mac 에 이미 프로필이나 사전이 있으면, 서버 값과 합칠지 서버 값으로 바꿀지 고릅니다.

> [!WARNING]
> 연결 코드에는 동기화 키가 들어 있습니다. 남에게 보이지 마세요.

## 모든 기기를 잃었을 때 되찾기

처음 연결할 때 정한 복구 암호문구가 필요합니다.

1. 서버에서 `account list` 로 계정 ID 를 찾고 복구 초대를 만듭니다.

   ```bash
   docker compose exec sync-server talkloft-sync-server invite create --recover <account id>
   ```

2. 새 Mac 에서 **동기화** 를 엽니다. **복구 초대로 되찾기** 에 **복구 초대 링크** 를 붙여 넣고 **복구 암호문구** 를 넣은 뒤 **되찾기** 를 누릅니다.

## 서버를 안전하게 돌리기

- 데이터 볼륨은 백업하되, **서버를 백업이나 스냅숏에서 되돌리지 마세요.** 기기는 서버의 순번이 늘기만 한다고 믿습니다. 서버 데이터를 잃었거나 되돌렸으면 `talkloft-sync-server account delete <id> --yes` 로 계정을 지우고 새 초대로 다시 연결하세요. 각 기기에는 자기 값이 그대로 있습니다.
- 서버를 옮길 때는 서버를 멈추고 `sync.db` 를 `-wal`·`-shm` 파일과 함께 복사합니다.
- 잃은 기기는 **동기화** 화면의 **기기** 목록에서 해제합니다.

그 밖의 서버 명령: `invite create --recover <account id>`, `invite list`, `invite delete <id>`, `account list`, `device list`. `docker compose exec sync-server talkloft-sync-server <command>` 로 부릅니다.

## 다음 문서

- [모델 릴레이 띄우기](self-host-relay.md)
- [데이터가 가는 곳](../data-and-privacy.md)
