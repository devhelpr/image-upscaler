import { readFileSync } from "node:fs";
import { resolve } from "node:path";

function readEnvPort() {
  const envPath = resolve(".env");
  try {
    const env = readFileSync(envPath, "utf8");
    const match = env.match(/^VITE_DEV_PORT=(\d+)/m);
    if (match) return Number(match[1]);
  } catch {
    // fall through
  }
  return 1430;
}

function readTauriDevPort() {
  const confPath = resolve("src-tauri/tauri.conf.json");
  const conf = JSON.parse(readFileSync(confPath, "utf8"));
  return new URL(conf.build.devUrl).port;
}

const envPort = readEnvPort();
const tauriPort = readTauriDevPort();

if (String(envPort) !== tauriPort) {
  console.error(
    `Dev port mismatch: .env VITE_DEV_PORT=${envPort}, but tauri.conf.json devUrl uses port ${tauriPort}.\n` +
      `Set both to the same value so Vite and Tauri stay in sync.`,
  );
  process.exit(1);
}

console.log(`Dev port ${envPort} (HMR ${envPort + 1})`);
