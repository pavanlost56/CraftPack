import { archiveMotion, travel } from "./archiveMotion";
import { animate } from "motion/mini";
import { useLayoutEffect, useRef } from "react";
import gsap from "gsap";
import { Parcel } from "./Parcel";

const clamp = gsap.utils.clamp(0, 1);

export function Zipper() {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const container = root.current!;
    const element = container.querySelector<HTMLSpanElement>(".dragZone")!;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const $ = gsap.utils.selector(container);
    const timeline = archiveMotion(container, element);
    $(".looseFile").forEach((el, i) => {
      // Start below the front lip. Separate the sheets before lifting them out.
      const at = 0.34 + i * 0.055;
      timeline
        .fromTo(
          el,
          { x: 269 + i * 38, y: 278, scale: 0.46, opacity: 0 },
          {
            x: 233 + i * 71,
            y: 188,
            scale: 0.68,
            opacity: 1,
            duration: 0.23,
            ease: "power1.out",
          },
          at,
        )
        .to(
          el,
          {
            x: [76, 289, 509][i],
            y: [95, 127, 75][i],
            rotation: [-13, 0, 12][i],
            scale: 1.1,
            duration: 1 - at - 0.23,
            ease: "power1.inOut",
          },
          at + 0.23,
        );
    });
    let tween: gsap.core.Tween | undefined;
    let pointer: number | undefined,
      origin = 0,
      start = 0,
      distance = 1,
      moved = false;
    let pending = 0,
      frame = 0;
    function update(value: number) {
      const clamped = clamp(value);
      if (
        clamped === timeline.progress() &&
        element.hasAttribute("aria-valuetext")
      )
        return;
      timeline.progress(clamped);
      const percent = Math.round(timeline.progress() * 100);
      element.setAttribute("aria-valuenow", String(percent));
      element.setAttribute(
        "aria-valuetext",
        percent === 100
          ? "Extracted"
          : percent === 0
            ? "Compressed"
            : percent + "% open",
      );
    }
    function go(to: number) {
      tween?.kill();
      const value = { n: timeline.progress() };
      if (reduced.matches) update(to);
      else
        tween = gsap.to(value, {
          n: clamp(to),
          duration: 0.14 + 0.45 * Math.abs(to - value.n),
          ease: "power2.out",
          onUpdate: () => update(value.n),
        });
    }
    let press: ReturnType<typeof animate> | undefined;
    function down(e: PointerEvent) {
      if (!e.isPrimary || e.button !== 0 || pointer !== undefined) return;
      tween?.kill();
      origin = e.clientY;
      start = timeline.progress();
      moved = false;
      distance = (container.getBoundingClientRect().width * travel) / 640;
      pointer = e.pointerId;
      element.dataset.pointer = "true";
      element.focus({ preventScroll: true });
      element.setPointerCapture(pointer);
      if (!reduced.matches) {
        press?.cancel();
        press = animate(
          container.querySelector<SVGElement>(".tabMetal")!,
          { opacity: [0.76, 1] },
          { duration: 0.16 },
        );
      }
      element.dataset.dragging = "true";
    }
    function move(e: PointerEvent) {
      if (pointer !== e.pointerId) return;
      if (Math.abs(e.clientY - origin) > 3) moved = true;
      if (!moved) return;
      pending = start + (e.clientY - origin) / distance;
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          update(pending);
        });
    }
    function end(e: PointerEvent) {
      if (e.pointerId !== pointer) return;
      cancelAnimationFrame(frame);
      frame = 0;
      pointer = undefined;
      delete element.dataset.dragging;
      if (e.type !== "pointerup") {
        update(start);
        return;
      }
      if (moved || Math.abs(e.clientY - origin) > 3) {
        update(start + (e.clientY - origin) / distance);
      } else go(start >= 0.5 ? 0 : 1);
    }
    function key(e: KeyboardEvent) {
      delete element.dataset.pointer;
      if (pointer !== undefined) return;
      const p = timeline.progress();
      const target = (
        {
          ArrowDown: p + 0.1,
          ArrowRight: p + 0.1,
          ArrowUp: p - 0.1,
          ArrowLeft: p - 0.1,
          Home: 0,
          End: 1,
          Enter: p >= 0.5 ? 0 : 1,
          " ": p >= 0.5 ? 0 : 1,
        } as Record<string, number>
      )[e.key];
      if (target === undefined) return;
      e.preventDefault();
      if (e.key.startsWith("Arrow")) {
        tween?.kill();
        update(target);
      } else go(target);
    }
    let visible = true;
    function pause() {
      const stop = !visible || document.hidden;
      tween?.paused(stop);
      container.classList.toggle("paused", stop);
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      pause();
    });
    observer.observe(container);
    document.addEventListener("visibilitychange", pause);
    function blur() {
      delete element.dataset.pointer;
    }
    element.addEventListener("blur", blur);
    update(0);
    element.addEventListener("pointerdown", down);
    element.addEventListener("pointermove", move);
    element.addEventListener("pointerup", end);
    element.addEventListener("pointercancel", end);
    element.addEventListener("lostpointercapture", end);
    element.addEventListener("keydown", key);
    return () => {
      cancelAnimationFrame(frame);
      tween?.kill();
      observer.disconnect();
      document.removeEventListener("visibilitychange", pause);
      element.removeEventListener("blur", blur);
      timeline.revert();
      element.removeEventListener("pointerdown", down);
      element.removeEventListener("pointermove", move);
      element.removeEventListener("pointerup", end);
      element.removeEventListener("pointercancel", end);
      element.removeEventListener("lostpointercapture", end);
      press?.cancel();
      element.removeEventListener("keydown", key);
    };
  }, []);
  return (
    <div ref={root} className="visual">
      <Parcel />
      <span
        className="dragZone"
        role="slider"
        tabIndex={0}
        aria-label="Archive zipper"
        aria-orientation="vertical"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={0}
        aria-describedby="zip-help"
      />
      <span id="zip-help" className="sr-only">
        Drag down to extract or up to compress. Use arrows for fine control,
        Space to toggle, Home to close or End to open.
      </span>
    </div>
  );
}
