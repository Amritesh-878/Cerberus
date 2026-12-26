/* Three heads on a ledge. They watch the pointer, get bored and duck when poked. */
const heads = (() => {
  const NAMES = ["Left", "Middle", "Right"];
  const POKED = [
    "Left ducked. The other two saw nothing.",
    "Middle would like it known that it was working.",
    "Right does the weekends. It isn't the weekend.",
  ];
  /** The icon's chevron and cursor, which make a face if you let them. */
  function face() {
    const NS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(NS, "svg");
    svg.setAttribute("viewBox", "0 0 34 22");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS(NS, "path");
    path.setAttribute("d", "M4 4l9 7-9 7M20 18h9");
    svg.append(path);
    return svg;
  }

  const all = [];
  let poked = new Set();
  let idle = 0;

  function look(x, y) {
    for (const head of all) {
      const box = head.ledge.getBoundingClientRect();
      if (box.bottom < -200 || box.top > innerHeight + 200) continue;
      const own = head.el.offsetLeft + head.el.offsetWidth / 2;
      const dx = x - box.left - own;
      const dy = y - box.bottom + 20;
      const far = Math.hypot(dx, dy) || 1;
      const near = Math.min(1, far / 160);
      const set = (name, value) => head.el.style.setProperty(name, value);
      // Straight above or below, a head keeps the side it already faces.
      if (Math.abs(dx) > 24) set("--side", dx < 0 ? -1 : 1);
      set("--x", `${(dx / far) * near * 13}px`);
      set("--y", `${(dy / far) * near * 6}px`);
    }
  }

  function mood(name) {
    for (const head of all) head.ledge.dataset.mood = name;
  }

  function wake() {
    clearTimeout(idle);
    if (all[0]?.ledge.dataset.mood === "bored") mood("");
    idle = setTimeout(() => mood("bored"), 40e3);
  }

  function duck(head) {
    head.el.classList.add("down");
    clearTimeout(head.timer);
    head.timer = setTimeout(() => head.el.classList.remove("down"), 1900);
  }

  function poke(head) {
    duck(head);
    poked.add(head.i);
    if (poked.size === 3) {
      poked = new Set();
      emit("found", "terracotta");
      emit("tell", "All three down. Nobody is guarding anything. One moment.");
    } else emit("tell", POKED[head.i]);
  }

  function pull(head) {
    let from = null;
    let far = 0;
    const el = head.el;
    el.addEventListener("pointerdown", (e) => {
      from = e.clientY;
      far = 0;
      el.setPointerCapture(e.pointerId);
    });
    el.addEventListener("pointermove", (e) => {
      if (from === null) return;
      const up = Math.max(0, from - e.clientY);
      far = Math.max(far, up);
      el.style.setProperty("--pull", `${34 * (1 - Math.exp(-up / 60))}px`);
      el.classList.toggle("held", up > 0);
    });
    const drop = () => {
      from = null;
      el.classList.remove("held");
      el.style.setProperty("--pull", "0px");
    };
    el.addEventListener("pointerup", drop);
    el.addEventListener("pointercancel", drop);
    el.addEventListener("click", () => {
      if (far > 12) emit("tell", "It's attached. They all are, to each other.");
      else poke(head);
      far = 0;
    });
  }

  for (const ledge of document.querySelectorAll(".ledge"))
    NAMES.forEach((name, i) => {
      const el = h(
        "button",
        {
          type: "button",
          class: "head",
          "aria-label": `${name} head`,
          style: `--i:${i}`,
        },
        h("span", { class: "face" }, h("i", null, face())),
      );
      const head = { el, ledge, i, timer: 0 };
      ledge.append(el);
      all.push(head);
      pull(head);
    });

  if (!still.matches) {
    let frame = 0;
    const follow = (e) => {
      wake();
      const { clientX, clientY } = e;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => look(clientX, clientY));
    };
    addEventListener("pointermove", follow, { passive: true });
    addEventListener("pointerdown", follow, { passive: true });
    addEventListener("keydown", wake);
    wake();
  }

  return {
    mood,
    duckAll: () => all.forEach(duck),
    lookAt(el) {
      if (still.matches || !el) return;
      const box = el.getBoundingClientRect();
      look(box.left + box.width / 2, box.top + box.height / 2);
    },
  };
})();
