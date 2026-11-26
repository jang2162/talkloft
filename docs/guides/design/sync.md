# 동기화 클라이언트와 프로토콜 (D-71)

- 상태: 확정 (2026-11-26). 작업 A 구현(`talkloft-sync-proto`, `talkloft-sync`, 설정 DB 2판, [판단 기록](../../superpowers/reports/2026-11-26-sync-a.md)). 서버(작업 B)·runtime 연결·CLI·화면(작업 C)은 아직이다.
- 관련 결정: [D-71](../../adr/d-71-self-hosted-sync.md)(이 문서의 결정), [D-27 설정 저장](../../adr/d-27-settings-store.md), [D-21 크레이트](../../adr/d-21-workspace.md), [저장소](storage.md) 「설정 DB」, [설정](config.md), [배포](distribution.md) 「버전과 호환」

한 사람이 여러 기기에서 같은 프로필·사전·프롬프트 사용자 층으로 받아쓰도록, 설정 DB 의 행을 사용자가 띄운 서버를 거쳐 암호문으로 주고받는다. 서버는 내용도 행의 이름도 모르고 순서만 지킨다. 합치는 일은 기기가 하고, 모든 기기가 같은 규칙(행 단위 마지막 수정 우선)으로 같은 답을 낸다. 무엇을 왜 동기화하는지, 계정·연결·화면은 D-71 이 정하고 이 문서는 그 아래의 모양(테이블, 키, 봉투, 와이어, 한 번의 동기화)을 정한다.

## 크레이트와 할 일

| 크레이트 | 담는 것 | 작업 |
| --- | --- | --- |
| `talkloft-sync-proto` | 와이어 타입(`Envelope`, 푸시·풀 요청과 응답, `WrappedKey`), `PROTOCOL_VERSION`, `MAX_ROWS_PER_REQUEST`. serde 만 쓴다 | A |
| `talkloft-sync` | 동기화 키·하위 키·복구본(`key`), 봉투(`envelope`), 충돌 규칙(`merge`), 몫(`Scope`), 한 번의 동기화(`SyncClient`), 전송 trait(`Transport`)과 메모리 서버(`MemoryServer`) | A. HTTP 전송(reqwest)은 C |
| `talkloft-store` | 설정 DB 2판: `updated_by`, 동기화 상태 표, 로컬 쓰기 시각 규칙, 받은 판 쓰기(`put_received`), 톰스톤까지 읽기(`rows`) | A |
| `talkloft-host` | OS 를 모르는 몫([D-72](../../adr/d-72-android-ffi-boundary.md)): 진입점 `sync_now`, 받은 값의 검증(`ApplyGate` 구현)과 쓰기 경로로 얹기·보류, 변경 기록 `sync`, 키·토큰을 `SecretStore` 로 읽기. 자리는 [저장소와 크레이트 구조](workspace.md) 「host 에 들어올 것」 | C |
| `talkloft-runtime` | 언제 돌릴지(데스크톱 타이머), keyring 의 키·토큰 | C |
| `apps/sync-server` | 아래 「서버 규칙」의 HTTP·SQLite 구현 | B |

모델 릴레이(`talkloft-relay`, [D-74](../../adr/d-74-model-relay-and-integrated-pipeline.md))는 동기화 기기가 아니고 동기화 키를 받지 않는다. 통합 처리에 필요한 프로필·사전은 기기가 세션마다 설정 묶음으로 싣는다 — 동기화 서버와 릴레이 사이에는 연결이 없다.

`talkloft-sync` 는 core 를 모르고 타이머가 없다. 플랫폼 기능은 trait 으로 받는다: 지금 시각(`Clock`), 암호용 난수(`RandomSource`). 키와 기기 토큰은 호스트가 보안 저장소에서 꺼내 넘기므로 비밀 저장 trait 은 이 크레이트에 없다. D-71 표는 `sync` 가 `config` 에도 의존한다고 적지만 작업 A 는 config 를 쓰지 않아 의존을 두지 않았다. 받은 값 검증을 이 크레이트에 들일 때 더한다.

## 몫과 컬렉션

봉투의 `collection` 은 설정 DB 테이블 이름이다. 몫은 화면에서 켜고 끄는 단위이고, 문서 행은 이름으로 몫이 갈린다.

