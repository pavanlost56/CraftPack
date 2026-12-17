// Isolated Vite test fixture. No sample release metadata is written into the app.
import { chromium, expect } from "@playwright/test";
import { createServer } from "vite";
const repo = "https://github.com/example/fixture";
const notes = repo + "/releases/tag/v0.0.0-test";
const reviewed = { verifiedOn: "2025-01-01" };
const asset = {
  ...reviewed,
  os: "Windows",
  arch: "x64",
  sha256: "a".repeat(64),
  url: notes.replace("/tag/", "/download/") + "/sample",
};
const pkg = {
  ...reviewed,
  os: "Windows",
  arch: "x64",
  listing: "https://example.invalid/fixture",
  version: "0.0.0-test",
  manager: "Winget",
  command: "echo fixture",
};
const fixture = {
  links: {
    Repository: { ...reviewed, url: repo },
    Issues: { ...reviewed, url: "javascript:alert(0)" },
    Discussions: { ...reviewed, url: repo + "/discussions" },
  },
  release: {
    ...reviewed,
    version: "0.0.0-test",
    notes,
    assets: [
      asset,
      { ...asset, arch: "arm64", url: asset.url + "-arm64" },
      { ...asset, os: "Linux", sha256: "bad" },
    ],
  },
  packages: [
    pkg,
    { ...pkg, manager: "Scoop" },
    { ...pkg, manager: "Chocolatey", verifiedOn: "" },
    { ...pkg, os: "macOS", manager: "Homebrew", command: "echo unsafe;exit" },
  ],
};
const server = await createServer({
  server: { host: "127.0.0.1", port: 4192, strictPort: true, hmr: false },
  cacheDir: "node_modules/.vite-releases",
  plugins: [
    {
      name: "test-distribution",
      enforce: "pre",
      load(id) {
        if (id.endsWith("/src/config/manifest.ts"))
          return "export const manifest=" + JSON.stringify(fixture);
      },
    },
  ],
});
let browser;
try {
  await server.listen();
  browser = await chromium.launch({
    channel: process.platform === "win32" ? "msedge" : undefined,
    args: ["--disable-gpu"],
  });
  const page = await browser.newPage({
    userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
    viewport: { width: 375, height: 812 },
    permissions: ["clipboard-read", "clipboard-write"],
  });
  await page.route("https://**/*", (route) => route.abort());
  await page.goto("http://127.0.0.1:4192");
  const install = page.locator("#install");
  const download = install.getByRole("link", { name: /Download/ });
  await expect(download).toHaveAttribute("href", asset.url);
  await expect(install.getByText(/Release notes/)).toHaveAttribute(
    "href",
    notes,
  );
  await expect(page.locator("#source")).not.toContainText("Issues");
  await expect(page.locator("#source")).toContainText("Discussions");
  await expect(install).not.toContainText("Chocolatey");
  await install.getByRole("button", { name: "Copy SHA-256" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    asset.sha256,
  );
  await install.getByRole("tab", { name: "Scoop" }).click();
  await install
    .getByRole("button", { name: "Copy command", exact: true })
    .click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    pkg.command,
  );
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    375,
  );
  await install.getByRole("combobox").click();
  await page.getByRole("option", { name: "arm64" }).click();
  await expect(download).toHaveAttribute("href", asset.url + "-arm64");
  await expect(install.getByRole("tab", { name: "Winget" })).toHaveCount(0);
  for (const os of ["Linux", "macOS"]) {
    await install.getByRole("tab", { name: os }).click();
    await expect(download).toHaveCount(0);
    await expect(install).toContainText("No verified downloads");
    await expect(install).toContainText("cargo run --locked");
  }
  console.log(
    "Release fixtures passed, including blocked links, missing reviews, invalid hashes, OS and architecture, package tabs and clipboard.",
  );
} finally {
  await browser?.close();
  await server.close();
}
