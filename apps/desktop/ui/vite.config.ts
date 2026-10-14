import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Tauri 개발 모드는 이 주소를 연다(src-tauri/tauri.conf.json 의 devUrl).
// 포트가 바뀌면 그 값도 함께 바꾼다.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
});