| 몫 (`sync_scope.scope`) | 컬렉션과 키 | 처음 켰을 때 |
| --- | --- | --- |
| `profiles` | `profile` 전부, `settings_document` 의 `profiles` | 켜짐 |
| `dictionary` | `vocabulary_term`·`replacement` 전부 | 켜짐 |
| `prompts` | `settings_document` 의 `prompt_rules`·`prompt_styles`·`prompt_examples` | 켜짐 |

- 문서 `config`(기기 설정, 제공자 정의 포함)와 모르는 문서 이름은 어느 몫에도 들지 않아 올리지도 얹지도 않는다.
- [D-76](../../adr/d-76-language-packs.md)의 문서 행 `language`(받아쓰기 언어 선택과 팩 항목 끄기)는 사전 몫으로 동기화한다고 정했다. 그 행을 더하는 D-76 작업이 `Scope::of` 에서 `language` 를 `dictionary` 에 넣는다. 그 전까지는 모르는 문서 이름이라 동기화하지 않는다. `language_pack` 표는 동기화하지 않는다.
- 받아쓰기 기록 몫(작업 D)은 기록 DB 의 것이라 아직 없다. 컬렉션을 더하는 판은 그 판으로 올릴 때 받은 순번을 0으로 되돌려 서버의 행을 처음부터 받는다(그 전 판은 모르는 컬렉션을 건너뛰고 순번만 올렸다).

## 설정 DB (2판)

1판에서 2판으로 올리는 마이그레이션(`0002_sync.sql`)은 다른 판 올리기와 같이 그 전에 `settings.db.bak-1` 을 만든다([배포](distribution.md) 「버전과 호환」).

- 항목·문서 행에 `updated_by`(그 행을 마지막으로 쓴 기기)를 더한다. `device_id` 는 처음 만든 기기이고 바꾸지 않는다. 1판 행은 이 기기에서만 쓰였으므로 `device_id` 로 채운다.
- 이 기기의 동기화 상태 표 셋을 더한다. 동기화하지 않고 「연결 끊기」(`disconnect`)가 통째로 지운다. 행을 실제로 지우므로 `deleted_at` 이 없다(규칙 14 의 예외, `settings_change` 와 같다).

| 테이블 | 한 행 | 열 |
| --- | --- | --- |
| `sync_state` | 연결 하나(많아야 한 행) | `server_url`, `account_id`, `device_id`, `pull_seq`(마지막으로 받은 서버 순번), `created_at`, `updated_at`. 기기 토큰과 동기화 키는 OS 보안 저장소에만 둔다 |
| `sync_row` | 서버와 맞춘 행 하나 | `collection`, `key`(PK 둘), `server_seq`(서버가 그 행에 매긴 순번), `synced_updated_at`·`synced_updated_by`(그때의 판) |
| `sync_scope` | 몫 하나 | `scope` PK, `enabled`, `held_reason`(보류 사유 JSON, 없으면 보류 아님), `held_from_seq`, `updated_at`. 행이 없는 몫은 위 표의 기본값이다 |

- **올리지 못한 변경**은 따로 표시하지 않는다. 로컬 행의 `(updated_at, updated_by)` 가 `sync_row` 의 판과 다르거나 `sync_row` 가 없으면 올릴 행이다(`talkloft_sync::pending`). 그래서 설정 쓰기 경로는 동기화를 몰라도 된다.
- **로컬 쓰기 시각:** 한 쓰기 트랜잭션의 시각은 `max(지금, 이 트랜잭션이 실제로 고친 행들의 고치기 전 updated_at 중 가장 큰 값 + 1)` 하나다. 행을 쓰는 순간에는 어느 행을 고칠지 다 알 수 없으므로, 고친 행과 그 전 시각을 모아 두었다가 커밋 직전에 그 행들의 `updated_at`(새 행이면 `created_at`, 톰스톤이면 `deleted_at` 도)을 그 시각으로 맞춘다(`SettingsWrite::settle_time`). 값이 그대로인 넣기는 고친 행이 아니라 시각을 끌어올리지 않는다. 이 규칙 덕에 같은 행의 두 판이 같은 `(updated_at, updated_by)` 를 갖는 일이 없다 — 판이 같으면 내용도 같다.
- **받은 판 쓰기**(`SettingsWrite::put_received`)는 받은 `updated_at`·`updated_by`·`deleted_at`·`position`·`body` 를 그대로 쓴다. 위 시각 맞추기에 들지 않는다. 행이 없으면 `created_at`·`device_id` 를 받은 판의 시각·기기로 만든다(봉투에 처음 만든 때가 없다). 받은 `position` 이 `position_between` 의 꼴이 아니면 쓰지 않는다.
- 판 시험은 `store::settings::sync::tests`(1판에서 올리기·백업, 시각 규칙, 받은 판 쓰기, 상태 표)에 있다.

