import { test, expect } from "@playwright/test";
for (const width of [390, 1440]) {
  test("Documentation reader " + width, async ({ page }) => {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });
    await page.goto("/");
    await expect(
      page.locator("#docs [data-slot=accordion-trigger]"),
    ).toHaveCount(5);
    await page.getByText("Read full documentation").click();
    const reader = page.locator(".reader");
    await expect(reader.locator("article h2")).toHaveText("Getting started");
    if (width === 390) await reader.locator("select").selectOption("1");
    else
      await reader
        .getByRole("button", { name: "Installation from source" })
        .click();
    await expect(reader.locator("code").first()).toContainText("cargo build");
    await reader
      .getByRole("button", { name: "Copy", exact: true })
      .first()
      .click();
    await expect(reader.getByRole("status").first()).toHaveText("Copied");
    await page.screenshot({ path: "screenshots/v8/reader" + width + ".png" });
    expect(
      await reader
        .locator("article")
        .evaluate((el) => el.scrollWidth - el.clientWidth),
    ).toBe(0);
    await page.keyboard.press("ControlOrMeta+k");
    const search = page.locator(".searchPanel input");
    await search.fill("Integrity testing");
    await search.press("Enter");
    await expect(reader.locator("article h2")).toHaveText("Integrity testing");
    await reader.getByRole("button", { name: "Next topic" }).click();
    await expect(reader.locator("article h2")).toHaveText(
      "Extraction and destinations",
    );
    await page.keyboard.press("Escape");
    await expect(reader).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}
test("Vertical journey and shared lid movement", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  const flow = page.locator("#workflow");
  const lid = flow.locator(".lid");
  await flow
    .locator(".canvas")
    .evaluate((el) => el.scrollIntoView({ block: "center" }));
  const open = await lid.getAttribute("transform");
  const initial = await flow.locator(".sample").first().boundingBox();
  await flow.getByRole("radio", { name: "Compress" }).click();
  await expect(flow.getByRole("status")).toContainText("Archive created");
  expect(await lid.getAttribute("transform")).not.toEqual(open);
  await flow.getByRole("radio", { name: "Extract" }).click();
  await expect(flow.getByRole("status")).toContainText("Files restored", {
    timeout: 9000,
  });
  await expect(flow.locator(".zoneNames")).toContainText("Restored files");
  expect(
    (await flow.locator(".sample").first().boundingBox())!.y,
  ).toBeGreaterThan(initial!.y + 140);
});

test("Documentation topics survive sharing and reload", async ({ page }) => {
  await page.goto("/#docs/getting-started");
  const reader = page.locator(".reader");
  await expect(reader.locator("article h2")).toHaveText("Getting started");
  await reader.getByRole("button", { name: "Next topic" }).click();
  await expect(page).toHaveURL(/#docs\/installation-from-source$/);
  await page.reload();
  await expect(reader.locator("article h2")).toHaveText("Installation from source");
  await page.keyboard.press("Escape");
  await expect(page).toHaveURL(/#docs$/);
  await expect(page.getByText("User guide on GitHub")).toBeInViewport();
});

test.describe("Mac release", () => {
  test.use({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)" });
  test("header and hero link to the same GitHub DMG as installation", async ({ page }) => {
    await page.goto("/");
    const download = page.locator("#install a[href$='.dmg']");
    await expect(download).toHaveAttribute("href", /^https:\/\/github.com\/pavanlost56\/CraftPack\/releases\/download\/v[\d.]+\/CraftPack-v[\d.]+-arm64\.dmg$/);
    for (const selector of [".bar .smallButton", ".actions .primary"]) {
      await expect(page.locator(selector)).toHaveAttribute("href", (await download.getAttribute("href"))!);
    }
  });
});
