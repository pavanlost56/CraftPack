import { test, expect } from "@playwright/test";

test("Drag and reverse on a throttled CPU, then operate by keyboard", async ({
  page,
}) => {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  await page.goto("/");
  await page.locator(".frame").waitFor();
  await page.evaluate(() => document.fonts.ready);
  const handle = page.locator(".visual .slider .grip");
  const box = (await handle.boundingBox())!;
  const distance =
    ((await page.locator(".visual").boundingBox())!.width * 158) / 640;
  const x = box.x + box.width / 2,
    y = box.y + box.height / 2;
  const control = page.getByRole("slider");
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + distance / 2, { steps: 5 });
  await expect
    .poll(async () => Number(await control.getAttribute("aria-valuenow")))
    .toBeGreaterThan(40);
  await expect
    .poll(async () => Number(await control.getAttribute("aria-valuenow")))
    .toBeLessThan(60);
  await page.mouse.up();
  await expect(control).toHaveAttribute("aria-valuenow", "50");
  await page.mouse.down();
  await page.mouse.move(x, y + distance + 4, { steps: 5 });
  await page.mouse.up();
  await expect(control).toHaveAttribute("aria-valuenow", "100");
  await expect(page.locator(".looseFile").last()).toHaveCSS("opacity", "1");
  await page.screenshot({ path: "screenshots/v8/extracted.png" });
  await page.mouse.move(x, y + distance);
  await page.mouse.down();
  await page.mouse.move(x, y, { steps: 4 });
  await page.mouse.up();
  await expect(control).toHaveAttribute("aria-valuenow", "0");
  await control.focus();
  await page.keyboard.press("ArrowDown");
  await expect(control).toHaveAttribute("aria-valuenow", "10");
  await page.keyboard.press("End");
  await expect(control).toHaveAttribute("aria-valuenow", "100");
  await page.keyboard.press("Home");
  await expect(control).toHaveAttribute("aria-valuenow", "0");
});
test("Direct touch zipper drag", async ({ browser }) => {
  const page = await browser.newPage({
    hasTouch: true,
    isMobile: true,
    viewport: { width: 390, height: 844 },
  });
  try {
    await page.goto("/");
    await page.waitForSelector(".frame");
    const cdp = await page.context().newCDPSession(page);
    const grip = (await page.locator(".visual .grip").boundingBox())!;
    const x = grip.x + grip.width / 2,
      y = grip.y + grip.height / 2;
    await cdp.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [{ x, y }],
    });
    for (let i = 1; i <= 8; i++)
      await cdp.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [{ x, y: y + i * 16 }],
      });
    await cdp.send("Input.dispatchTouchEvent", {
      type: "touchEnd",
      touchPoints: [],
    });
    await expect(page.getByRole("slider")).toHaveAttribute(
      "aria-valuenow",
      "100",
    );
    expect(await page.evaluate(() => scrollY)).toBe(0);
  } finally {
    await page.close();
  }
});
test("Format, compression, integrity, extraction and replay", async ({
  page,
}) => {
  await page.goto("/");
  const flow = page.locator("#workflow");
  await flow.scrollIntoViewIfNeeded();
  await flow.locator(".formatBtn").click();
  await page.getByRole("option", { name: /7Z/ }).click();
  await expect(flow).toContainText("LZMA2");
  for (const [action, result] of [
    ["Compress", "Archive created"],
    ["Test", "Demo check passed"],
    ["Extract", "Files restored"],
  ]) {
    await flow.getByRole("radio", { name: action, exact: true }).click();
    await expect(flow.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      /^[1-9][0-9]?$/,
    );
    await expect(flow.getByRole("status")).toContainText(result + " · 100%");
  }
  await expect(
    flow
      .getByRole("list", { name: "Extracted sample contents" })
      .getByRole("listitem"),
  ).toHaveCount(4);
  await page.screenshot({ path: "screenshots/v8/restored.png" });
  await flow.getByRole("button", { name: "Replay workflow" }).hover();
  await expect(page.getByRole("tooltip")).toContainText("Replay all steps");
  await flow.getByRole("button", { name: "Replay workflow" }).click();
  await expect(flow.getByRole("status")).toContainText("Compressing");
  await expect(flow.getByRole("status")).toContainText("Files restored", {
    timeout: 12000,
  });
  await flow.getByLabel("Replay workflow").click();
  await flow.getByLabel("Reset workflow").click();
  await expect(flow.getByRole("status")).toContainText("Ready");
  await flow.locator(".formatBtn").click();
  await page.getByRole("option", { name: /TAR/ }).click();
  await expect(flow).toContainText("Uncompressed");
  await expect(flow).toContainText("TAR archive");
  await expect(flow).not.toContainText("project.tar");
});
test("Documentation search, keyboard selection and copy confirmation", async ({
  page,
}) => {
  const errors: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  await page.goto("/");
  await page.getByRole("button", { name: /Search documentation/ }).click();
  const search = page.getByRole("dialog").getByRole("combobox");
  await search.fill("zzzzqqqq");
  await expect(page.getByText("No matching topics.")).toBeVisible();
  await search.fill("password");
  await page.screenshot({ path: "screenshots/v8/search.png" });
  await page.keyboard.press("Enter");
  await expect(
    page.locator("[data-slot=accordion-trigger][aria-expanded=true]"),
  ).toContainText("password");
  await page.keyboard.press("Control+k");
  await expect(search).toBeVisible();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Copy commands" }).click();
  await expect(page.locator("[data-sonner-toast]")).toContainText(
    "Commands copied",
  );
  expect(errors).toEqual([]);
});

test("Rapid handle gestures, reset geometry and TAR packing", async ({
  page,
}) => {
  await page.goto("/");
  const handle = page.getByRole("slider");
  await page.locator(".visual").click({ position: { x: 30, y: 90 } });
  await expect(handle).toHaveAttribute("aria-valuenow", "0");
  for (let i = 0; i < 4; i++) {
    const box = (await handle.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(
      box.x + box.width / 2,
      box.y + box.height * (i % 2 ? 0.15 : 0.85),
    );
    await page.mouse.up();
  }
  await expect(handle).toHaveAttribute("aria-valuenow", /^[01]$/);
  const flow = page.locator("#workflow");
  const centers = () =>
    flow.locator(".sample").evaluateAll((nodes) =>
      nodes.map((node) => {
        const r = node.getBoundingClientRect();
        return Math.round(r.left + r.width / 2);
      }),
    );
  const start = await centers();
  expect(start[3] - start[0]).toBeGreaterThan(75);
  await flow.locator(".formatBtn").click();
  await page.getByRole("option", { name: /TAR/ }).click();
  await flow.getByRole("radio", { name: "Pack", exact: true }).click();
  await expect(flow.getByRole("status")).toContainText("Packing");
  await page.waitForTimeout(900);
  await flow.getByLabel("Reset workflow").click();
  expect(await centers()).toEqual(start);
});
