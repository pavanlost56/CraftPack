import { test, expect } from "@playwright/test";

test("Parcel, manual tabs and feature examples", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 960 });
  await page.goto("/");
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(1400);
  const parcel = page.getByRole("slider");
  await parcel.click();
  await expect(parcel).toHaveAttribute("aria-valuenow", "100");
  await page.screenshot({ path: "screenshots/v8/open-parcel.png" });
  await parcel.click();
  await expect(parcel).toHaveAttribute("aria-valuenow", "0");
  await page.locator(".rail a").click();
  await expect(page.locator(".featureHead")).toBeInViewport();
  await page.waitForTimeout(950);
  for (const [index, name] of [
    "Browse",
    "Create",
    "Test",
    "Extract",
  ].entries()) {
    await page.getByRole("tab", { name, exact: true }).click();
    await expect(
      page.locator(".switches button[aria-selected=true]"),
    ).toHaveText(name);
    await page.waitForTimeout(540);
    if (index === 0) {
      await page.getByText("Open src folder").click();
      await expect(page.locator(".frame img").last()).toHaveAttribute(
        "src",
        "/assets/app-nested.png",
      );
      await page.getByText("Back to archive").click();
    } else if (index === 1) {
      await page.getByText("Best", { exact: true }).click();
      await expect(page.locator(".example")).toContainText("Level 9");
    } else if (index === 2) {
      await page.getByText("Preview test").click();
      await expect(page.locator(".entry span").last()).toHaveCSS(
        "opacity",
        "1",
      );
    } else {
      await page.getByText("README.md", { exact: true }).click();
      await page.getByRole("button", { name: "Extract selected" }).click();
      await expect(page.locator(".example")).toContainText("project/README.md");
    }
    await page.waitForTimeout(500);
    await page.screenshot({ path: "screenshots/v8/" + name + ".png" });
  }
  await page.locator("[data-slot=accordion-trigger]").last().click();
  await expect(page.locator("#docs code")).toHaveText("cargo run --locked");
  await page.getByLabel("Back to top").click();
  await expect(parcel).toBeInViewport();
});

test.describe("Touch and reduced motion", () => {
  test.use({
    hasTouch: true,
    viewport: { width: 390, height: 844 },
    reducedMotion: "reduce",
  });
  test("Menu, preview and format controls", async ({ page }) => {
    await page.goto("/");
    const parcel = page.getByRole("slider");
    await parcel.tap();
    await expect(page.locator(".visual .floating")).toHaveCSS(
      "animation-name",
      "none",
    );
    await expect(parcel).toHaveAttribute("aria-valuenow", "100");
    await parcel.tap();
    await page.getByLabel("Menu", { exact: true }).tap();
    await page
      .locator(".sheetLinks")
      .getByText("Features", { exact: true })
      .tap();
    await page.locator(".step button").last().tap();
    await expect(page.locator(".frame img").last()).toHaveAttribute(
      "alt",
      /Extract/,
    );
    await page.locator(".frame button").tap();
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.getByRole("button", { name: "Close", exact: true }).tap();
    for (const name of ["7Z", "TAR", "ZIP"]) {
      await page.locator(".formatBtn").tap();
      await page.getByRole("option", { name: new RegExp(name) }).tap();
      await expect(page.locator("#workflow")).toContainText(name + " archive");
    }
    await page.getByRole("button", { name: "Replay workflow" }).tap();
    await expect(page.locator("#workflow [role=status]")).toHaveText(
      /Files restored/,
    );
    await page.keyboard.press("Tab");
    await page.locator("[data-slot=accordion-trigger]").first().focus();
    await page.keyboard.press("Enter");
    await expect(
      page.locator("[data-slot=accordion-trigger]").first(),
    ).toHaveAttribute("aria-expanded", "true");
    await page.keyboard.press("Space");
    await expect(
      page.locator("[data-slot=accordion-trigger]").first(),
    ).not.toHaveAttribute("aria-expanded", "true");
  });
});
