import { chromium } from "@playwright/test";
import { preview } from "vite";
import { mkdir, writeFile } from "node:fs/promises";
const server = await preview({
  preview: { host: "127.0.0.1", port: 4191, strictPort: true },
});
const browser = await chromium.launch({
  channel: process.platform === "win32" ? "msedge" : undefined,
  args: ["--disable-gpu", "--disable-features=CalculateNativeWinOcclusion"],
});
try {
  const p = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const session = await p.context().newCDPSession(p);
  await session.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  await session.send("Performance.enable");
  const metrics = async () =>
    Object.fromEntries(
      (await session.send("Performance.getMetrics")).metrics.map((m) => [
        m.name,
        m.value,
      ]),
    );
  await p.goto("http://127.0.0.1:4191");
  await p.waitForSelector("h1");
  await p.evaluate(() => document.fonts.ready);
  await p.waitForTimeout(2800);
  const a = await metrics();
  await p.waitForTimeout(3000);
  const b = await metrics();
  await p.mouse.move(930, 400);
  await p.mouse.move(1210, 515, { steps: 40 });
  await p.evaluate(async () => {
    for (let i = 0; i <= 36; i++) {
      scrollTo(0, i * 80);
      await new Promise(requestAnimationFrame);
    }
  });
  const c = await metrics();
  const report = {
    cpuThrottle: 4,
    idleTaskMs: Math.round(1000 * (b.TaskDuration - a.TaskDuration)),
    interactionTaskMs: Math.round(1000 * (c.TaskDuration - b.TaskDuration)),
    layouts: c.LayoutCount - b.LayoutCount,
    scriptMs: Math.round(1000 * (c.ScriptDuration - b.ScriptDuration)),
    jsBytes: await p.evaluate(() =>
      performance
        .getEntriesByType("resource")
        .filter((r) => r.name.endsWith(".js"))
        .reduce((s, r) => s + r.decodedBodySize, 0),
    ),
  };
  console.log(report);
  await mkdir("screenshots/v5", { recursive: true });
  await writeFile(
    "screenshots/v5/" + (process.argv[2] || "after") + ".json",
    JSON.stringify(report, null, 2),
  );
} finally {
  await browser.close();
  await server.close();
}