## 키

```mermaid
flowchart LR
    key["동기화 키<br/>32바이트 무작위, 판 1"] -->|HKDF-SHA256| enc["암호화 하위 키"]
    key -->|HKDF-SHA256| mac["HMAC 하위 키"]
    pass["복구 암호문구<br/>NFC, 12자 이상"] -->|"Argon2id<br/>64 MiB · 3회 · 병렬 1"| kek["감싸기 키"]
    kek -->|XChaCha20-Poly1305| wrapped["WrappedKey<br/>(서버에 보관)"]
    key --> wrapped
```

- 동기화 키는 계정마다 하나, 첫 기기가 `SyncKey::generate` 로 만든다. 판(`version`)은 1부터이고 봉투에 실린다(키 교체, 작업 F).
- 하위 키: `HKDF-SHA256(salt = "talkloft-sync", ikm = 동기화 키)` 에서 `info = "talkloft-sync/v1/envelope-encryption"` 으로 암호화 키, `"talkloft-sync/v1/row-id-hmac"` 으로 HMAC 키를 32바이트씩 만든다.
- 행 이름(`row_id`): `HMAC-SHA256(HMAC 키, 칸(컬렉션) ‖ 칸(자연 키))` 의 base64url(채움 없음). 「칸」은 4바이트 빅엔디언 길이 + 바이트다(아래 연관 데이터도 같다) — 구분 문자를 쓰면 키에 그 문자가 있을 때 두 묶음이 같은 바이트가 된다.
- **복구본:** 복구 암호문구를 NFC 로 정규화하고(입력기마다 정규형이 달라도 같은 키) 12자(유니코드 스칼라) 이상인지 본다. 솔트 16바이트로 Argon2id(m = 65536 KiB, t = 3, p = 1, 출력 32바이트) 해 감싸기 키를 만들고, 동기화 키를 XChaCha20-Poly1305 로 잠근다. 연관 데이터는 `칸("talkloft-sync/v1/recovery") ‖ 칸(계정 ID) ‖ 칸(키 판 4바이트)`. 결과는 `WrappedKey`(`format` 1, `kdf` `"argon2id"`, 매개변수, 솔트·논스·암호문)다. 열 때는 실린 매개변수를 쓰므로 나중에 기본값을 올려도 옛 복구본이 열린다. 서버가 준 매개변수로 기기를 멈추지 못하게 메모리 1 GiB·반복 64·병렬 16 을 넘으면 열지 않는다.
- 매개변수의 근거: RFC 9106 의 메모리 제약 권장(64 MiB, 3회)을 병렬 1로 쓴다. 감싸기와 열기는 연결 흐름과 복구에서 한 번씩만 돈다. 저사양 Android 에서 걸리는 시간은 D-71 「확인할 것」으로 잰다. 길이 하한 12자는 서버의 감싼 사본을 오프라인으로 맞춰 보는 공격을 Argon2id 비용과 함께 막는 선이다 — 연결 화면은 낱말 네댓 개를 권한다.

## 봉투

```text
평문 (JSON)   {collection, key, updated_at, updated_by, deleted_at, position, body, schema}
연관 데이터   칸("talkloft-sync/v1/row") ‖ 칸(계정 ID) ‖ 칸(컬렉션) ‖ 칸(row_id) ‖ 칸(키 판 4바이트)
암호          XChaCha20-Poly1305, 논스 24바이트 무작위
와이어        {row_id, collection, key_version, nonce(base64), ciphertext(base64)}
```

