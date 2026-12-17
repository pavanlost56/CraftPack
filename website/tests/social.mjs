import { chromium } from "@playwright/test";

const browser = await chromium.launch({
  args: ["--disable-gpu"],
  channel: process.platform === "win32" ? "msedge" : undefined,
});
try {
  const page = await browser.newPage({
    viewport: { width: 1200, height: 630 },
    reducedMotion: "reduce",
  });
  await page.goto("http://127.0.0.1:5173");
  await page.locator("h1").waitFor();
  await page.locator(".frame").waitFor();
  await page.addStyleTag({
    content:
      '.hint,.bar,.actions,.rail,.version{display:none}.stage{padding:0;min-height:630px}.intro:before{content:"CraftPack";font-size:30px;font-weight:600;display:block;padding-left:58px;background:url(/icon.png) no-repeat left center/48px;line-height:48px}',
  });
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(450);
  await page.screenshot({ path: "public/preview.png" });
} finally {
  await browser.close();
}

