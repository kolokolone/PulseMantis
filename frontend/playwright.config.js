import { defineConfig } from "@playwright/test";
const contract = process.env.PM_CONTRACT_TEST === "1";
export default defineConfig({
  testDir: contract ? "contracts" : "tests",
  workers: 1,
  use: {
    baseURL: "http://127.0.0.1:18440",
    channel: process.platform === "win32" ? "msedge" : undefined,
  },
  webServer: process.env.PM_EDITOR_ORIGIN ? undefined : {
    cwd: "..",
    command: contract
      ? "cargo test --locked --offline -p server test_venue_server -- --ignored --nocapture"
      : "cargo run --locked --offline -p server",
    env: {
      UI_BIND: "127.0.0.1:18440",
      PM_CONTRACT_TEST: contract ? "1" : "0",
      UI_ORIGIN: "http://127.0.0.1:18440",
      AGENT_API_ENABLED: "true",
      AGENT_API_BIND: "127.0.0.1:18441",
      DATA_DIR: "data/tests-" + Date.now(),
    },
    url: "http://127.0.0.1:18440/api/v1/health",
    timeout: 120000,
  },
});