- 평문은 행 하나다. 테이블에 없는 열은 `null` 이다(문서 행의 `position`, 용어의 `body`). `body` 는 설정 DB `body` 열의 JSON 문자열 그대로, `schema` 는 쓴 앱의 설정 DB 스키마 판이다.
- D-71 은 연관 데이터에 「몫 이름」을 넣는다고 적었다. 문서 행은 몫이 키(문서 이름)로 갈려 서버가 볼 수 있는 자리에 몫을 두면 그만큼 더 알리게 되므로, 컬렉션(테이블 이름)을 넣는다. 서버가 봉투를 다른 계정·다른 컬렉션·다른 행 자리로 옮기면 열리지 않는다는 뜻은 같다.
- **열 때의 순서**(`envelope::open`): 키 판이 이 기기 것인지 → 복호화(실패면 `Undecryptable`) → 평문에서 `schema` 만 먼저 읽어 이 앱보다 새 판이면 나머지를 읽지 않고 `NewerSchema` → 전체를 읽고 평문의 컬렉션·키로 만든 행 이름이 봉투의 것과 같은지(다르면 `Malformed`, 키를 가진 쪽이 다른 행의 평문을 이 자리에 잠근 것) → 모르는 컬렉션이면 `UnknownCollection`(건너뜀) → 열 모양(`position`·`body` 유무)이 테이블과 맞는지.

## 충돌 규칙

```mermaid
flowchart TD
    r[받은 판 R] --> l{이 기기에<br/>그 행이 있나}
    l -->|없음| take[R 로 바꾼다]
    l -->|있음 L| c{"(updated_at, updated_by)<br/>R 과 L 비교"}
    c -->|R 이 나중| take2["R 로 바꾼다<br/>L 이 올리지 못한 다른 값이면 「진 변경」에 센다"]
    c -->|같음| same[그대로]
    c -->|L 이 나중| keep[그대로, 다음 푸시가 L 을 올린다]
```

- 비교는 `merge::compare`: 시각이 크면 나중, 같으면 기기 ID 가 큰 쪽. 기기 ID 는 ULID 라 값 순서와 글자 순서가 같다.
- 지우기도 한 판이다. 톰스톤이 나중이면 지워지고, 지운 뒤 다른 기기가 같은 키를 다시 더했으면 되살아난다.
- 「진 변경」(`PullReport::overwritten`)은 로컬 판이 `sync_row` 의 판과 다르고(올리지 못했고) 받은 판과 내용(지워짐 여부·`position`·`body`)도 다를 때만 센다. 「동기화」 화면의 「다른 기기의 더 나중 값으로 바뀜」이 이 수다.
- `position` 은 받은 그대로 둔다. 같은 값이 생겨도 읽는 순서 `(position, 키)` 가 정해져 있다. 사람이 같은 값의 두 이웃 사이에 넣을 때 그 구간을 새로 매기는 일은 설정 쓰기 경로(runtime `settings::rows`)의 몫이다(작업 C, 지금은 `position_between` 이 같은 두 값 사이를 거부한다).

## 프로토콜

HTTPS 위의 JSON 이다. 요청과 응답마다 `protocol`(지금 1)을 싣고, 모르는 판은 서로 거절한다. 한 요청의 행·한 쪽의 행은 `MAX_ROWS_PER_REQUEST`(500)개까지다. 주소·인증 머리말·오류 본문은 작업 B 가 정한다.

| 요청 | 본문 | 응답 |
| --- | --- | --- |
| 푸시 | `{protocol, rows: [{base_seq, envelope}]}` | `{protocol, accepted: [{row_id, seq}], rejected: [{row_id, current_seq}]}` |
| 풀 | `{protocol, since, limit}` | `{protocol, rows: [{seq, envelope}], has_more}` |

### 서버 규칙

`MemoryServer` 가 이 규칙의 정본 구현이고, 작업 B 의 서버는 같은 시험을 통과해야 한다.

- 계정마다 순번 하나가 1부터 늘어난다. 0 은 「아무것도 받지 않음」이다.
- 행(`row_id`)마다 마지막으로 받은 봉투 하나만 둔다. 덮인 옛 순번은 풀에 다시 오지 않는다.
- 푸시는 행마다 따로 판정한다. 그 행의 지금 순번이 `base_seq` 와 같을 때(없는 행은 `base_seq` 가 `null` 일 때)만 받고 새 순번을 매긴다. 다르면 그 행만 거절하고 지금 순번을 알린다(행 단위 비교 후 교체).
- 풀은 `since` 보다 큰 순번의 행을 순번 오름차순으로 `limit` 개까지 주고, 더 있으면 `has_more`.

