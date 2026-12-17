import gsap from "gsap";
export const travel = 158;
// One unit of time represents a complete pull. Both scenes scrub this timeline.
export function archiveMotion(container: Element, element?: HTMLElement) {
  const $ = gsap.utils.selector(container);
  const timeline = gsap.timeline({
    paused: true,
    defaults: { ease: "none" },
  });
  timeline
    .to($(".slider"), { y: travel, duration: 1 }, 0)
    .to($(".opening"), { strokeDashoffset: 0, duration: 1 }, 0)
    .to(
      $(".lid"),
      { svgOrigin: "320 90", y: -65, scaleY: 0.48, duration: 0.74 },
      0.26,
    )
    .to(
      $(".archiveSheet"),
      {
        y: (i, el) => Number(el.dataset.start) - 9 * (5 - i),
        duration: 0.65,
      },
      0.25,
    );
  $(".tooth").forEach((el, i) =>
    timeline.to(
      el,
      { x: i % 2 ? 219 : 241, duration: 0.08 },
      Math.max(0, (i * 9.4 - 21) / 182),
    ),
  );

  if (element)
    timeline.to(element, { yPercent: (travel / 146) * 100, duration: 1 }, 0);
  return timeline;
}
