/* What the crash does to the page: everything on screen breaks off, falls and piles up, until you press Enter. */
const rubble = (() => {
  const GRAVITY = 2700;
  const COLUMN = 5;
  /** How much of the screen the pile fills, counting only the boxes; the letters come on top. */
  const PILE = 0.2;
  const rand = (low, high) => low + Math.random() * (high - low);
  const ratio = () => Math.min(2, devicePixelRatio || 1);
  let running = false;

  /* ---------- taking the page apart ---------- */

  /** The part of the screen an element can show in, so nothing falls that couldn't be seen. */
  function windowOf(el) {
    const bar = document.querySelector(".bar").getBoundingClientRect();
    const view = {
      left: 0,
      top: el.closest(".bar") ? 0 : bar.bottom,
      right: innerWidth,
      bottom: innerHeight,
    };
    for (let up = el.closest(".app *"); up; up = up.parentElement) {
      if (!/auto|hidden|scroll/.test(getComputedStyle(up).overflowY)) continue;
      const box = up.getBoundingClientRect();
      view.left = Math.max(view.left, box.left);
      view.top = Math.max(view.top, box.top);
      view.right = Math.min(view.right, box.right);
      view.bottom = Math.min(view.bottom, box.bottom);
      if (up.id === "app") break;
    }
    return view;
  }

  const inside = (box, view) => {
    const x = box.left + box.width / 2;
    const y = box.top + box.height / 2;
    return x > view.left && x < view.right && y > view.top && y < view.bottom;
  };

  /** A letter drawn once, then moved as a picture. */
  function letters(node, style, view, add, sprites) {
    const range = document.createRange();
    const text = node.data;
    const font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
    for (let i = 0; i < text.length; i++) {
      if (/\s/.test(text[i])) continue;
      range.setStart(node, i);
      range.setEnd(node, i + 1);
      const box = range.getBoundingClientRect();
      if (!box.width || !inside(box, view)) continue;
      const key = `${text[i]}|${style.color}|${font}`;
      let sprite = sprites.get(key);
      if (!sprite) {
        const scale = ratio();
        sprite = document.createElement("canvas");
        sprite.width = Math.ceil((box.width + 4) * scale);
        sprite.height = Math.ceil(box.height * scale);
        const pen = sprite.getContext("2d");
        pen.scale(scale, scale);
        pen.font = font;
        pen.fillStyle = style.color;
        const size = pen.measureText(text[i]);
        const up = size.fontBoundingBoxAscent;
        const down = size.fontBoundingBoxDescent;
        pen.fillText(text[i], 2, (box.height - up - down) / 2 + up);
        sprites.set(key, sprite);
      }
      add(box, {
        sprite,
        tall: parseFloat(style.fontSize) * 0.6,
        letter: true,
      });
    }
  }

  /** The first colour of a box: its background, a gradient's first stop, or an SVG shape's fill. */
  function paintOf(el, style) {
    if (el instanceof SVGElement) return el.matches("rect") ? style.fill : null;
    if (!/^(transparent|rgba\(.*, 0\))$/.test(style.backgroundColor))
      return style.backgroundColor;
    return (
      style.backgroundImage.match(/(?:rgba?|color|oklab)\([^)]*\)/)?.[0] ?? null
    );
  }

  /** Small boxes fall whole; a big one breaks into shards. */
  function boxes(el, style, view, add) {
    const box = el.getBoundingClientRect();
    if (box.width < 3 || box.height < 3) return;
    if (el instanceof HTMLImageElement) {
      if (inside(box, view)) add(box, { image: el });
      return;
    }
    const line = parseFloat(style.borderTopWidth) ? style.borderTopColor : null;
    const fill = paintOf(el, style);
    if (!fill && !line) return;
    const round = parseFloat(style.borderTopLeftRadius) || 0;
    if (box.width <= 190 && box.height <= 100) {
      if (inside(box, view)) add(box, { fill, line, round });
      return;
    }
    if (!fill) return;
    const across = Math.max(1, Math.round(box.width / rand(80, 120)));
    const down = Math.max(1, Math.round(box.height / rand(60, 90)));
    // The corners the shards share, moved about so the cracks aren't straight.
    const at = (i, j) => [
      box.left + (box.width * i) / across + (i % across ? rand(-22, 22) : 0),
      box.top + (box.height * j) / down + (j % down ? rand(-16, 16) : 0),
    ];
    const grid = Array.from({ length: across + 1 }, (_, i) =>
      Array.from({ length: down + 1 }, (_, j) => at(i, j)),
    );
    for (let i = 0; i < across; i++)
      for (let j = 0; j < down; j++) {
        const corners = [
          grid[i][j],
          grid[i + 1][j],
          grid[i + 1][j + 1],
          grid[i][j + 1],
        ];
        const xs = corners.map((c) => c[0]);
        const ys = corners.map((c) => c[1]);
        const left = Math.min(...xs);
        const top = Math.min(...ys);
        const width = Math.max(...xs) - left;
        const height = Math.max(...ys) - top;
        const part = { left, top, width, height };
        if (!inside(part, view)) continue;
        const shape = corners.map(([x, y]) => [
          x - left - width / 2,
          y - top - height / 2,
        ]);
        add(part, { fill, shape });
      }
  }

  function takeApart(from) {
    const pieces = [];
    const sprites = new Map();
    const add = (box, look) => {
      const x = box.left + box.width / 2;
      const y = box.top + box.height / 2;
      const far = Math.hypot(x - from.x, y - from.y);
      pieces.push({
        ...look,
        home: { x, y },
        x,
        y,
        w: box.width,
        h: box.height,
        a: 0,
        size: 1,
        end: 1,
        // The break runs outwards from the key that was pressed.
        wait: 0.12 + far / 2600 + Math.random() * 0.16,
        vx: ((x - from.x) / (far + 80)) * rand(20, 260) + rand(-60, 60),
        vy: rand(-260, 40),
        va: rand(-5, 5),
        down: false,
      });
    };
    const walk = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
    );
    const styles = new Map();
    const styleOf = (el) => {
      if (!styles.has(el))
        styles.set(el, { css: getComputedStyle(el), view: windowOf(el) });
      return styles.get(el);
    };
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const el = node.nodeType === 3 ? node.parentElement : node;
      if (el.closest("script, noscript, dialog, .skip, [hidden]")) continue;
      const { css, view } = styleOf(el);
      if (css.display === "none" || css.visibility === "hidden") continue;
      if (node === el) boxes(el, css, view, add);
      else if (node.data.trim()) letters(node, css, view, add, sprites);
    }
    // Shrunk as they fall, or the boxes alone would fill the screen again.
    const area = pieces
      .filter((p) => !p.letter)
      .reduce((sum, p) => sum + p.w * p.h, 0);
    const fit = Math.sqrt((innerWidth * innerHeight * PILE) / (area || 1));
    for (const p of pieces)
      if (!p.letter) p.end = Math.min(1, p.w * p.h > 3000 ? fit * 0.9 : 0.85);
    return pieces;
  }

  /* ---------- drawing and falling ---------- */

  function draw(pen, p) {
    pen.save();
    pen.translate(p.x, p.y);
    pen.rotate(p.a);
    pen.scale(p.size, p.size);
    if (p.sprite) pen.drawImage(p.sprite, -p.w / 2 - 2, -p.h / 2, p.w + 4, p.h);
    else if (p.image) pen.drawImage(p.image, -p.w / 2, -p.h / 2, p.w, p.h);
    else {
      pen.beginPath();
      if (p.shape) {
        for (const [x, y] of p.shape) pen.lineTo(x, y);
        pen.closePath();
      } else
        pen.roundRect(
          -p.w / 2,
          -p.h / 2,
          p.w,
          p.h,
          Math.min(p.round, p.w / 2, p.h / 2),
        );
      if (p.fill) {
        pen.fillStyle = p.fill;
        pen.fill();
      }
      pen.lineWidth = 1 / p.size;
      pen.strokeStyle = p.line ?? (p.down || p.a ? "#4a4a4a" : "transparent");
      pen.stroke();
    }
    pen.restore();
  }

  /** The pile as a row of columns: a piece lands on the highest one below it, or slides off to a lower side. */
  function pileOf(width, height) {
    const tops = new Float32Array(Math.ceil(width / COLUMN) + 1);
    const last = tops.length - 1;
    const column = (x) => Math.max(0, Math.min(last, Math.round(x / COLUMN)));
    const highest = (x, half) => {
      let top = 0;
      for (let i = column(x - half); i <= column(x + half); i++)
        top = Math.max(top, tops[i]);
      return top;
    };
    const spread = (p) => Math.max(3, (p.w * p.size) / 2) * 0.8;
    const thick = (p) => (p.letter ? p.tall : p.h * p.size) / 2;
    return {
      /** Measures the pile again from the pieces that still lie in it. */
      measure(pieces) {
        tops.fill(0);
        for (const p of pieces) {
          if (!p.down) continue;
          const top = height - p.y + thick(p) * 0.45;
          const half = spread(p);
          for (let i = column(p.x - half); i <= column(p.x + half); i++)
            tops[i] = Math.max(tops[i], top);
        }
      },
      land(p, dt) {
        const half = spread(p);
        const tall = thick(p);
        const top = highest(p.x, half);
        if (p.y + tall < height - top) return;
        const left = highest(p.x - half * 2 - 6, half);
        const right = highest(p.x + half * 2 + 6, half);
        const low = Math.min(left, right);
        const side = left < right ? -1 : 1;
        const edge = side < 0 ? p.x < half * 2 : p.x > width - half * 2;
        if (top - low > tall * 1.4 + 5 && !edge && p.slides++ < 60) {
          p.x += side * (90 + half) * dt * 4;
          p.y = Math.min(p.y, height - top - tall + 3);
          p.vy = 60;
          p.a += side * dt * 6;
          return;
        }
        p.down = true;
        p.y = height - top - tall * 0.8;
        for (let i = column(p.x - half); i <= column(p.x + half); i++)
          tops[i] = Math.max(tops[i], top + tall * 1.25);
      },
    };
  }

  /**
   * Breaks the page and calls `rebuilt` once the visitor has put it back.
   * With reduced motion, or where it can't be drawn, it calls it at once.
   */
  function fall(rebuilt) {
    const canvas = document.createElement("canvas");
    const pen = canvas.getContext("2d");
    if (running || still.matches || !pen?.roundRect) return rebuilt();
    running = true;
    const width = innerWidth;
    const height = innerHeight;
    const key = document.getElementById("enter").getBoundingClientRect();
    const pieces = takeApart({
      x: key.left + key.width / 2,
      y: Math.min(height, key.top + key.height / 2),
    });
    const before = document.activeElement;

    canvas.width = width * ratio();
    canvas.height = height * ratio();
    const again = h(
      "button",
      { type: "button", class: "btn", onclick: rebuild },
      "Enter",
    );
    const ask = h(
      "div",
      { class: "rubble-ask", hidden: true },
      h("p", null, "Well. That was the website."),
      h("p", { class: "line" }, "> put it back"),
      again,
    );
    const layer = h(
      "div",
      { class: "rubble", role: "dialog", "aria-label": "The page crashed" },
      canvas,
      ask,
    );
    document.body.append(layer);
    document.documentElement.classList.add("crumbled");

    const pile = pileOf(width, height);
    for (const p of pieces) p.slides = 0;
    let building = 0;
    let begun = performance.now();
    let then = begun;
    let frame = requestAnimationFrame(step);

    function step(now) {
      const dt = Math.min(0.032, (now - then) / 1000);
      then = now;
      const time = (now - begun) / 1000;
      let moving = false;
      for (const p of pieces) {
        if (building) {
          const t = Math.max(0, Math.min(1, (time - p.wait) / 0.75));
          const k = 1 - (1 - t) ** 3;
          p.x = p.from.x + (p.home.x - p.from.x) * k;
          p.y = p.from.y + (p.home.y - p.from.y) * k;
          p.a = p.from.a * (1 - k);
          p.size = p.from.size + (1 - p.from.size) * k;
          if (t < 1) moving = true;
          continue;
        }
        if (p.down) continue;
        moving = true;
        if (time < p.wait) continue;
        p.vy += GRAVITY * dt;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.a += p.va * dt;
        p.size += (p.end - p.size) * Math.min(1, dt * 5);
        if (p.x < 6 || p.x > width - 6) {
          p.x = Math.max(6, Math.min(width - 6, p.x));
          p.vx *= -0.4;
        }
        pile.land(p, dt);
      }
      const shake = !building && time < 0.4 ? (0.4 - time) * 16 : 0;
      pen.setTransform(ratio(), 0, 0, ratio(), 0, 0);
      pen.clearRect(0, 0, width, height);
      pen.translate(rand(-shake, shake), rand(-shake, shake));
      for (const p of pieces) draw(pen, p);
      if (building && !moving) return finish();
      if (!moving || time > 2.4) offer();
      frame = moving ? requestAnimationFrame(step) : 0;
    }

    function offer() {
      if (building || !ask.hidden) return;
      ask.hidden = false;
      again.focus({ preventScroll: true });
    }

    function rebuild() {
      if (building) return;
      emit("enter");
      building = 1;
      ask.hidden = true;
      begun = then = performance.now();
      for (const p of pieces) {
        p.from = { x: p.x, y: p.y, a: p.a % (Math.PI * 2), size: p.size };
        p.wait = ((height - p.home.y) / height) * 0.35 + Math.random() * 0.12;
      }
      if (!frame) frame = requestAnimationFrame(step);
    }

    function finish() {
      cancelAnimationFrame(frame);
      removeEventListener("resize", finish);
      removeEventListener("keydown", onEnter);
      layer.remove();
      document.documentElement.classList.remove("crumbled");
      running = false;
      if (before?.isConnected) before.focus({ preventScroll: true });
      rebuilt();
    }

    // A click in the rubble throws the pieces near it up again.
    canvas.addEventListener("pointerdown", (e) => {
      // The focus stays on the button, so Enter still works.
      e.preventDefault();
      if (building) return;
      for (const p of pieces) {
        const far = Math.hypot(p.x - e.clientX, p.y - e.clientY);
        if (!p.down || far > 110) continue;
        p.down = false;
        p.slides = 0;
        p.vy = -rand(500, 1000) * (1 - far / 160);
        p.vx = (p.x - e.clientX) * rand(2, 6);
        p.va = rand(-9, 9);
      }
      pile.measure(pieces);
      then = performance.now();
      if (!frame) frame = requestAnimationFrame(step);
    });
    function onEnter(e) {
      if (e.key !== "Enter" || e.repeat || ask.hidden) return;
      e.preventDefault();
      rebuild();
    }
    addEventListener("keydown", onEnter);
    for (const type of ["wheel", "touchmove"])
      layer.addEventListener(type, (e) => e.preventDefault(), {
        passive: false,
      });
    // The page moved under the pieces, so their places are wrong: back to the page at once.
    addEventListener("resize", finish);
  }

  return { fall };
})();
