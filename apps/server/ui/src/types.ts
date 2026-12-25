// 콘솔 API 의 응답과 요청(apps/server/src/admin/). 시각은 유닉스 밀리초다.

export type Overview = {
  version: string;
  roles: { sync: boolean; relay: boolean };
  public_url: string | null;
  accounts: number;
  /** 해제하지 않은 기기. */
  devices: number;
  relay: OverviewRelay;
};

export type RelayState = "off" | "empty" | "ready" | "missing_keys" | "invalid";

export type OverviewRelay = {
  state: RelayState;
  problems: string[];
  /** 파일에 적힌 업스트림 수(읽지 못하면 0). */
  configured: number;
  /** 도는 업스트림 수. */
  running: number;
};

/** `resets_at` 은 이번 달(UTC)이 끝나는 때다. */
export type Accounts = { accounts: Account[]; invites: Invite[]; resets_at: number };

export type LimitKind = "audio_ms" | "tokens" | "concurrent" | "storage_bytes" | "devices" | "requests_per_minute";

/** 없는 종류는 제한 없음이다. */
export type Limits = Partial<Record<LimitKind, number>>;

/** 이번 달의 이용량. `tokens` 는 한도와 비교하는 값이라 추정값까지 더한 것이다. */
export type MonthUsage = { audio_ms: number; tokens: number; estimated_tokens: number };

/** `gone` 은 그 가운데 해제했거나 다른 계정으로 옮긴 기기의 몫이다. */
export type AccountUsage = MonthUsage & { gone: MonthUsage };

/** 추론 서버를 부른 것의 이번 달 합계. 토큰은 추정값까지 더한 것이다. */
export type UpstreamUsage = {
  role: "stt" | "llm";
  upstream: string;
  calls: number;
  failed_calls: number;
  unknown_token_calls: number;
  audio_ms: number;
  input_tokens: number;
  output_tokens: number;
  estimated_tokens: number;
};

export type Account = {
  id: string;
  name: string;
  created_at: number;
  relay_enabled: boolean;
  has_recovery_key: boolean;
  rows: number;
  storage_bytes: number;
  usage: AccountUsage;
  limits: Limits;
  last_seen_at: number | null;
  devices: Device[];
};

export type Device = {
  id: string;
  name: string;
  access: "full" | "relay";
  connected_at: number;
  last_seen_at: number | null;
  usage: MonthUsage;
};

export type Invite = {
  id: string;
  kind: "new" | "recover";
  /** 복구 초대는 비어 있다. 계정 이름은 `recover_account_id` 로 찾는다. */
  account_name: string;
  note: string;
  relay_enabled: boolean;
  recover_account_id: string | null;
  expires_at: number;
  expired: boolean;
};

/** 링크와 그 QR(`path` 는 `size` 칸짜리 SVG `d`). 만든 응답에만 있다. */
export type LinkReply = { link: string; qr: { size: number; path: string } };
export type InviteReply = LinkReply & { id: string; expires_at: number };
export type RelayDeviceReply = LinkReply & { device_id: string };
export type CreatedAccount = { id: string };
export type RevokeReply = { key_rotation_advised: boolean };

export type RelayView = {
  revision: string;
  state: RelayState;
  problems: string[];
  editable: boolean;
  previous: { stt: string[]; llm: string[] } | null;
  stt: RelayEntry[];
  llm: RelayEntry[];
};

export type RelayEntry = {
  id: string;
  /** `id`·`api_key`·`allow_cloud` 를 뺀 칸 전부. 화면이 모르는 칸도 그대로 돌려보낸다. */
  settings: Record<string, unknown>;
  allow_cloud: boolean;
  key: "none" | "saved" | "server";
  place: { host: string; cloud: boolean; vendor: string | null; by_name: boolean };
  status: "up" | "down" | "unchecked";
};

export type KeyChange = { action: "none" } | { action: "keep" } | { action: "set"; value: string };

export type DraftEntry = {
  id: string;
  previous_id?: string | null;
  settings: Record<string, unknown>;
  allow_cloud?: boolean;
  key: KeyChange;
};

export type RelaySave = { revision: string; stt: DraftEntry[]; llm: DraftEntry[] };

export type RelayTestRequest = { role: "stt" | "llm"; entry: DraftEntry };

export type RelayTestReply = {
  ok: boolean;
  code: "connected" | "auth_failed" | "not_found" | "unreachable" | "bad_response" | "missing_key" | "failed";
  elapsed_ms: number;
};
