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

/** Kept for this browser tab only. Storage can be blocked, and then nothing is kept. */
const store = {
  get(key) {
    try {
      return JSON.parse(sessionStorage.getItem(key));
    } catch {
      return null;
    }
  },
  set(key, value) {
    try {
      sessionStorage.setItem(key, JSON.stringify(value));
    } catch {
      // The page works without it.
    }
  },
};

const isMac = /Mac|iPhone|iPad/.test(navigator.userAgent);

/** Page-wide events: "tell" for the prompt's answer, "found" for a find, "enter" for a press. */
const bus = new EventTarget();
const emit = (name, detail) =>
  bus.dispatchEvent(new CustomEvent(name, { detail }));
const on = (name, fn) => bus.addEventListener(name, (e) => fn(e.detail));
