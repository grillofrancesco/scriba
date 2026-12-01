import { defineConfig } from "vite";
import tsconfigPaths from "vite-tsconfig-paths";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";

export default defineConfig({
  // .env.local lives at the repo root (written by `bunx convex dev`).
  envDir: "../..",
  server: { port: 3001, strictPort: true },
  plugins: [tsconfigPaths({ projects: ["./tsconfig.json"] }), tanstackStart(), viteReact()],
  ssr: {
    noExternal: ["@convex-dev/better-auth"],
  },
});
