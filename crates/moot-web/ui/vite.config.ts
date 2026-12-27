import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// The same variable the server reads, so `just dev` sets it once.
const backend = `http://${process.env.MOOT_ADDR ?? "127.0.0.1:8585"}`;
// changeOrigin stays off: the server then sees Host = the dev address, the same as Origin.
const toBackend = { target: backend, changeOrigin: false };

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  build: { outDir: "dist", emptyOutDir: true, assetsInlineLimit: 0 },
  server: {
    port: 5173,
    strictPort: true,
    // Those of the server and of each workspace. Not `/src/api/`, which is ours.
    proxy: { "^/([a-z][a-z0-9-]*/)?api/v1/": { ...toBackend, ws: true }, "^/[a-z][a-z0-9-]*/(files/|hooks/|mcp$)": toBackend, "^/mcp$": toBackend, "/healthz": toBackend, "/oidc/": toBackend },
  },
  test: { environment: "node", include: ["src/**/*.test.{ts,tsx}"], setupFiles: ["src/page.setup.ts"] },
});
