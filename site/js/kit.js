/* Small helpers the other scripts share. */
const still = matchMedia("(prefers-reduced-motion: reduce)");
const COLOURS = {
  terracotta: "#d97757",
  blue: "#4d94ff",
  green: "#45d062",
  purple: "#a970ff",
  yellow: "#ffc21a",
  rose: "#ff5c9d",
  teal: "#14d3c5",
  silver: "#c6ccd6",
};

/** Builds an element; strings are always text, never markup. */
function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === false) continue;
    if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
    else if (key === "c") el.style.setProperty("--c", value);
    else if (key === "value") el.value = value;
    else el.setAttribute(key, value === true ? "" : value);
  }
  el.append(
    ...kids.flat(Infinity).filter((k) => k !== null && k !== undefined),
  );
  return el;
}

/** Kept for this browser tab only, or with `always` for the next ones too. Storage can be blocked, and then nothing is kept. */
const store = {
  get(key, always = false) {
    try {
      return JSON.parse((always ? localStorage : sessionStorage).getItem(key));
    } catch {
      return null;
    }
  },
  set(key, value, always = false) {
    try {
      const kept = always ? localStorage : sessionStorage;
      kept.setItem(key, JSON.stringify(value));
    } catch {
      // The page works without it.
    }
  },
};

/**
 * While nobody touches the page for a while, `quiet` on the root element stops what moves by itself.
 * One timer at a time looks when the last touch was, since a pointer sends hundreds a second.
 */
const presence = (() => {
  const QUIET = 20e3;
  const root = document.documentElement;
  let last = 0;
  let timer = 0;
  function check() {
    const left = last + QUIET - Date.now();
    timer = left > 0 ? setTimeout(check, left) : 0;
    if (!timer) root.classList.add("quiet");
  }
  function touch() {
    last = Date.now();
    if (timer) return;
    if (root.classList.contains("quiet")) {
      root.classList.remove("quiet");
      emit("awake");
    }
    timer = setTimeout(check, QUIET);
  }
  for (const type of [
    "pointermove",
    "pointerdown",
    "keydown",
    "wheel",
    "scroll",
  ])
    addEventListener(type, touch, { passive: true, capture: true });
  touch();
  return { quiet: () => !timer };
})();

const isMac = /Mac|iPhone|iPad/.test(navigator.userAgent);

/**
 * Page-wide events: "tell" for the prompt's answer, "found" for a find, "enter" for a press,
 * "awake" when someone is back at a quiet page.
 */
const bus = new EventTarget();
const emit = (name, detail) =>
  bus.dispatchEvent(new CustomEvent(name, { detail }));
const on = (name, fn) => bus.addEventListener(name, (e) => fn(e.detail));
