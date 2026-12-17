import { test, expect } from "@playwright/test";
const sizes = [
  [1440, 900],
  [390, 844],
  [375, 812],
  [768, 1024],
  [1024, 768],
  [1920, 1080],
  [2560, 1440],
];

for (const [width, height] of sizes) {
  test("Progressive scroll " + width + "x" + height, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });
    await page.setViewportSize({ width, height });
    await page.goto("/");
    await page.locator(".frame button").waitFor();
    await page.evaluate(() => document.fonts.ready);
    const base = "screenshots/v8/" + width + "x" + height;
    await expect(page.getByRole("slider")).toBeVisible();
    await page.screenshot({ path: base + ".png" });
    const geometry = await page.evaluate(() => {
      const at = (selector: string) =>
        document.querySelector(selector)!.getBoundingClientRect();
      return {
        travel: at("#features").height - at(".featureStage").height,
        gap: at("#workflow").top - at(".featureStage").bottom,
      };
    });
    const preview = await page.locator(".frame button").boundingBox();
    expect(preview!.width).toBeGreaterThan(Math.min(width * 0.44, 840));
    expect(preview!.height).toBeGreaterThan(200);
    expect(geometry.travel).toBeLessThanOrEqual(124);
    expect(geometry.gap).toBeLessThanOrEqual(114);
    const length = await page.evaluate(
      () => document.documentElement.scrollHeight,
    );
    for (let y = 0; y < length; y += Math.round(height * 0.45)) {
      await page.evaluate((top) => scrollTo(0, top), y);
      await page.waitForTimeout(115);
      const result = await page.evaluate(() => ({
        overflow: document.documentElement.scrollWidth - innerWidth,
        visible: Array.from(
          document.querySelectorAll(
            "h1,h2,h3,button:not(header *),.frame,p,details,.engine,.wordmark,.visual",
          ),
        ).some((el) => {
          const r = el.getBoundingClientRect();
          return (
            r.height > 0 &&
            r.bottom > 90 &&
            r.top < innerHeight - 15 &&
            getComputedStyle(el).visibility !== "hidden"
          );
        }),
      }));
      expect(result, "at scroll " + y).toEqual({ overflow: 0, visible: true });
    }
    await expect(page.locator(".wordmark")).toBeInViewport();
    await expect(page.locator("#source h2")).toHaveCSS("opacity", "1");
    await page.locator("footer .icon").click();
    await expect.poll(() => page.evaluate(() => scrollY)).toBeLessThan(3);
    await expect(page.locator(".frame img").last()).toHaveAttribute(
      "alt",
      /Browse/,
    );
    await page
      .locator(".frame img")
      .last()
      .evaluate((img: HTMLImageElement) => img.decode());
    await page.waitForTimeout(450);
    await page.screenshot({ path: base + "-full.png", fullPage: true });
    await page.locator(".rail a").click();
    await expect(page.locator(".featureHead")).toBeInViewport();
    await page.waitForTimeout(850);
    const feature = page.locator(".switches button").first();
    await feature.focus();
    for (const [key, name] of [
      ["Home", "Browse"],
      ["ArrowRight", "Create"],
      ["End", "Extract"],
      ["ArrowLeft", "Test"],
      ["Home", "Browse"],
    ]) {
      await page.keyboard.press(key);
      await expect(page.locator(".switches [aria-selected=true]")).toHaveText(
        name,
      );
      await expect(
        page.locator(".switches [aria-selected=true]"),
      ).toBeFocused();
    }
    await page.waitForTimeout(650);
    await page.screenshot({ path: base + "-showcase.png" });
    expect(errors).toEqual([]);
  });
}
