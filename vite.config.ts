import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Tauri 专用 Vite 配置
export default defineConfig({
  plugins: [react()],
  // 防止 Vite 清屏
  clearScreen: false,
  // Tauri 需要固定端口，不能用随机端口
  server: {
    host: "127.0.0.1",
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  // 构建产物输出到 src-tauri 需要的目录
  build: {
    target: "es2021",
    minify: "esbuild",
    sourcemap: false,
  },
});
