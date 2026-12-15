// Dragging inside the window, with pointer events: Tauri's native file drop disables HTML5 drag
// and drop on Windows. Targets carry data-drop="…"; the label follows the pointer.
class Drag {
  on = $state(false);
  kind = $state("");
  label = $state("");
  over = $state("");
  x = $state(0);
  y = $state(0);

  /** Call on pointerdown; the drag begins after a few pixels. */
  start(e: PointerEvent, kind: string, label: () => string, drop: (target: string, e: PointerEvent) => void) {
    if (e.button !== 0) return;
    const [x0, y0] = [e.clientX, e.clientY];
    const find = (m: PointerEvent) => (document.elementFromPoint(m.clientX, m.clientY)?.closest("[data-drop]") as HTMLElement | null)?.dataset.drop ?? "";
    const move = (m: PointerEvent) => {
      if (!this.on) {
        if (Math.hypot(m.clientX - x0, m.clientY - y0) < 6) return;
        this.on = true;
        this.kind = kind;
        this.label = label();
        // the mail frames would swallow the pointer
        document.body.classList.add("dragging");
      }
      m.preventDefault();
      this.x = m.clientX;
      this.y = m.clientY;
      this.over = find(m);
    };
    const end = (m: Event) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      window.removeEventListener("keydown", esc, true);
      const was = this.on && m.type === "pointerup";
      const target = this.over;
      this.on = false;
      this.over = "";
      document.body.classList.remove("dragging");
      if (was) {
        // the click that follows is not one
        const stop = (c: Event) => (c.stopPropagation(), c.preventDefault());
        window.addEventListener("click", stop, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", stop, true), 50);
        if (target) drop(target, m as PointerEvent);
      }
    };
    const esc = (k: KeyboardEvent) => k.key === "Escape" && (k.stopPropagation(), end(k));
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    window.addEventListener("keydown", esc, true);
  }
}
export const drag = new Drag();
