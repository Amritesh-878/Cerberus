/* The ways the page can break. Each sets how the pieces start; the pile and the way back are rubble.js's. */
/* global pieces */
/* exported breaks */
const breaks = (() => {
  const { rand } = pieces;
  const GRAVITY = 2700;
  const KEY = "cerberus-breaks";
  /** Breaks off outwards from the key and falls. */
  const crumble = {
    begin({ list, key }) {
      for (const p of list) {
        const dx = p.x - key.x;
        const far = Math.hypot(dx, p.y - key.y);
        p.wait = 0.12 + far / 2600 + Math.random() * 0.16;
        p.vx = (dx / (far + 80)) * rand(20, 260) + rand(-60, 60);
        p.vy = rand(-260, 40);
        p.va = rand(-5, 5);
      }
    },
  };

  /* ---------- which one comes next ---------- */

  const ALL = { crumble };
  const names = Object.keys(ALL);
  let deck = null;

  /** Like cards: all of them in a random order, then shuffled again, and never one twice in a row. */
  function next() {
    deck ??= store.get(KEY);
    const last = names.find((name) => name === deck?.last);
    let left = (Array.isArray(deck?.left) ? deck.left : []).filter((name) =>
      names.includes(name),
    );
    if (!left.length) {
      left = [...names];
      for (let i = left.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [left[i], left[j]] = [left[j], left[i]];
      }
      if (left[0] === last) left.push(left.shift());
    }
    const [name] = left;
    deck = { left: left.slice(1), last: name };
    store.set(KEY, deck);
    return { drop: 0, bounce: 0, ...ALL[name], name };
  }

  return { next, GRAVITY };
})();
