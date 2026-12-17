import { defineConfig } from "@playwright/test";
const preview = process.env.PW_PREVIEW === "1";
const baseURL = preview ? "http://127.0.0.1:4173" : "http://127.0.0.1:5173";
export default defineConfig({
  workers: 1,
  timeout: 60000,
  use: {
    // Edge can suspend compositor frames in a virtual Windows desktop.
    launchOptions:
      process.platform === "win32"
        ? {
            args: [
              "--disable-gpu",
              "--disable-features=CalculateNativeWinOcclusion",
            ],
          }
        : {},
    baseURL,
    channel:
      process.env.PW_CHANNEL ||
      (process.platform === "win32" ? "msedge" : undefined),
    permissions: ["clipboard-read", "clipboard-write"],
  },
  webServer: {
    command: preview
      ? "npm run preview -- --host 127.0.0.1"
      : "npm run dev -- --host 127.0.0.1",
    url: baseURL,
    reuseExistingServer: true,
  },
});
