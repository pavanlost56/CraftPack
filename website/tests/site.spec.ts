import { test, expect } from "@playwright/test";
for (const [width, height] of [
  [1440, 900],
  [390, 844],
  [375, 812],
  [768, 1024],
  [1024, 768],
  [1920, 1080],
  [2560, 1440],
]) {
  test("CraftPack " + width, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (msg) => {
      if (msg.type() === "error") errors.push(msg.text());
    });
    page.on("response", (r) => {
      if (r.status() >= 400) errors.push(r.url());
    });
    await page.setViewportSize({ width, height });
    await page.emulateMedia({
      reducedMotion: width === 375 ? "reduce" : "no-preference",
    });
    await page.goto("/");
    await page.locator("h1").waitFor();
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(900);
    await expect(page.getByRole("slider")).toBeVisible();
    await page.screenshot({ path: "screenshots/v8/" + width + ".png" });
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBe(width);
    await page.keyboard.press("Tab");
    await expect(page.locator(".skip")).toBeFocused();
    await page.getByRole("button", { name: "Choose theme" }).click();
    await page.getByRole("menuitemradio", { name: "Light" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await page.getByRole("button", { name: "Choose theme" }).click();
    await page.getByRole("menuitemradio", { name: "Dark" }).click();
    if (width <= 950) {
      const menu = page.getByLabel("Menu", { exact: true });
      await menu.click();
      const sheet = page.getByRole("dialog", { name: "CraftPack" });
      await expect(sheet).toBeVisible();
      await sheet.evaluate((el) =>
        Promise.all(el.getAnimations().map((animation) => animation.finished)).then(() => undefined),
      );
      await page.keyboard.press("Escape");
      await expect(menu).toBeFocused();
      await menu.click();
    }
    await page
      .locator(width <= 950 ? ".sheetLinks" : "header")
      .getByRole("link", { name: "Features", exact: true })
      .click();
    await expect(page.locator(".step").first()).toBeInViewport();
    for (const action of ["Create", "Test", "Extract", "Browse"]) {
      await page.getByRole("tab", { name: action }).click();
      await expect(page.locator(".frame img").last()).toHaveAttribute(
        "alt",
        new RegExp(action),
      );
    }
    await page.locator(".frame button").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    const zoom = page.getByRole("button", { name: "Zoom Browse screenshot" });
    await zoom.click();
    await expect(zoom).toHaveAttribute("aria-pressed", "true");
    await zoom.click();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(page.locator(".frame button")).toBeFocused();
    await page.getByRole("link", { name: "Installation", exact: true }).click();
    await expect(page.locator("#install .platforms")).toBeInViewport();
    for (const platform of ["macOS", "Linux", "Windows"]) {
      await page.getByRole("tab", { name: platform }).click();
      await page.getByRole("button", { name: "Copy commands" }).click();
      await expect(page.locator("#install small[role=status]")).toHaveText(
        "Copied",
      );
      expect(
        (await page.evaluate(() => navigator.clipboard.readText())).replaceAll(
          "\r",
          "",
        ),
      ).toBe(await page.locator("#install .buildInfo code").textContent());
    }
    for (const trigger of await page
      .locator("[data-slot=accordion-trigger]")
      .all()) {
      await trigger.click();
      await expect(trigger).toHaveAttribute("aria-expanded", "true");
      await trigger.click();
      await expect(trigger).toHaveAttribute("aria-expanded", "false");
    }
    for (const href of await page
      .locator("a")
      .evaluateAll((nodes) => nodes.map((n) => n.getAttribute("href")!))) {
      if (href.startsWith("#")) await expect(page.locator(href)).toHaveCount(1);
      else if (href.startsWith("/"))
        expect((await page.request.get(href)).ok()).toBeTruthy();
      else expect(href).toMatch(/^https:\/\/github\.com\//);
    }
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth),
    ).toBe(width);
    expect(errors).toEqual([]);
  });
}

test("Workflow, guide links, light theme and full page previews", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/");
    await page.locator("h1").waitFor();
    await page.evaluate(() => document.fonts.ready);
    await page
      .locator(".frame img")
      .last()
      .evaluate(async (img: HTMLImageElement) => {
        img.loading = "eager";
        await img.decode();
      });
    await page.waitForTimeout(500);
    await page.screenshot({
      path: "screenshots/v8/full-" + width + ".png",
      fullPage: true,
    });
  }
  await page.locator("footer").getByText("Documentation").click();
  await expect(
    page.locator("[data-slot=accordion-trigger]").first(),
  ).toBeInViewport();
  await page.locator(".formatBtn").click();
  await page.getByRole("option", { name: /7Z/ }).click();
  await expect(page.getByText("7Z archive")).toBeVisible();
  await page.getByRole("radio", { name: "Compress", exact: true }).click();
  await expect(page.getByText("project.7z")).toBeVisible();
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole("button", { name: "Choose theme" }).click();
  await page.getByRole("menuitemradio", { name: "Light" }).click();
  await page.locator(".bar .brand").click();
  await page.waitForTimeout(500);
  await page.screenshot({ path: "screenshots/v8/light.png", fullPage: true });
});
