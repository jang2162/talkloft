# 통합 서버 (D-91)

- 상태: 확정 (2026-12-20)
- 관련 결정: [D-91](../../adr/d-91-unified-server-admin-console.md)(이 문서의 결정), [D-99](../../adr/d-99-account-usage-limits-and-org.md)(운영 약속), [D-71](../../adr/d-71-self-hosted-sync.md)(동기화), [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md)(모델 릴레이), [D-79](../../adr/d-79-sync-key-rotation-handover.md)(키 교체)

`talkloft-server` 는 동기화 서버와 모델 릴레이를 한 프로세스, 한 주소로 연다. 이 문서는 실행·명령·계정 DB·역할·옮기기·배포의 원본이다. 동기화의 규칙과 와이어는 [동기화](sync.md), 통합 처리·게이트웨이·`relay.yaml` 은 [모델 릴레이와 통합 처리](relay.md)가 원본이다. 운영하는 사람이 따라 하는 순서는 [내 Talkloft 서버 띄우기](../../manual/ko/how-to/self-host-server.md)(영어 원본은 `docs/manual/en/`)다.

브라우저 관리 콘솔(D-91 「관리자 콘솔」)은 서버 쪽 API(아래 「콘솔 접근」의 로그인·개요·계정·초대·기기, 「릴레이 API」)가 있고, 화면은 로그인·개요·계정·릴레이다(아래 「화면」). `relay.yaml` 을 직접 고쳐도 된다.

## 크레이트

| 크레이트 | 담는 것 |
| --- | --- |
| `apps/server`(`talkloft-server`) | 실행 파일. 두 라우터를 한 포트에 합치기, 릴레이의 토큰 확인을 계정 DB 로 하기, 사용량을 모아 쓰기, `relay.yaml` 읽기·쓰기, 명령, 옮기기, 콘솔(`src/admin/`) |
| `apps/sync-server`(`talkloft-sync-server`) | 라이브러리. 동기화 HTTP 와 계정 DB |
| `apps/relay`(`talkloft-relay`) | 라이브러리. 통합 처리·게이트웨이. 토큰 저장소가 없고 「토큰 → 계정 ID·기기 ID」를 trait `TokenAuth` 로 받는다. 사용량은 trait `UsageSink` 로 넘긴다 |

두 라이브러리를 함께 아는 것은 `apps/server` 뿐이다. 동기화 라이브러리는 talkloft 크레이트 가운데 `sync-proto` 만, 릴레이 라이브러리는 동기화를 모른다(`scripts/check-forbidden-deps.sh`). 서버에는 동기화 키를 다루는 암호 크레이트가 없다.

## 주소와 역할

기기 주소(기본 8787) 하나에 두 라우터를 연다. 경로가 `/v1/info`·`/v1/models` 이거나 `/v1/pipeline/`·`/v1/audio/`·`/v1/chat/` 로 시작하면 릴레이, 나머지는 동기화다. 요청을 통째로 넘기므로 본문 상한·인증 순서·로그·오류 본문은 각 문서의 규칙 그대로다.

상태를 묻는 주소는 라우터를 가르기 전에 답해 어느 역할이든 같다. 인증이 없다.

| 주소 | 답 |
| --- | --- |
| `GET /health` | 살아 있으면 200 `{"status":"ok"}`. DB 를 보지 않는다 |
| `GET /ready` | DB 를 읽을 수 있고 남은 마이그레이션이 없으면 200 `{"status":"ready","checks":{"database":"ok","migrations":"ok"}}`. 아니면 503 `application/problem+json` 이고 `checks` 의 그 칸이 `failed` 다. 2초 안에 답이 없어도 503 |
| `GET /healthz` | 200 `ok`. 옛 이름이고 없애지 않는다. `talkloft-server health` 가 부른다 |

- `/ready` 는 릴레이 설정을 보지 않는다. 틀린 `relay.yaml` 로도 동기화는 돈다.
- `/ready` 는 읽기만 하는 연결을 쓴다. 큰 푸시가 DB 를 쥔 동안에도 답한다. 실패할 때마다 로그 한 줄이 남는다.

`TALKLOFT_ROLES` 는 `sync,relay`(기본), `sync`, `relay` 를 글자 그대로만 받는다. 빈 값은 기본이다. 꺼진 쪽의 주소는 404다.

## 실행

`talkloft-server serve` 다.

| 옵션 | 환경 변수 | 기본 | 뜻 |
| --- | --- | --- | --- |
| `--data-dir`(모든 명령) | `TALKLOFT_DATA_DIR` | `./data` | 계정 DB `server.db` 와 릴레이 폴더 `relay/` |
| `--listen` | `TALKLOFT_LISTEN`, `HOST`, `PORT` | `127.0.0.1:8787` | 기기 주소의 듣기 주소. `HOST`(IP)와 `PORT` 가 있으면 `TALKLOFT_LISTEN` 의 그 반쪽을 바꾼다 |
| `--public-url` | `PUBLIC_URL` | 없음 | 기기가 이 서버에 닿는 주소. 초대·연결 링크의 앞부분 |
| `--roles` | `TALKLOFT_ROLES` | `sync,relay` | 위 「주소와 역할」 |
| `--admin-listen` | `TALKLOFT_ADMIN_LISTEN` | 없음(콘솔 꺼짐) | 콘솔의 듣기 주소. 보통 8788. 아래 「콘솔 접근」 |
| `--admin-public-url` | `TALKLOFT_ADMIN_PUBLIC_URL` | 없음 | 브라우저가 콘솔에 닿는 주소 |
| 없음 | `TALKLOFT_RELAY_MAX_SESSIONS` | `32` | 릴레이가 동시에 여는 세션 수(모든 계정). 하나가 가장 나쁜 경우 메모리 약 38 MB 를 쥔다 |
| 없음 | `TRUST_PROXY` | 없음 | `X-Forwarded-For` 를 믿을 앞단의 주소. IP, 대역, `loopback`·`linklocal`·`uniquelocal` 의 쉼표 목록. 모든 주소를 믿는 값은 거절한다. 아래 「늘 걸리는 보호」 |
| 없음(DB 를 여는 모든 명령) | `MIGRATE_ON_START` | `true` | 거짓이면 판을 올리지 않는다. 아래 「판 올리기」 |

- 옵션이 환경 변수를 이긴다. 빈 환경 변수는 없는 것이다.
- `TALKLOFT_PUBLIC_URL` 은 `PUBLIC_URL` 의 옛 이름이다. 다음 메이저 전까지 받고 시작 로그가 새 이름을 알린다. 둘 다 있으면 `PUBLIC_URL` 이다.
- 값이 틀리면 시작하지 않고 틀린 것을 모두 알린다. 값은 되읊지 않는다.

- `SIGHUP` 이면 `relay/relay.yaml` 을 다시 읽는다. 릴레이를 끈 서버도 신호를 받고 계속 돈다.
- **`relay.yaml` 이 틀리거나 키를 읽지 못해도 서버는 뜬다.** 처음이면 릴레이에 추론 서버가 없는 상태가 되고, 다시 읽기였으면 앞 업스트림을 계속 쓴다. 까닭은 자리(`llm[0].api_key`)와 함께 로그에 줄마다 남고 주소·비밀은 싣지 않는다. 파일이 없거나 업스트림이 없는 것은 오류가 아니다.
- 릴레이 폴더는 0700 으로 만든다. 만들거나 권한을 바꾸지 못하면(root 소유, 읽기 전용 마운트) 로그에 남기고 이어서 설정을 읽는다 — 동기화는 릴레이 폴더와 상관없이 돈다.
- **데이터 폴더에 `server.db` 가 없고 옛 `sync.db`·`relay.db` 나 끝나지 않은 옮기기(`.migrate-*`)가 있으면 시작하지 않는다.** 그냥 열면 빈 서버로 떠 모든 기기가 401 이 된다. DB 를 여는 명령도 같다.
- `talkloft-server health` 는 `serve` 와 같은 함수로 정한 듣기 주소의 `/healthz` 를 부른다(`0.0.0.0` 은 `127.0.0.1` 로). 둘이 다른 주소를 보면 멀쩡한 컨테이너가 죽은 것으로 보인다.

## 릴레이 설정의 저장

`RelayStore`(`apps/server/src/relay_store.rs`, `relay_store/save.rs`)가 읽고 쓴다. 자리는 데이터 폴더 아래다.

