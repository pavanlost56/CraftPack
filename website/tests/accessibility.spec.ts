import { test, expect } from "@playwright/test";
import { AxeBuilder } from "@axe-core/playwright";
test("WCAG A and AA automated checks in both themes", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await page.locator(".capture img").waitFor();
  await page.evaluate(() => document.fonts.ready);
  for (const theme of ["dark", "light"]) {
    if (theme === "light") {
      await page.getByRole("button", { name: "Choose theme" }).click();
      await page.getByRole("menuitemradio", { name: "Light" }).click();
    }
    await page.waitForTimeout(400);
    const { violations } = await new AxeBuilder({ page })
      .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"])
      .analyze();
    expect
      .soft(
        violations.map((v) => [
          v.id,
          v.nodes.map((n) => [n.target, n.failureSummary]),
        ]),
        theme,
      )
      .toEqual([]);
  }
});
