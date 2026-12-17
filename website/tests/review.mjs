import { chromium } from "@playwright/test";
const browser = await chromium.launch({
  channel: process.platform === "win32" ? "msedge" : undefined,
  args: ["--disable-gpu", "--disable-features=CalculateNativeWinOcclusion"],
});
try {
  for (const width of [1440, 390]) {
    const page = await browser.newPage({
      viewport: { width, height: width === 390 ? 844 : 900 },
    });
    page.on("pageerror", (e) => console.error(e.message));
    page.on("console", (m) => {
      if (["warning", "error"].includes(m.type()))
        console.log(m.text().slice(0, 120));
    });
    await page.goto("http://127.0.0.1:5173");
    await page.locator(".frame").waitFor({ timeout: 8000 });
    await page.evaluate(() => document.fonts.ready);
    const capture = async (name, fullPage = false) =>
      page.screenshot({
        path: "screenshots/v8/" + name + width + ".png",
        fullPage,
      });
    await capture("hero");
    await capture("all", true);
    const zip = page.getByRole("slider");
    await zip.focus();
    for (let i = 1; i <= 10; i++) {
      await page.keyboard.press("ArrowDown");
      if ([5, 7, 10].includes(i)) await capture("open" + i + "-");
    }
    await page.keyboard.press("Home");
    await page.waitForTimeout(750);
    await page.locator("#install").evaluate((el) => el.scrollIntoView());
    await capture("source");
    await page
      .locator(".canvas")
      .evaluate((el) => el.scrollIntoView({ block: "center" }));
    await capture("flow");
    await page.getByLabel("Replay workflow").click();
    for (const [name, ms] of [
      ["compress", 1320],
      ["scan", 2080],
      ["extract", 3150],
      ["end", 2200],
    ]) {
      await page.waitForTimeout(ms);
      if (name === "end")
        await page.locator(".restoredContents").scrollIntoViewIfNeeded();
      await capture(name);
    }
    await page.close();
  }
} finally {
  await browser.close();
}
