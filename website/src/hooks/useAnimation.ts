import { useEffect } from "react";

// Native scrolling leaves touch, keyboard, anchors and overlay scroll locks in sync.
export function useAnimation() {
  useEffect(() => {
    const observer = new IntersectionObserver((entries) => {
      for (const { target, isIntersecting } of entries)
        if (isIntersecting) {
          target.classList.add("revealed");
          observer.unobserve(target);
        }
    });
    document
      .querySelectorAll(".engine,.blockSpace h2")
      .forEach((el) => observer.observe(el));
    return () => observer.disconnect();
  }, []);
}