| 자리 | 담는 것 |
| --- | --- |
| `relay/relay.yaml` | 지금 판 |
| `relay/relay.previous.yaml` | 직전 판 |
| `relay/keys/<ULID>` | 웹에서 넣은 API 키 하나(폴더 0700, 파일 0600). YAML 에는 `file:<데이터 폴더의 정규화한 절대 경로>/relay/keys/<ULID>` 만 적는다 |

- **판 번호:** 지금 파일 바이트의 SHA-256, 파일이 없으면 `none` 이다. 저장과 되돌리기는 화면이 본 번호와 다르면 거절한다.
- **저장 순서:** 새 키 파일 → 검증과 업스트림 만들어 보기 → 지금 파일을 직전 판으로 → 새 파일로 바꿔치기 → 적용 → 안 쓰는 키 지우기. 어디서 실패해도 두 YAML·키 폴더·도는 업스트림은 그대로다. 저장 중에 서버가 죽어도 `relay.yaml` 은 옛 판이나 새 판 하나다. 직전 판은 잃을 수 있다. 지금 파일이 없으면 직전 판은 건드리지 않는다. 새 내용이 지금 파일과 뜻이 같으면(주석·칸 순서·따옴표, `allow_cloud: false` 를 적었는지만 다른 것 포함) 두 파일을 그대로 둔다.
- **키의 꼴:** 앞뒤 공백을 뗀 값이 보이는 ASCII 로만 되어 있어야 한다. 헤더로 보낼 수 없는 글자가 섞이면 모든 요청이 실패한다.
- **데이터 폴더를 옮길 때:** 데이터 폴더의 경로가 바뀌면 `relay.yaml` 의 `file:` 참조를 새 경로로 고친다.
- **거절의 까닭:** 콘솔에는 자리(`llm[0].api_key`)와 종류만 낸다. YAML 문법 오류의 위치는 `relay.yaml:2:1` 로(직전 판을 되돌릴 때면 `relay.previous.yaml:2:1`) 낸다. 키 참조의 이름·경로와 `relay.yaml` 의 경로는 시작과 `SIGHUP` 의 로그에만 있다.
- **거절:** 지금 파일이 틀리면 덮어쓰지 않는다(키만 읽지 못하는 파일은 고칠 수 있다). 콘솔이 보내는 설정에는 `id`·`api_key`·`allow_cloud` 칸을 넣지 못한다. 클라우드 주소는 확인(`allow_cloud`) 없이는 저장하지 않는다.
- **키를 잇기:** 같은 목록의 앞 항목과 `type`, 주소(`base_url`, 없으면 종류의 기본 주소. 앞뒤 공백과 끝 `/` 만 무시)가 같을 때만이다. `env:`·`file:` 참조도 같다. 한 항목의 키를 두 항목에 잇지 않는다.
- **키 폴더:** `relay/` 와 `relay/keys/` 를 0700 으로 만들 수 없으면 키를 넣는 저장이 거절된다. 읽기는 계속 된다.
- **키 지우기:** 두 YAML 이 쓰지 않는 ULID 이름의 파일만 지운다. 상대 경로나 심볼릭 링크로 가리킨 것도 쓰는 키다. 두 파일 가운데 하나라도 읽히지 않으면 지우지 않는다. 운영자가 `keys/` 에 둔 다른 이름의 파일은 건드리지 않는다.
- **되돌리기:** 두 파일을 맞바꾼다. 지금 파일이 틀려도 되고 그 파일은 직전 판이 된다. 직전 판이 틀리거나 키를 읽지 못하면 거절한다.
- 저장·되돌리기·`SIGHUP` 다시 읽기는 한 번에 하나만 돈다. 콘솔이 저장하면 파일의 주석은 사라진다.

## 콘솔 접근

콘솔에 들어온 사람은 앞으로의 받아쓰기를 빼낼 수 있다(D-91 「대가」). 그래서 기본이 꺼짐이고 기기 주소와 다른 포트다.

- **여는 때:** `TALKLOFT_ADMIN_LISTEN` 이 있을 때만이다(빈 값은 꺼짐). 그 포트를 열지 못하거나 공개 주소가 아래 조건에 맞지 않으면 `serve` 는 까닭을 내고 끝난다. 관리자 키가 없으면 시작 로그가 `admin-key create` 를 알린다.
- **공개 주소:** `https` 이거나, 루프백(`localhost` 포함)·Tailscale(`100.64.0.0/10`)의 `http` 다. 사용자 이름·비밀번호는 넣지 않는다. 일반 사설망의 평문 `http` 는 받지 않으므로 그런 서버는 SSH 터널로 루프백에 붙는다.
- **`Host`:** 모든 요청(화면 파일 포함)의 `Host` 는 루프백이거나 공개 주소의 호스트다. 아니면 403 `bad_host` 다.
- **바꾸는 요청:** `GET`·`HEAD` 가 아니면 `Origin` 이 공개 주소의 origin 이거나, 루프백 `Host` 에 `http://<Host>` 여야 한다(403 `bad_origin`). 본문은 `Content-Type: application/json` 만 받고(415 `not_json`) 256 KiB 까지다(413 `too_large`).
- **로그인:** `POST /api/login {"key"}`. 쿠키 `talkloft_admin_session` 은 `HttpOnly`·`SameSite=Strict`·`Path=/` 이고 `Origin` 이 `https` 면 `Secure` 다. 30분 쓰지 않거나, 12시간이 지나거나, 서버가 다시 뜨거나, 관리자 키를 다시 만들면(다른 프로세스에서도) 끝난다. 쿠키는 포트를 구분하지 않아 같은 호스트의 다른 서비스도 받는다. 믿지 않는 서비스가 있는 호스트면 콘솔에 따로 호스트 이름을 준다.
- **로그인 없이 되는 것:** `/api/login` 과 화면 파일의 `GET`·`HEAD` 뿐이다. 화면 파일은 `/`, `/index.html` 과 실행 파일에 넣은 파일의 정확한 경로다. 나머지는 없는 경로(목록에 없는 `/assets/…` 포함)까지 401 `not_logged_in` 이다.
- **응답:** 모두 `Content-Security-Policy: default-src 'self'; style-src 'self' 'sha256-gYiS/BvZvRcK27JIXTuwhZ3hs2+VJ1X+2gUlE+farlg='; frame-ancestors 'none'; base-uri 'none'; form-action 'self'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` 를 달고, `/api` 는 `Cache-Control: no-store` 를 더한다. 화면 파일은 `/assets/…`(이름에 해시가 있다)만 `public, max-age=31536000, immutable` 이고 나머지는 `no-store` 다. 오류 본문은 `{"error": 코드, "problems": [...]}` 다.

| API | 답 |
| --- | --- |
| `GET /api/session` | 로그인돼 있으면 204, 아니면 401 |
| `POST /api/login` `{"key"}` | 204 와 쿠키. 키가 틀리면 401 `bad_key` |
| `POST /api/logout` `{}` | 204. 그 로그인만 끝난다 |
| `GET /api/overview` | `version`, `roles{sync,relay}`, `public_url`(기기 주소), `accounts`, `devices`(해제하지 않은 기기), `relay{state, problems, configured, running}` |

`relay.state` 는 `off`(역할이 꺼짐)·`empty`·`ready`·`missing_keys`·`invalid` 이고 지금 파일을 읽은 결과다. `relay.problems` 의 줄은 「릴레이 설정의 저장」의 거절의 까닭과 같은 꼴이다. `configured` 는 그 파일에 적힌 업스트림 수(읽지 못하면 0), `running` 은 도는 업스트림 수다 — 파일을 고치고 다시 읽지 않았으면 둘이 다를 수 있다.

계정·초대·기기 API 는 명령과 같은 일을 한다. `<id>` 는 계정 ID 이고 기기는 늘 계정 ID 와 함께 찾는다(다른 계정의 기기 ID 는 404 `not_found`).

