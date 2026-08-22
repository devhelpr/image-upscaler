import { defineConfig, loadEnv } from "vite";
import react from "@vitejs/plugin-react";

// https://vite.dev/config/
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), "");
  const port = Number(env.VITE_DEV_PORT) || 1430;
  const host = env.TAURI_DEV_HOST;

  return {
    plugins: [react()],
    clearScreen: false,
    server: {
      port,
      strictPort: true,
      host: host || false,
      hmr: host
        ? {
            protocol: "ws",
            host,
            port: port + 1,
          }
        : {
            port: port + 1,
          },
      watch: {
        ignored: ["**/src-tauri/**"],
      },
    },
  };
});