이 규칙과 위 충돌 규칙이 함께 서버의 상태를 늘 「모든 기기가 합친 결과」로 둔다: 기기는 서버 판을 받아 합친 뒤에만 올릴 수 있고(그렇지 않으면 거절), 합친 결과가 서버 판과 다르면 그것은 더 나중 판이다. 그래서 행마다 서버 판은 판 순서로만 커지고, 새 기기는 서버의 지금 상태만 받으면 된다.

## 한 번의 동기화

```mermaid
sequenceDiagram
    participant H as 호스트(runtime·Android)
    participant C as SyncClient
    participant DB as 설정 DB
    participant S as 서버
    H->>C: sync_now(store, transport, gate)
    C->>S: 풀(since = pull_seq) … has_more 동안
    S-->>C: 봉투들
    C->>C: 열기 → 몫별로 나누기
    loop 켜져 있고 이번에 보류가 아닌 몫마다
        C->>DB: 쓰기 트랜잭션: 합치기·put_received·sync_row
        C->>H: gate.check(몫, 트랜잭션)
        alt 통과
            C->>DB: 커밋
        else 거부
            C->>DB: 롤백, 보류로 적음
        end
    end
    C->>DB: pull_seq, 보류 적기
    C->>S: 푸시(올리지 못한 행, base_seq = sync_row.server_seq)
    S-->>C: 받음·거절
    C->>DB: 받은 행의 sync_row
    opt 거절이 있으면(이어서 세 번까지)
        C->>S: 풀 → 푸시
    end
```

- 풀의 쪽은 순번이 `since` 보다 크고 쪽 안에서 오름차순이어야 한다. 아니면 `TransportError::Server` 로 멈추고 아무것도 적지 않는다 — 순번이 늘지 않는 쪽을 `has_more` 로 계속 주는 서버 하나에 풀이 끝나지 않고 메모리를 먹지 않게 한다(클라이언트에 타이머가 없다).
- 몫마다 한 트랜잭션이다. 몫 안의 참조(프로필 `default` ↔ 프로필 행)가 반쯤 들어오지 않게 몫 단위로 얹고 몫 단위로 보류한다.
- 풀은 이 기기가 받은 판이든 이 기기 판이 이기든 그 행의 `sync_row` 를 받은 순번·받은 판으로 적는다. 이 기기 판이 이겼으면 그 판이 `sync_row` 와 달라 다음 푸시에 오른다.
- 푸시는 켜져 있고 보류가 아닌 몫의 올리지 못한 행(톰스톤 포함)을 올린다. 받은 행은 보낸 판으로 `sync_row` 를 적는다 — 보내는 사이에 이 기기에서 또 고쳤으면 그 판은 여전히 다르게 남아 다음에 오른다.
- 푸시 거절이 세 번 이어지면(`MAX_REJECTED_PUSHES`) 멈추고 `gave_up` 을 알린다. 다음 때에 다시 한다.
- 전송 오류(오프라인 등)는 그 자리에서 `SyncError::Transport` 로 끝난다. 이미 커밋한 몫과 `sync_row` 는 그대로이고, 올리지 못한 변경은 로컬 행의 판과 상태 표가 기억한다.

### 보류

| 사유 (`held_reason.kind`) | 언제 |
| --- | --- |
| `newer_schema` | 받은 행이 이 앱보다 새 설정 DB 스키마 판이다. 앱을 올리라고 알린다 |
| `key_version` | 이 기기에 없는 키 판으로 잠겼다(키 교체 뒤, 작업 F) |
| `unreadable` | 열리지 않거나 모양이 틀린 봉투, 꼴이 틀린 `position` |
| `rejected` | 얹은 결과가 이 기기의 검증(`ApplyGate`)을 통과하지 못했다. `message` 에 이유 |