| API | 답 |
| --- | --- |
| `GET /api/accounts` | `accounts`(해제하지 않은 기기, 이번 달 사용량, 한도 포함), `invites`(쓰지 않은 것, 지난 것은 `expired`), `resets_at` |
| `POST /api/invites` `{"account_name","relay_enabled","expires_in_days"}` | 초대 링크 `link`, `qr{size,path}`, `id`, `expires_at` |
| `POST /api/invites/<초대 id>/delete` `{}` | 204 |
| `POST /api/accounts` `{"name","relay_enabled"}` | `id` |
| `POST /api/accounts/<id>/update` `{"name"?,"relay_enabled"?}` | 204 |
| `POST /api/accounts/<id>/limits` `{"audio_ms","tokens","storage_bytes","devices","concurrent","requests_per_minute"}` | 204. 값은 0 이상의 정수나 `null`(제한 없음)이고, 틀리면 422 `bad_limit` |
| `POST /api/accounts/<id>/recovery-invite` `{"expires_in_days"}` | 복구 링크 `link`, `qr`. 복구본이 없으면 409 `no_recovery_key` |
| `POST /api/accounts/<id>/delete` `{"confirm_name"}` | 204. 계정 이름과 다르면 422 `name_mismatch` |
| `POST /api/accounts/<id>/relay-devices` `{"name"}` | 연결 링크 `link`, `qr`, `device_id`. 계정의 릴레이가 꺼져 있어도 만든다(`GET /api/accounts` 의 `relay_enabled` 로 안다) |
| `POST /api/accounts/<id>/devices/<기기>/move` `{"to_account"}` | 204. 동기화 기기면 422 `not_relay_device` |
| `POST /api/accounts/<id>/devices/<기기>/revoke` `{}` | `key_rotation_advised`(동기화 기기였으면 참) |

- **링크:** 만든 응답에 한 번만 싣는다. `PUBLIC_URL` 이 없거나 `http(s)` 주소가 아니면 링크를 만드는 셋은 409 `no_public_url` 이고 아무것도 만들지 않는다.
- **입력:** 이름이 규칙에 어긋나면 422 `bad_name`, `expires_in_days` 가 1~90 밖이면 422 `bad_expiry` 다. 초대의 `account_name` 은 비울 수 없다. 모든 요청 본문은 모르는 칸이 있으면 400 `bad_request` 다.
- **꺼진 역할:** `TALKLOFT_ROLES` 로 동기화를 끈 서버에서 초대·복구 초대, 릴레이를 끈 서버에서 릴레이 기기 만들기는 409 `role_off` 이고 아무것도 만들지 않는다. 그 링크가 가리키는 주소가 404 이기 때문이다. 명령 줄은 만든다.
- **사용량:** 계정과 기기마다 `usage{audio_ms, tokens, estimated_tokens}` 를 싣는다. 이번 달(UTC)의 이용량이고, `tokens` 는 한도가 보는 수라 추정까지 더한 값이다. 계정의 `usage.gone` 은 해제했거나 다른 계정으로 옮긴 기기의 몫이며 계정의 합에 들어 있다. `resets_at` 은 다음 달이 시작하는 때(유닉스 밀리초)다. DB 만 읽으므로 마지막 5초가 빠진다.
- **한도:** 이름과 단위는 `account_limit.kind` 와 같다. 읽을 때 정하지 않은 한도는 칸이 없다. 바꿀 때는 여섯 칸을 모두 보내고, 빠진 칸이 있으면 400 `bad_request` 다. 빠진 칸을 제한 없음으로 읽으면 그 한도가 지워지기 때문이다. 이미 쓴 양보다 낮은 값도 받는다.
- **감사 로그:** 바꾸는 요청마다 한 일, 대상 ID, 결과를 남긴다. 한도는 `account_limits` 이고 바꾼 종류와 값은 남기지 않는다. 기기의 대상은 `<계정 ID>/<기기 ID>` 이고 옮기기에 성공하면 뒤에 `><새 계정 ID>` 를 붙인다. 요청이 끊겨도 시작한 일의 줄은 남는다. 본문을 읽지 못한 요청은 남기지 않는다.

### 화면

`apps/server/ui`(React + Vite, pnpm 워크스페이스의 `talkloft-server-ui`)를 `pnpm --filter talkloft-server-ui build` 로 빌드하면 `apps/server/build.rs` 가 `ui/dist` 의 파일을 실행 파일에 넣는다. 빌드한 화면이 없어도 `cargo build`·`cargo test` 는 되고 `/` 는 「빌드되지 않았다」는 안내를 낸다. `TALKLOFT_REQUIRE_UI=1` 이면 화면 없이는 빌드가 실패한다(이미지 빌드가 쓴다).

