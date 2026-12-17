import { chromium, expect } from "@playwright/test";
const browser = await chromium.launch({
  channel: process.platform === "win32" ? "msedge" : undefined,
  args: ["--disable-gpu","--disable-features=CalculateNativeWinOcclusion"],
});
try {
  const page = await browser.newPage({hasTouch:true,viewport:{width:390,height:844}});
  const cdp = await page.context().newCDPSession(page);
  await page.goto("http://127.0.0.1:4173");
  await page.locator(".frame").waitFor();
  const slider = page.getByRole("slider");
  const box = await slider.boundingBox();
  const x = box.x + box.width/2;
  const y = box.y + box.height/2;
  const touch = (type,dy=0)=>cdp.send("Input.dispatchTouchEvent", {
    type, touchPoints:type==="touchCancel"?[]:[{x,y:y+dy}]
  });
  await touch("touchStart");
  await touch("touchMove",50);
  await expect(slider).not.toHaveAttribute("aria-valuenow","0");
  await touch("touchCancel");
  await expect(slider).toHaveAttribute("aria-valuenow","0");
  await expect(slider).not.toHaveAttribute("data-dragging","true");
  await slider.tap();
  await expect(slider).toHaveAttribute("aria-valuenow","100");
  console.log("Touch cancellation and re-grab passed");
} finally {
  await browser.close();
}
