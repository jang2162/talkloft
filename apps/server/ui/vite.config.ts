import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// 빌드한 `dist` 는 `apps/server/build.rs` 가 실행 파일에 넣는다. 콘솔의 CSP(`default-src 'self'`)가 인라인과 `data:` 를
// 막아 작은 파일도 따로 낸다. 개발 서버는 `/api` 를 띄워 둔 콘솔(`TALKLOFT_ADMIN_LISTEN=127.0.0.1:8788`)로 넘긴다.
export default defineConfig({
  plugins: [react()],
  build: { assetsInlineLimit: 0 },
  server: { proxy: { "/api": "http://127.0.0.1:8788" } },
});