- **화면 주소:** 해시다(`#/`, `#/accounts`, `#/relay`).
- **요청:** 화면은 열 때, 사람이 「새로고침」을 누를 때, 계정 화면에서 무엇을 바꾼 뒤 한 번 읽는다. 릴레이 화면의 저장·되돌리기는 그 답을 쓴다. 되풀이해 부르면 30분 만료가 오지 않는다.
- **링크 창:** 링크와 QR 은 창의 상태에만 있고 닫으면 버린다. 링크 복사는 브라우저가 `navigator.clipboard` 를 주는 주소(https, localhost)에서만 되고, 그 밖에서는 선택된 링크를 사람이 복사한다.
- **막힌 링크 단추:** 개요의 `roles` 와 `public_url` 로 서버가 거절할 단추를 미리 끄고 까닭을 보인다.
- **릴레이 편집:** 추가·삭제·순서·값은 화면의 초안만 바꾸고 「저장」해야 적용된다. 저장하지 않은 편집이 있으면 다른 화면으로 가기(뒤로 가기 포함), 로그아웃, 탭 닫기, 새로 고침, 「이전 설정 복원」이 먼저 묻는다. 로그인이 만료되면 편집을 버리고 로그인 화면이 알린다.
- **초점:** 저장·되돌리기의 결과와 거절이 새로 왔을 때만 알림으로 옮긴다. 편집·시험·순서 바꾸기에는 옮기지 않는다.
- **API 키 입력:** 새 키는 초안의 메모리에만 있고 저장에 성공하면 버린다. 입력 칸에 값을 묶지 않아 DOM 속성에 남지 않는다. 주소나 종류를 바꾸면 넣은 새 키를 버린다. 새 키를 버렸거나 저장한 키가 있던 항목은 새 키를 넣거나 「키 사용 안 함」을 고를 때까지 저장하지 않는다. 버린 새 키는 되살리지 않는다. 새 키를 버린 항목이 저장된 종류·주소로 돌아왔고 저장된 키가 있으면 「저장된 키 사용」을 고를 수 있다. 저절로 고르지 않고, 주소를 바꾸거나 새 키를 치면 선택이 사라진다. 운영자가 직접 쓴 참조(`key: "server"`)는 「서버에서 관리하는 키」로 보이고, 바꾸거나 쓰지 않으면 참조가 빠진다고 알린다.
- **클라우드 확인:** 화면이 지킨다. 확인은 종류와 주소에 묶여, 바꾸면 꺼지고 확인한 적이 있는 값으로 돌아올 때만 되살아난다.
- **종류 바꾸기:** `base_url`·`model`·`model_path`·`quant`·`device`·`language`·`zero_retention`·`effort`·`reasoning_effort` 를 비운다(그 종류로 돌아오면 화면에 두었던 값을, 없으면 저장된 값을 되살린다. 키는 되살리지 않는다). 화면이 편집하지 않는 그 밖의 칸은 그대로 보낸다.
- **저장의 답을 못 받으면:** 저장됐을 수 있다고 알리고 다시 읽게 한다.
- **상태:** 저절로 다시 읽지 않는다. 저장 직후의 `unchecked` 는 「확인 중」이고 사람이 「새로고침」을 누른다.
- **관리자 키:** 로그인 요청에만 쓰고 상태·저장소·주소에 남기지 않는다. 브라우저에 저장하는 것은 고른 화면 언어뿐이다.
- **모양:** 부품은 공개 npm 의 [`@develma/ui`](https://github.com/jang2162/develma-ui) 를 쓴다([D-98](../../adr/d-98-server-console-develma-ui.md)). 지금 판은 `apps/server/ui/package.json` 이 정본이다. 크기는 기본(`regular`)이고 터치 기기에서는 저절로 커진다. 밝은·어두운 모양은 시스템 설정을 따른다.
  - 색은 `src/brand.css` 이고 `pnpm --filter talkloft-server-ui brand` 가 강조색 둘에서 만든다. 손으로 고치지 않는다. `@develma/ui` 를 올리면 다시 만든다(시험이 견준다).
  - `src/styles.css` 에는 앱의 배치만 둔다. 부품의 모양을 덮지 않고, 레이어 밖에서 부품을 이기는 태그 선택자(`button` 등)를 쓰지 않는다.
  - 묻는 창(`ConfirmDialog`)은 처음 초점이 「취소」(계정 삭제처럼 입력이 있으면 그 칸), 입력 창(`FormDialog`)은 첫 입력이다. 되돌릴 수 없는 일을 묻는 창은 그 칸에서 누른 Enter 로 확인하지 않는다(`confirmsOnEnter` 를 켜지 않는다). 입력 창은 Enter 로 보낸다. 처리하는 동안 Esc 로 닫히지 않고, 닫히면 누른 단추로, 그 단추가 사라졌으면 화면 제목으로 초점이 간다.
  - 뿌리의 `UIProvider`(`src/main.tsx`)는 묻는 단추를 0.5초 안에 두 번 두드린 둘째 누름이 확인 창의 단추까지 누르지 않게 한다. 휴대폰 폭에서는 두 단추의 자리가 겹칠 수 있다. 번들이 gzip 10KB 는다. 토스트는 쓰지 않아 자리를 끈다(`toastRegion={false}`).
- **CSP:** 인라인 `script`·`style` 과 `data:` 를 쓰지 않는다. 바깥 주소에서 받는 것이 없다. `index.html` 의 `<meta id="react-aria-pressable-style">` 는 react-aria 가 `<style>` 을 넣지 않게 하는 표시라 지우지 않는다. iPhone 에서 창을 열 때 넣는 `<style>` 하나는 서버의 머리가 그 내용의 해시로 허락한다. `unsafe-inline` 은 열지 않는다. react-aria 를 올려 그 내용이 바뀌면 화면 시험(`csp.test.ts`)이 새 해시를 알린다.
- **개발:** 콘솔을 `TALKLOFT_ADMIN_LISTEN=127.0.0.1:8788` 로 띄우고 `pnpm --filter talkloft-server-ui dev` 를 연다(`/api` 를 콘솔로 넘긴다).

### 릴레이 API

`relay.yaml` 을 콘솔에서 읽고 고친다. 저장·되돌리기의 규칙은 위 「릴레이 설정의 저장」이다. 릴레이를 끈 서버는 다섯 모두 404 `relay_off` 다.

| API | 답 |
| --- | --- |
| `GET /api/relay` | `revision`, `state`, `problems`, `editable`, `previous`, `stt`, `llm` |
| `GET /api/relay/usage` | `resets_at`, `upstreams`(역할과 업스트림마다 이번 달의 원가 합계. 지금 설정에 없는 것도 든다) |
| `POST /api/relay/save` `{"revision","stt","llm"}` | 저장하고 `GET` 과 같은 답 |
| `POST /api/relay/restore` `{"revision"}` | 직전 판과 맞바꾸고 `GET` 과 같은 답 |
| `POST /api/relay/test` `{"role","entry"}` | `ok`, `code`, `elapsed_ms`. 아무것도 저장하지 않는다 |

- **한 판:** `GET` 의 판 번호·항목·상태·직전 판은 파일을 한 번 읽은 같은 바이트에서 나온다. `editable` 이 거짓이면(파일의 꼴이나 검증이 틀림) 항목은 비어 있다. `previous` 는 되돌릴 수 있는 직전 판의 `{"stt":[id],"llm":[id]}` 이고 없거나 틀리면 `null` 이다.
- **읽은 항목:** `{id, settings, allow_cloud, key, place{host,cloud,vendor,by_name}, status}`. `settings` 는 `id`·`api_key`·`allow_cloud` 를 뺀 칸 전부라, 화면이 모르는 칸까지 그대로 돌려보내야 저장에서 잃지 않는다. `key` 는 `none`, 콘솔이 저장한 키(`saved`), 운영자가 쓴 참조(`server`)다. `by_name` 은 호스트가 IP·`localhost` 가 아니라는 뜻이다. `status` 는 `up`·`down`·`unchecked` 다.
- **보내는 항목:** `{id, previous_id, settings, allow_cloud, key}`. `previous_id` 는 지금 파일에서 이어받는 항목이다. `key` 는 `{"action":"none"}`, `{"action":"keep"}`, `{"action":"set","value":…}` 다. `role` 은 `stt`·`llm` 이다. `allow_cloud` 는 주소에 묶이지 않으므로, 주소나 종류를 바꾼 화면은 확인을 다시 받아야 한다.
- **거절:** 409 `stale`·`not_editable`·`no_previous`, 422 `key_required`·`cloud_not_confirmed`·`missing_key`·`invalid`(`problems` 에 자리). 읽지 못하는 키를 잇는 저장과 되돌리기는 `missing_key` 이고 `problems` 는 `key_required` 처럼 자리만이다(`llm[0].api_key`).
- **시험:** 저장과 같은 키 규칙을 지난 뒤 요청 하나를 보낸다. 음성 인식은 1초 무음, 정리는 고정 문장이다. 클라우드 확인은 요구하지 않는다. `code` 는 `connected`·`auth_failed`·`not_found`·`unreachable`(20초 안에 답이 없음 포함)·`bad_response`·`missing_key`·`failed` 다. 시험이 네트워크를 기다리는 동안 저장과 받아쓰기는 멈추지 않고, 시험의 결과는 저장을 막지 않는다.
- **비밀:** 어떤 답에도 키 값, 키 참조, 파일 경로가 없다. 감사 로그의 대상은 역할과 개수(`stt=1,llm=2`, 시험은 `stt`·`llm`)까지다. 항목 ID 는 운영자가 적는 글이라 남기지 않는다.

## 명령

서버가 도는 동안 같은 데이터 폴더로 부른다(컨테이너면 `docker compose exec server talkloft-server …`). 링크·토큰·관리자 키는 만든 때 한 번만 표준 출력에 찍고, DB 에는 SHA-256 만 둔다. 컨테이너에서는 공개 주소의 기본값이 비어 있으므로 `.env` 에 넣는다(아래 「배포」).

| 명령 | 하는 일 |
| --- | --- |
| `invite create [--name 이름] [--note 글] [--no-relay] [--expires-in-days N] [--public-url URL]` | 새 계정 초대(기본 7일, 1~90, 한 번 쓴다). `--name` 이 없으면 메모가 계정 이름이 된다. 릴레이 허용이 기본이고 `--no-relay` 로 끈다. 공개 주소(`--public-url` 또는 `PUBLIC_URL`)가 있으면 초대 링크를, 없으면 코드만 보인다 |
| `invite create --recover <계정 ID>` | 복구 초대 `…/recover/<코드>`([동기화](sync.md) 「복구」). 그 계정에 복구본이 없으면 경고한다 |
| `invite list` · `invite delete <id>` | 초대 목록·지우기 |
| `account list` | 이름, 기기 수, 릴레이 허용, 마지막 접속, 행 수, 순번, 키 판, 복구본 유무 |
| `account create --name 이름 [--no-relay]` | 초대 없이 계정을 만든다(동기화 없이 릴레이만 쓰는 계정) |
| `account rename <id> 이름` · `account relay <id> on\|off` | 이름 바꾸기, 릴레이 허용 |
| `account limit <id> [--audio-hours N] [--tokens N] [--concurrent N] [--storage-mb N] [--devices N] [--requests-per-minute N]` | 계정의 한도를 바꾸고 지금 값을 보인다. 값 대신 `none` 이면 한도 없음. 아래 「한도」 |
| `account delete <id> --yes` | 계정과 기기·봉투·복구본을 지운다 |
| `device list [--account <id>]` | 해제한 기기 포함, 종류(`full`·`relay`) |
| `device create --account <id> --name 이름 [--public-url URL]` | 릴레이만 쓰는 기기. 토큰을 보이고, 공개 주소(`--public-url` 또는 `PUBLIC_URL`)가 있으면 연결 링크 `talkloft-relay:` 와 터미널 QR 도 보인다. 데스크톱은 링크만 받으므로 기기를 연결하려면 공개 주소가 필요하다. 계정의 릴레이가 꺼져 있으면 경고한다 |
| `device move <계정 ID> <기기 ID> --to <계정 ID>` | 릴레이 기기를 다른 계정으로. 토큰은 그대로다 |
| `device revoke <계정 ID> <기기 ID>` | 기기 해제. 동기화와 릴레이가 함께 끊긴다 |
| `usage [--account <id>] [--month 2026-12] [--by-device] [--upstream] [--json]` | 한 달(UTC, 기본 이번 달)의 사용량. 아래 「사용량」 |
| `config check` | 환경 변수로 정해진 값, DB 의 판, `relay/relay.yaml`(키 참조까지 풀어 본다)을 보고 틀린 것을 모두 알린다. 키 값과 주소 속 비밀번호는 보이지 않는다. 옛 이름 `check-config` 도 된다 |
| `admin-key create` | 콘솔의 관리자 키(256비트). 앞 키는 무효가 된다 |
| `migrate` · `migrate status` | 아래 「판 올리기」 |
| `import-legacy` | 아래 「옛 서버 둘에서 옮기기」 |

계정·기기 이름은 앞뒤 공백을 뺀 64자 이하이고 제어 문자가 없어야 한다.

## 계정 DB

데이터 폴더의 `server.db`(SQLite, WAL) 하나다. 마이그레이션은 `apps/sync-server/src/migrations/` 에 있다.

| 테이블 | 한 행 | 열 |
| --- | --- | --- |
| `account` | 계정 | `id`(ULID), `org_id`(속한 조직, 아래 「조직 자리」), `name`, `relay_enabled`, `created_at`, `last_seq`(마지막으로 매긴 순번), `recovery_key`(`WrappedKey` JSON), `key_version`(지금 키 판, 1부터), `key_check`(지금 판의 확인 값, 바꾼 적이 없으면 NULL), `key_changed_at`, `storage_bytes`·`storage_grace`(아래 「한도」) |
| `device` | 계정의 기기 | `account_id`·`id`(PK 둘), `name`, `token_hash`(해제하면 비움), `access`(`full`·`relay`), `connected_at`, `last_seen_at`(1분 단위로만 고쳐 쓴다), `revoked_at` |
| `invite` | 초대 | `id`(관리용 ULID), `code_hash`, `note`, `account_name`·`relay_enabled`(생길 계정에 옮겨 적는다), `created_at`, `expires_at`, `used_at`, `account_id`(이 초대로 생긴 계정), `recover_account_id`(복구 초대가 되찾을 계정, 새 계정 초대는 NULL) |
| `link_token` | 연결 토큰 | `token_hash`, `account_id`, `created_by`, `expires_at`. 쓰면 지우고, 지난 것은 새 토큰을 만들 때 지운다. 계정마다 마지막 10개만 살아 있다 |
| `envelope` | 행마다 마지막 봉투 | `account_id`·`row_id`(PK 둘), `seq`(계정 안에서 유일), `collection`, `key_version`, `nonce`, `ciphertext` |
| `admin_key` | 한 행 | `key_hash`, `created_at` |
| `account_limit` | 계정의 한도 하나 | `account_id`·`kind`(PK 둘), `value`. 아래 「한도」 |
| `usage_day` | 계정·기기·날짜의 이용량 | 아래 「사용량」 |
| `upstream_day` | 계정·기기·날짜·역할·업스트림·모델의 원가 | 아래 「사용량」 |

- 푸시 한 번은 트랜잭션 하나다(`BEGIN IMMEDIATE`). 쓰는 연결 하나를 잠가 쓴다 — 계정이 소수라 쓰기를 한 줄로 세워도 충분하고, 그래야 한 계정의 순번 매기기가 한 트랜잭션 안에서 끝난다. DB 일은 `spawn_blocking` 으로 돈다.
- 토큰 확인과 `/ready` 는 읽기만 하는 연결을 따로 쓴다. 큰 푸시나 사용량 쓰기가 도는 동안에도 받아쓰기의 조각이 기다리지 않는다. 상한 크기(500행 × 256 KiB)의 푸시 1.7초 동안 다른 계정의 토큰 확인은 가장 길 때 46 ms 였다(디버그 빌드, Mac 의 SSD, 한 번 잼. 연결을 나누기 전에는 0.73초).
- 콘솔의 목록과 사용량, `usage` 명령의 집계는 셋째 연결(`reports`, 읽기만)을 쓴다. 한 달을 더하는 동안 푸시도 토큰 확인도 기다리지 않는다.
- `last_seen_at` 은 쓰는 연결이 비어 있을 때만 고친다. 다른 쓰기가 도는 중이면 다음 요청이 고친다.
- 계정을 지우면 기기·봉투·연결 토큰·복구본이 함께 지워진다(외래 키 `ON DELETE CASCADE`).

### 조직 자리

`account.org_id` 는 계정이 속한 조직이다(D-99). 조직 기능이 나오기 전에는 모든 계정이 `00000000-0000-7000-8000-000000000001` 이다.

- 고르거나 보이는 화면·명령·API 가 없다. 와이어에도 나가지 않는다.
- 조직 테이블과 외래 키가 없다. 조직의 원본은 관리 서버에 둔다([D-100](../../adr/d-100-control-server-boundary.md)).
- 열에 기본값이 있어 앞 판의 서버가 만든 계정도 기본 조직에 든다. 빠뜨린 코드를 DB 가 잡지 못하므로 계정을 만드는 함수가 조직을 인자로 받는다.

### 사용량

두 가지를 나눠 센다(D-99). 합치면 폴백이 잦은 날 고객의 이용량이 두 배로 보이거나, 실패한 호출의 요금이 보이지 않는다.

| 테이블 | 한 행 | 칸 |
| --- | --- | --- |
| `usage_day`(이용량: 고객이 받은 것) | 계정·기기·날짜 | `utterances`, `gateway_requests`, `sync_requests`, `audio_ms`, 토큰 넷 |
| `upstream_day`(원가: 업스트림을 부른 것) | 계정·기기·날짜·`role`(`stt`·`llm`)·`upstream`·`model` | `calls`, `failed_calls`, `unknown_token_calls`, `audio_ms`, 토큰 넷 |

토큰 넷은 `input_tokens`·`output_tokens`(업스트림이 알린 값)와 `estimated_input_tokens`·`estimated_output_tokens`(알리지 않아 core `estimate_tokens` 로 어림한 값)다. 날짜는 UTC 의 `YYYY-MM-DD` 다.

**남기지 않는 것:** 요청이나 발화마다의 행, 시각, 앱 이름, 프로필, 언어, 글자 수, 내용. 서버 밖으로 보내지 않는다.

| 일 | 이용량 | 원가 |
| --- | --- | --- |
| 통합 처리가 결과를 냄(`raw` 로 끝난 것 포함) | 발화 1, 전사를 마친 조각의 길이, 결과로 쓴 정리 한 번의 토큰(`raw` 면 0) | 부른 업스트림마다 |
| 취소, 60초 방치, 연결 끊김, 서버가 멈춤 | 이미 전사한 조각이 있으면 발화 1과 그 길이 | 부른 업스트림마다 |
| 서버 쪽 실패(`stt_failed`·`internal`) | 없음. 기기가 그 발화를 처음부터 다시 한다 | 부른 업스트림마다 |
| 게이트웨이 요청이 답을 냄 | 요청 1, 그 길이나 토큰. 다시 보낸 요청은 알아볼 수 없어 또 센다 | 부른 업스트림마다 |
| 게이트웨이의 모든 칸이 실패 | 없음 | 부른 업스트림마다 |
| 같은 순번의 조각을 다시 받음 | 더하지 않는다 | 부르지 않는다 |
| 인증된 동기화 요청 | 동기화 요청 1(실패한 답 포함) | — |
| 준비 운전, 콘솔의 시험 | 없음 | 없음 |

원가에서 호출이 끝난 꼴에 따라 이렇게 적는다.

| 끝 | `failed_calls` | 길이와 토큰 |
| --- | --- | --- |
| 답함. 출력 검사가 버린 답도 같다 | 0 | 알린 값. 없으면 추정 |
| 답했지만 쓸 수 없음(잘림, 빈 답, 거절) | 1 | 알린 값. 없으면 아래 줄과 같다 |
| 시간 초과, 취소, 읽지 못한 답 | 1 | 길이와, 입력 토큰의 추정. 요금이 매겨졌는지 모르므로 `unknown_token_calls` 1(정리만) |
| 닿지 않음, HTTP 오류, 인증 거절 | 1 | 0. 요금이 없는 것으로 본다 |

- **길이는 업스트림에 보낸 오디오의 길이다.** 통합 처리의 조각은 Opus 프레임에 맞춰 조각마다 20 ms 안쪽으로 길다.
- **모델은 `relay.yaml` 에 적은 이름이다.** 답에 든 이름은 부를 때마다 다를 수 있어 행이 끝없이 는다.
- **받아쓰기를 막지 않는다.** `UsageRecorder`(`apps/server/src/usage.rs`)가 메모리에 합계를 모아 5초마다 한 트랜잭션으로 더한다. 쓰지 못하면 메모리에 두고 다음에 다시 쓰며, 로그에 1분에 한 번 경고한다.
- **잃는 것:** `SIGTERM` 이면 받던 요청을 마치고 열린 세션까지 적은 뒤 끝난다. 갑자기 죽으면 마지막 5초의 합계와 열린 세션의 이용량을 잃는다. 덜 세는 쪽이다.
- 13개월이 지난 행은 하루 한 번 지운다. 계정을 지우면 함께 지워진다. 릴레이 기기를 다른 계정으로 옮기면 앞의 합계는 앞 계정에 남는다.
- `usage` 명령은 DB 만 읽으므로 도는 서버의 마지막 5초가 빠진다. 표는 탭으로 가르고 칸 이름은 열 이름과 같다. `--json` 은 `{"month", "rows": [...]}` 다. `--by-device` 에서 그 계정에 지금 없는 기기는 이름이 비어 있다.

### 한도

계정마다 명령이나 콘솔의 「한도 설정」으로 정한다(D-99). **정하지 않은 한도는 보지 않는다.** 셀프호스트의 기본은 모두 「없음」이고, 그때의 동작과 응답은 한도가 생기기 전과 같다.

| 한도 | `kind`(단위) | 보는 때 | 넘으면 |
| --- | --- | --- | --- |
| 달마다 음성 시간 | `audio_ms`(밀리초) | 세션 열기, 게이트웨이 전사 | 402 `limit_exceeded` |
| 달마다 정리 토큰 | `tokens`(입력 + 출력, 추정 포함) | 정리하는 발화의 세션 열기, 게이트웨이 정리 | 402 `limit_exceeded` |
| 동시 처리 | `concurrent` | 세션 열기, 게이트웨이 | 429 `too_large` |
| 저장량 | `storage_bytes`(바이트, 명령은 MB = 100만) | 푸시 | 402 `limit_exceeded`. 통째로 거절한다 |
| 기기 수 | `devices`(해제하지 않은 기기, 릴레이 기기 포함) | 연결 코드로 새 기기 붙이기 | 402 `limit_exceeded`. 코드는 쓰지 않는다 |
| 1분 동기화 요청 | `requests_per_minute` | 동기화 주소의 토큰 확인 뒤 | 429 `rate_limited` |

- 0은 「쓰지 못함」이다.
- 바꾼 값은 도는 서버가 다음 요청부터 따른다. 서버를 다시 띄우지 않는다.
- 달은 UTC 달력의 달이다. 쓴 양은 「사용량」의 이용량이고, 아직 DB 에 쓰지 않은 메모리의 몫도 더한다.
- 받아들인 발화는 끝까지 한다. 자세한 규칙은 [모델 릴레이](relay.md) 「계정의 한도」다.
- **0.4.0 이하의 앱은 한도를 넘었다고 말해 주지 않는다.** 그 발화를 기기에서 처리하고, 음성 인식이 「원격만」이면 받아쓰기가 실패한다. 계정의 기기를 모두 그보다 새 앱으로 올린 뒤에 한도를 걸기를 권한다. 지금 앱이 보이는 것은 [모델 릴레이](relay.md) 「한도를 넘었을 때 앱」과 [동기화](sync.md) 「저장 한도를 넘었을 때」다.
- **머리말:** `Talkloft-Limit` 이 무엇을 넘었는지(`audio-month`·`tokens-month`·`storage`·`devices`·`requests-per-minute`), `Retry-After` 가 언제 풀리는지(달마다의 것과 1분 요청 수만)를 알린다. 본문의 칸은 늘리지 않는다.
- **저장량**은 봉투의 행 이름·논스·암호문의 글자 수다. DB 트리거가 `account.storage_bytes` 에 센다. 그래서 앞 판의 서버로 되돌려 도는 동안의 푸시도 빠지지 않는다.
- **저장 한도는 늘어나는 푸시만 막는다.** 받기, 지우기, 키 교체와 다시 봉하기는 된다. 한도를 낮춰도 저장된 것은 지우지 않는다.
- **지운 항목은 그대로는 저장량을 줄이지 않는다.** 앱은 지운 항목을 본문을 품은 채 지운 때를 더해 올린다. 그래서 한도를 넘은 동안에는 행 수가 늘지 않는 푸시에 행마다 64글자까지 여유를 주고, 쓴 여유를 `storage_grace` 에 적어 되풀이해 늘지 못하게 한다. 한도 안으로 돌아오면 0이 된다. 0.4.0 보다 새 앱은 늘어나는 푸시가 저장 한도에 막히면 지운 항목의 내용을 비워 자리를 낸다. 얼마나 비는지는 [동기화](sync.md) 「저장 한도를 넘었을 때」의 표다. 0.4.0 이하의 앱만 있는 계정은 스스로 자리를 비우지 못한다.
- 한 푸시에 늘어나는 행과 지우기가 섞이면 함께 거절된다. 새 앱은 그때 나눠 다시 올리고, 0.4.0 이하는 나누지 않는다.
- **기기 수:** 이미 붙어 있는 기기가 다시 붙는 것은 새 기기가 아니다. 새 계정의 첫 기기, 복구 초대, 운영자가 만드는 릴레이 기기는 막지 않는다.
- **1분 요청 수:** 첫 동기화는 짧은 때에 요청이 몰린다(1년 기록이면 푸시 81번). 300 이상을 권한다. 릴레이의 요청은 세지 않는다 — 받아들인 발화의 조각을 막지 않기 위해서다.
- 모르는 `kind` 는 건너뛴다. 앞 판의 서버로 되돌리면 그 서버가 모르는 한도는 지켜지지 않는다.

### 늘 걸리는 보호

한도를 정하지 않아도 걸린다. 정상 사용이 닿지 않는 값이고 모두 판단값이다(`apps/sync-server/src/guard.rs`).

| 보호 | 값 | 닿으면 |
| --- | --- | --- |
| 함께 읽는 푸시 본문 | 4 MiB 이하는 합쳐 32 MiB, 그보다 큰 것은 합쳐 약 129 MiB(가장 큰 푸시 하나) | 자리가 날 때까지 기다린다 |
| 한 계정이 함께 올리는 푸시 | 4 | 기다린다 |
| 위의 기다림 | 25초 | 429 `rate_limited`, `Retry-After: 30` |
| 푸시 본문을 받는 시간 | 60초(앱의 요청 제한과 같다) | 400 `bad_request` |
| 풀 한 쪽의 봉투 | 16 MiB | 쪽을 나누고 `has_more` 로 알린다 |
| 연결 코드의 조회 | 함께 2개. 쓸 수 없는 코드는 DB 를 쓰지 않고 거절한다 | 10초까지 기다리고 429 `rate_limited` |
| 살아 있는 연결 토큰 | 계정마다 10 | 가장 오래된 것이 무효가 된다 |
| 주소마다의 연결 시도 | 1분 30번. **`TRUST_PROXY` 가 있을 때만** 센다 | 429 `rate_limited` |

- 꽉 찬 푸시(500행)도 기록이면 약 0.5 MB 다. 큰 자리는 행마다 8 KB 가 넘는 푸시만 쓴다.
- `TRUST_PROXY` 가 없으면 주소를 세지 않는다. 프록시 뒤에서는 모든 사용자가 프록시의 주소 하나로 보여 함께 막힌다. IPv6 은 /64 로 센다.
- 상태는 메모리에만 있다. 서버를 다시 띄우면 처음부터 센다.

### 판 올리기

DB 의 판은 SQLite 의 `user_version` 이고 마이그레이션의 수와 같다.

| 부르는 것 | 옛 판이나 없는 DB | 같은 판 | 더 새 판 |
| --- | --- | --- | --- |
| `serve` 와 관리 명령 | 판을 올린다 | 연다 | 경고를 남기고 그대로 쓴다 |
| 위에서 `MIGRATE_ON_START=false` | 거절하고 `migrate` 를 알린다. 파일을 만들지 않는다 | 연다 | 위와 같다 |
| `migrate` | 판을 올린다 | 할 일이 없다고 알린다 | 거절한다 |
| `migrate status` | 남은 수를 보인다 | 보인다 | 보인다 |

- **더 새 판의 DB 를 쓰는 까닭:** 이미지를 바로 앞 릴리스로 되돌릴 수 있어야 한다. `server.db` 는 백업에서 되돌리지 않으므로(아래 「백업과 되돌리기」) 이 길뿐이다. 두 릴리스 넘게 되돌리는 것은 약속하지 않는다.
- **마이그레이션은 더하기만 한다.** 새 열은 기본값이 있거나 비울 수 있어야 한다. 앞 릴리스의 서버가 그 열을 모른 채 행을 만든다.
- 서버가 쓰는 테이블과 열이 새 DB 에 모두 있는지 열 때 본다(`USED_COLUMNS`). 하나라도 없으면 시작하지 않는다.
- 이 규칙이 없던 서버(통합 서버의 첫 개발판)는 더 새 판의 DB 로 뜨지 못한다.

### 기기의 종류와 릴레이

- **기기 토큰 하나로 동기화와 릴레이를 모두 쓴다.** 릴레이는 해제하지 않은 기기이고 계정의 `relay_enabled` 가 참일 때만 받는다. 아니면 401이다.
- 기기를 해제하면 그 토큰은 다음 요청부터 401이다. 이미 열린 릴레이 세션의 다음 조각도 같다.
- `relay` 기기는 동기화 주소에서 401이다. 운영자가 `device create` 로 만든다. 동기화 키를 가진 적이 없어 해제해도 키 교체 권유에 세지 않는다.
- `relay` 기기는 앱의 기기 목록(`/v1/devices`)에도 보이고 앱에서 해제할 수 있다. 와이어에 종류 칸이 없어 서버가 이름 뒤에 ` · relay` 를 붙여 보낸다.
- `relay` 기기가 있는 계정에 같은 기기 ID 로 동기화를 연결하면 그 기기는 `full` 이 된다.
- 릴레이 세션의 주인과 세션 상한은 계정 ID 와 기기 ID 를 함께 본다. 기기 ID 는 기기가 보내는 값이라 계정 안에서만 유일하다.

## 옛 서버 둘에서 옮기기

`talkloft-server import-legacy --sync-data <폴더> --relay-data <폴더> --relay-config <파일>` 이 빈 데이터 폴더(`--data-dir`)로 옮긴다. 옛 이름 `migrate --sync-data …` 도 같은 일을 한다. 셋은 저마다 선택이고 하나는 있어야 한다. 원본은 읽기만 한다.

| 원본 | 옮긴 뒤 |
| --- | --- |
| `sync.db` | `server.db` 로 판을 올린다. 계정·기기·순번·봉투가 그대로다. 계정 이름은 그 계정을 만든 초대의 메모, 없으면 계정 ID 앞 8자 |
| `relay.db` | 토큰 해시를 새 계정 「가져온 릴레이 기기」(릴레이 허용)의 `relay` 기기로. 기기는 다시 연결하지 않는다. 토큰이 0개면 계정을 만들지 않는다 |
| `relay.yaml` | `relay/relay.yaml` 로 복사. 여기서 읽지 못하는 `env:`·`file:` 참조를 알린다 — 새 컨테이너에도 같은 변수와 파일이 있어야 한다 |

- **옛 서버를 멈춘 뒤 옮기고, 새 서버를 쓴 뒤에는 옛 서버로 돌아가지 않는다.** 순번이 되감긴다(아래 「백업과 되돌리기」).
- **옮긴 동기화 계정의 릴레이는 꺼져 있다.** `account relay <id> on` 으로 켠다. 운영자의 클라우드 요금이 드는 길을 말없이 열지 않는다.
- **옮기기 전에 만들고 쓰지 않은 초대는 릴레이가 꺼진 계정을 만든다.** 새 초대를 만들거나 연결 뒤에 `account relay <id> on` 을 한다.
- 모든 일은 대상 안의 임시 폴더 `.migrate-*`(0700)에서 하고 끝까지 성공한 뒤에만 이름을 바꿔 놓는다. 프로세스가 죽으면 그 폴더(토큰 해시·봉투의 사본)가 남는다. `server.db` 가 없으면 서버가 뜨지 않으니 다른 `import-legacy` 가 돌지 않는지 보고 폴더를 비운 뒤 다시 옮긴다. 앞선 실행이 남긴 폴더가 있는 대상에 옮기기가 성공하면 `import-legacy` 가 그 폴더를 알려 주므로 지운다.

### 거절하는 것

아래는 대상에 아무것도 놓지 않고 실패한다.

| 거절 | 까닭 |
| --- | --- |
| 대상에 `server.db`(`-wal`·`-shm`)·`sync.db`·`relay.db`·`relay/relay.yaml` 이 있다 | 쓰는 폴더를 덮지 않는다. 두 번 돌려도 바뀌지 않는다 |
| 대상이 원본 데이터 폴더이거나 그 안이다. `relay.yaml` 이 든 폴더와 같다 | 원본 폴더에 파일이 생긴다 |
| 원본 파일이 없다. `sync.db` 판이 1·2 가 아니다. `relay.db` 판이 1 이 아니다. DB 가 손상됐다 | 빈 서버나 반쯤 옮긴 서버를 만들지 않는다 |
| `relay.yaml` 이 틀렸다 | 고치거나 `--relay-config` 를 뺀다 |
| 옛 서버가 원본을 쥐고 있다(`the old server is still running (<경로> is in use)`) | 도는 원본의 사본은 행을 잃는다 |

도는 원본은 두 가지로 알아본다. SQLite 의 공유 잠금을 묻고(unix), 복사한 뒤 DB 와 `-wal` 을 원본과 바이트로 다시 견준다. 잠금이 보이지 않는 조합에서는 견주기만 남아, 견준 뒤에 옛 서버가 쓴 행은 잃는다. **그러니 옛 서버를 먼저 멈춘다.** 컨테이너 사이에서 잠금이 보이는 범위는 아래 「배포」 「컨테이너에서 옮기기」.

### 기기에 저장된 옛 주소

기기는 다시 연결하지 않으므로 옛 주소가 계속 통해야 한다. 앞단(리버스 프록시, Tailscale)의 두 주소를 모두 새 8787 로 잇거나, 직접 연 포트라면 옛 릴레이 포트를 함께 연다(compose 의 `ports` 에 `"<여는 주소>:8790:8787"`).

## 배포

이미지는 `talkloft-server` 하나다(`apps/server/Dockerfile`, 빌드 맥락은 저장소 뿌리). Node 단계가 콘솔 화면을 빌드해 실행 파일에 넣는다. `debian:trixie-slim` 위의 glibc 동적 링크 실행 파일이고, 비루트 사용자(uid 10001), `/data` 볼륨, 루트 인증서(클라우드 업스트림의 https), 포트 8787(8788 은 콘솔 몫), `HEALTHCHECK` 는 `talkloft-server health` 다. compose 는 멈출 때 40초를 기다린다(`stop_grace_period`) — `finish` 하나가 30초까지 걸릴 수 있다. GPU 는 필요 없지만 오디오 길을 줄이려면 추론 서버와 같은 기계·망에 둔다.

`apps/server/compose.yaml` 이 예시다(서비스 `server`, 볼륨 `data`). 서버마다 다른 값은 `.env` 에 넣는다(`apps/server/.env.example`). 콘솔의 `TALKLOFT_ADMIN_LISTEN`·`TALKLOFT_ADMIN_PUBLIC_URL` 도 `.env` 에서 받는다(빈 값이면 꺼짐). `TALKLOFT_ADMIN_BIND` 는 서버가 읽지 않는 compose 전용 값으로, 호스트에서 8788 을 여는 주소다(기본 `127.0.0.1`). 공개 주소 `PUBLIC_URL` 은 기본이 빈 값이라, 넣지 않으면 초대 링크와 릴레이 기기의 연결 링크·QR 이 나오지 않는다. `relay.yaml` 을 볼륨에 넣는 명령은 compose 파일 머리에 있다. 넣은 파일은 호스트의 권한과 소유자를 그대로 가지므로 uid 10001 이 읽을 수 있어야 한다(0644). 호스트 파일을 `/data/relay/relay.yaml` 에 읽기 전용으로 붙여도 되는데, 그때 도커가 만드는 `/data/relay` 는 root 소유라 서버는 권한을 바꾸지 못했다고 로그에 남기고 설정을 읽는다.

**TLS:** 서버는 HTTP 로만 듣는다. compose 예시는 포트를 `127.0.0.1` 에만 연다. 다른 기기에 직접 열 때는 `TALKLOFT_BIND` 에 이 기계의 사설망(Tailscale) 주소를 넣거나, 앞에 리버스 프록시 + HTTPS 를 둔다.

### 컨테이너에서 옮기기

새 서버를 처음 올리기 전에 옛 볼륨을 읽기 전용으로 붙여 옮긴다. 올린 뒤에는 `server.db` 가 있어 거절된다. 옛 볼륨 이름은 `docker volume ls` 로 본다. `apps/server` 에서:

```sh
# 옛 컨테이너를 멈추고 지운다. -v 는 쓰지 않는다 — 옮길 원본 볼륨이 지워진다.
docker compose -p sync-server down --remove-orphans
docker compose run --rm --build \
  -v <옛 동기화 볼륨>:/old/sync:ro \
  -v <옛 릴레이 볼륨>:/old/relay:ro \
  -v <relay.yaml 의 절대 경로>:/old/relay.yaml:ro \
  server import-legacy --sync-data /old/sync --relay-data /old/relay --relay-config /old/relay.yaml
docker compose up -d
```

`sync-server` 는 옛 compose 의 프로젝트 이름(그 파일이 있던 폴더 이름)이다. 다른 이름으로 올렸으면 `docker compose ls -a` 에서 보고 `-p` 를 바꾼다.

옛 서버 컨테이너가 도는 동안 `import-legacy` 를 돌리면 다른 컨테이너에서도 잠금이 보여 거절한다. 리눅스 VM 의 도커(colima, virtiofs)에서 이름 있는 볼륨과 호스트 폴더 마운트 둘 다, 원본을 읽기·쓰기와 `:ro` 어느 쪽으로 붙여도 그렇다. 다시 재는 방법: 한 컨테이너가 2판 `sync.db` 를 WAL 로 연 채 두고, 같은 자리를 붙인 이미지 컨테이너에서 `import-legacy --sync-data` 를 돌려 `is in use` 가 나오는지 본다. 그 밖의 조합(Docker Desktop, NFS 같은 네트워크 파일 시스템)은 확인하지 않았다.

## 로그

표준 출력으로 내고 터미널일 때만 색을 쓴다. 내용 디버그 모드는 없다. 받아쓴 글·오디오·API 키·토큰·초대 코드·링크·기기와 계정의 이름은 남기지 않는다.

- 시작 때 듣는 주소, 데이터 폴더, 켜진 역할. `relay.yaml` 을 읽은 결과.
- 동기화 요청마다 한 줄: 방법, 요청 종류(경로 틀, 예: `/invite/{code}`. 주소 자체는 코드가 들 수 있어 남기지 않는다), HTTP 상태, 요청·응답 크기, 계정·기기 ID, 오류 종류, 걸린 시간. 요청 본문·머리말·`row_id`·컬렉션은 남기지 않는다. 성공한 `/healthz` 는 남기지 않는다.
- 릴레이의 줄은 [모델 릴레이](relay.md) 「로그」.
- 콘솔에서 한 일마다 한 줄(대상 `talkloft_server::admin`): 때, 한 일, 대상 ID, 결과. 로그인·실패한 로그인·로그아웃도 남긴다. 관리자 키·쿠키 값·`Origin`·`Host` 는 남기지 않는다.

## 백업과 되돌리기

데이터 볼륨 하나에 `server.db` 와 `relay/` 가 있다. `server.db.lock` 은 DB 를 여는 동안만 쥐는 잠금 파일이다(서버와 명령이 동시에 마이그레이션하지 않게 한다). 비어 있고 지워도 된다.

- **`server.db` 를 백업·스냅숏에서 되돌리지 않는다.** 볼륨 스냅숏·VM 스냅숏·NAS 의 자동 스냅숏으로 되돌리는 것도 같다. 서버의 순번은 계정마다 늘기만 한다고 기기가 믿는다. 옛 사본으로 되돌린 서버는 기기들이 이미 받은 순번을 다시 매기므로, 기기는 그 사이의 행을 받지 못하고 그 행들의 푸시는 거절만 이어진다(클라이언트는 되감긴 서버를 알아보고 처음부터 다시 받는다 — [동기화](sync.md) 「되감긴 서버」. 그래도 알아보기 전까지의 풀은 행을 놓칠 수 있고 정직한 복원만 다룬다). 서버 데이터를 잃었거나 되돌렸으면 그 계정을 지우고(`account delete`) 새 초대로 다시 연결한다. 기기마다 로컬 값이 그대로 있어 첫 동기화가 합친다(D-71 「동기화는 백업이 아니다」). 되돌리면 그 뒤에 한 기기 해제와 릴레이 끄기도 되살아난다.
- 서버를 옮길 때는 서버를 멈추고 데이터 폴더를 그대로(`server.db` 와 `-wal`·`-shm`, `relay/`) 옮긴다.

## 알려진 한계

초대한 사람끼리 쓰는 지금은 두고, 공개 가입을 받는 단계에서 푼다.

- **풀의 응답을 함께 내보내는 양에는 상한이 없다.** 쪽 하나가 16 MiB 를 넘지 않을 뿐이다. 계정마다 줄이려면 1분 요청 수를 정한다.
- **동시 처리 한도를 정하지 않은 계정은 릴레이 세션을 모두 쥘 수 있다.** 그런 계정에는 전체 32개, 기기당 4개의 상한뿐이다. 한 계정의 기기 8대가 4개씩 열면 다른 계정의 세션 열기는 429 `too_large` 다. 계정의 `full` 기기는 연결 링크로 기기를 스스로 늘릴 수 있다. 기기 수 한도로 함께 묶는다.

## 시험

`scripts/check-server-image.sh` 는 이미지를 Dockerfile 그대로 빌드해 띄우고 상태 주소와 명령, 정상 종료를 본다. CI 의 Linux 잡이 amd64 로 돌린다.

`apps/server/tests/` 가 띄운 서버로 본다. 옛 두 서버의 통합 시험이 여기 있다.

| 파일 | 보는 것 |
| --- | --- |
| `admin_login.rs` | 콘솔의 요청 검사, 로그인 만료, 개요, 콘솔 포트 열기, 화면 파일의 응답 머리 |
| `admin_relay.rs` | 콘솔의 릴레이 API(읽기·저장·되돌리기·시험), 응답·로그에 비밀이 없는지 |
| `relay_store.rs` | `relay.yaml` 저장·되돌리기, 키 파일. 저장 단계마다의 실패는 `src/relay_store/save/tests.rs` |
| `device.rs` | 한 포트의 경로 가르기, 토큰 하나, 릴레이 기기의 동기화 401, 역할 |
| `startup.rs` | 옛 데이터 폴더 거절, 틀린 `relay.yaml`, 다시 읽기 실패, 릴레이 폴더 권한 |
| `cli.rs` | 명령, `SIGHUP` |
| `relay_limits.rs` | 릴레이 한도: 열린 세션, 게이트웨이, 동시 처리, 머리말. 규칙의 경계는 `apps/relay/src/limits/tests.rs` |
| `sync_limits.rs` | 동기화 한도와 늘 걸리는 보호. 메모리 서버와 같은 답인지. 자리와 주소의 규칙은 `apps/sync-server/src/guard/tests.rs` |
| `usage.rs` | 이용량과 원가: 폴백, 잘림, 출력 검사, 시간 초과, 취소, 방치, 끊김, 다시 보내기, 토큰 없음, 게이트웨이. DB 를 쓰지 못하는 동안의 받아쓰기. 종료와 갑자기 죽음은 `cli.rs` |
| `migrate.rs` | 옛 서버 둘에서 옮긴 뒤 옛 토큰, 거절 조건, 원본이 그대로인지 |
| `sync_http.rs`·`sync_host.rs`·`sync_key_rotation.rs`·`sync_log.rs` | [동기화](sync.md) 「시험」 |
| `relay_http.rs`·`relay_pipeline.rs`·`relay_log.rs`·`relay_config_log.rs` | [모델 릴레이](relay.md) 「릴레이 서버」 |