- 읽지 못한 행은 키를 모르므로 그 컬렉션이 걸친 몫을 모두 보류한다(문서 행이면 프로필·프롬프트 둘).
- 보류한 몫의 받은 행은 하나도 얹지 않고, 그 몫의 이 기기 변경도 올리지 않는다(올리면 서버의 새 판을 옛 판으로 덮는다).
- 받은 순번은 보류된 몫의 이번 풀의 가장 이른 순번 앞까지만 올린다(`held_from_seq - 1`). 다음 풀이 그 행들을 다시 받아 다시 얹어 본다 — 사람이 이 기기에서 고쳤으면(제공자 추가 등) 통과하고 보류가 풀린다. 다른 몫의 행도 다시 받지만 같은 판이라 바뀌지 않는다.

### 몫 켜고 끄기, 연결

- `connect` 는 `sync_state` 를 적는다(받은 순번 0). 기기 토큰을 받는 흐름은 작업 B·C 다.
- `set_scope_enabled` 로 꺼진 몫을 켜면 받은 순번을 0으로 되돌린다. 꺼진 동안의 풀은 그 몫의 행을 건너뛰고 순번만 올렸기 때문이다.
- `disconnect` 는 동기화 상태 표를 지운다. 로컬 값은 남는다. 보안 저장소의 키·토큰은 호스트가 지운다.

## 호스트가 할 일 (작업 C)

- `ApplyGate::check(change, write)` 에서 받은 행을 얹은 트랜잭션의 설정을 이 기기의 검증(config 검증, 없는 제공자, 단축키 겹침)으로 본다. `change`(`ScopeChange`)는 그 몫에서 실제로 바꾼 행마다 바꾸기 전 행(`before`, 같은 트랜잭션에서 바꾸기 직전에 읽음)과 바꾼 뒤 행(`after`)이다. 값이 바뀐 몫(`change.rows` 가 빈 것이 아님)은 같은 트랜잭션에서 `write.record_change` 로 변경 기록(`settings_change`, 출처 `sync`)에 바꾸기 전 값을 남긴다 — 트랜잭션 밖에서 미리 읽으면 그사이 CLI 의 쓰기가 끼어 「바꾸기 전」이 틀린다. gate 는 `write` 로 설정 행을 쓰지 않는다(이 기기 시각으로 찍혀 받은 판을 이기고 다른 기기로 퍼진다). 통과하면 커밋 뒤 실행 중 설정을 바꾼다. 출처 `sync` 는 store 의 `SettingsChangeSource` 와 화면 문구에 작업 C 가 더한다.
- 언제 돌릴지(D-71 「언제 도는가」), 보안 저장소에서 키·토큰 꺼내기, HTTP `Transport` 구현, 상태 알림.
- 같은 `position` 의 두 이웃 사이에 넣을 때 그 구간을 새로 매기기(위 「충돌 규칙」).

## 시험

- 단위 시험(`crates/sync/src/tests.rs`, 모듈별 시험): 하위 키, 복구본(틀린 암호문구·계정·키 판, NFC·NFD, 길이 하한, 매개변수 상한), 봉투(행 이름이 키를 숨김, 옮김·바꿔치기·다른 키·다른 계정, 같은 키 바이트의 다른 판, 내용과 행 이름 불일치, 새 판, 모르는 컬렉션), 보류와 다시 얹기, gate 가 받는 바꾸기 전 행과 같은 트랜잭션의 변경 기록, 몫 켜고 끄기, 쪽 나누기, 순번이 늘지 않는 쪽, 보내지 않은 행 이름의 받음, `SettingsRow` 의 `Debug` 가 키를 숨김.
- 세 기기 흉내(`crates/sync/tests/three_devices.rs`): 기기마다 실제 설정 DB(임시 폴더)와 클라이언트, 메모리 서버 하나. 시각(`ManualClock`, 기기마다 어긋나게)과 난수(`Seeded`, splitmix64)를 주입해 결정적이다. 같은 행 동시 수정(진 변경 수, 같은 밀리초면 기기 ID), 풀과 푸시 사이에 끼어든 푸시의 거절, 지우기 대 고치기(되살리기 포함), 같은 `position`, 시계가 늦은 기기·앞선 기기, 오프라인, `config` 문서가 나가지 않음. 그리고 씨앗 셋으로 합쳐 1만 회 넘는 무작위 편집·풀·푸시·동기화·시계 진행·오프라인 뒤 모든 기기와 서버의 행이 같고, 행마다 어느 기기에서든 쓰인 가장 나중 판이 남았는지 본다(`TALKLOFT_SYNC_SIM_STEPS` 로 횟수를 바꾼다).
