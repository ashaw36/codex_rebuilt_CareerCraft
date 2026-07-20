import { defineConfig } from "vitest/config";

export default defineConfig({
  clearScreen: false,
  server: { strictPort: true },
  envPrefix: ["VITE_", "TAURI_"],
  build: { target: "es2021", sourcemap: true, emptyOutDir: true, assetsDir: "assets" },
  test: {
    environment: "jsdom",
    include: ["tests/frontend/**/*.test.ts"],
    coverage: {
      provider: "v8",
      reporter: ["text", "json-summary"],
      include: ["src/api/**/*.ts", "src/shared/state/**/*.ts"]
    }
  }
});
