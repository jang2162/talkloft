// 콘솔 API 부르기. `fetch` 는 기본 mode 를 쓴다(서버가 `Origin` 을 본다). 401 은 로그인 화면으로 보낸다.

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly problems: string[];

  constructor(status: number, code: string, problems: string[] = []) {
    super(code);
    this.status = status;
    this.code = code;
    this.problems = problems;
  }
}

type Fetch = (path: string, init: RequestInit) => Promise<Response>;

export function createApi(fetchFn: Fetch) {
  let unauthorized = () => {};

  async function request<T>(path: string, init: RequestInit): Promise<T> {
    let response: Response;
    try {
      response = await fetchFn(path, init);
    } catch {
      throw new ApiError(0, "network");
    }
    if (response.status === 204) return undefined as T;
    const body: unknown = await response.json().catch(() => null);
    if (response.ok && body !== null) return body as T;
    const { error, problems } = (body ?? {}) as { error?: unknown; problems?: unknown };
    const code = typeof error === "string" ? error : "unknown";
    // 틀린 키의 401 은 로그인이 끝난 것이 아니다.
    if (response.status === 401 && code !== "bad_key") unauthorized();
    throw new ApiError(response.status, code, Array.isArray(problems) ? problems.map(String) : []);
  }

  return {
    get: <T>(path: string) => request<T>(path, {}),
    post: <T = void>(path: string, body: unknown) =>
      request<T>(path, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      }),
    /** 401 을 받으면 부른다. */
    onUnauthorized(listener: () => void) {
      unauthorized = listener;
    },
  };
}

export type Api = ReturnType<typeof createApi>;

export const api = createApi((path, init) => fetch(path, init));

/**
 * 입력 칸의 관리자 키로 로그인한다. 키는 이 요청에만 쓰고 보내기 전에 칸을 비운다. 상태·저장소·주소에 남기지 않는다.
 * 빈 칸이면 보내지 않고 거짓이다.
 */
export async function sendKey(to: Api, input: { value: string }): Promise<boolean> {
  const key = input.value.trim();
  input.value = "";
  if (!key) return false;
  await to.post("/api/login", { key });
  return true;
}
