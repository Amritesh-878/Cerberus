/* What the crash does to the page: everything on screen breaks off, falls and piles up, until you press Enter. */
const rubble = (() => {
  const GRAVITY = 2700;
  /** How much of the screen the boxes fill once they lie in the pile. */
  const PILE = 0.2;
  /** Seconds of falling after which the pile stays as it is, and the most a slow device may take to get there. */
  const SETTLED = 4.5;
  const LIMIT = 7.5;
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
    const small = box.width <= 190 && box.height <= 100;
    const long = Math.max(box.width / box.height, box.height / box.width);
    if (small && long < 2) {
      if (inside(box, view)) add(box, { fill, line, round });
      return;
    }
    if (!fill) return;
    // A long box breaks into lengths, so every piece can roll.
    const side = Math.max(5, Math.min(box.width, box.height) * 1.3);
    const count = (length, big) =>
      Math.max(1, Math.round(length / (small ? side : big)));
    const across = count(box.width, rand(80, 120));
    const down = count(box.height, rand(60, 90));
    const crack = (length, parts) => Math.min(22, (length / parts) * 0.2);
    const cx = crack(box.width, across);
    const cy = crack(box.height, down);
    // The corners the shards share, moved about so the cracks aren't straight.
    const at = (i, j) => [
      box.left + (box.width * i) / across + (i % across ? rand(-cx, cx) : 0),
      box.top + (box.height * j) / down + (j % down ? rand(-cy, cy) : 0),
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
        solid: false,
        asleep: false,
        still: 0,
        free: false,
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
      pen.strokeStyle = p.line ?? (p.solid || p.a ? "#4a4a4a" : "transparent");
      pen.stroke();
    }
    pen.restore();
  }

  /**
   * The falling and the pile. A piece is a disc to the others: it passes them while it falls, and pushes, rolls
   * and rests once it has touched the floor or something lying on it. One that has stopped sleeps until it is hit.
   */
  function worldOf(pieces, width, height) {
    const CELL = 56;
    const cells = new Map();
    for (const p of pieces) {
      const flat = p.letter ? p.tall * 1.15 : Math.sqrt(p.w * p.h);
      p.full = Math.max(2.5, flat / 2);
      p.sx = p.sy = -1e4;
    }
    const radius = (p) => p.full * (p.letter ? 1 : p.size);
    const cellOf = (x, y) =>
      (Math.floor(x / CELL) + 1) * 4096 + Math.floor(y / CELL) + 64;

    function sortIntoCells() {
      cells.clear();
      for (const p of pieces) {
        if (!p.solid) continue;
        const key = cellOf(p.x, p.y);
        const cell = cells.get(key);
        if (cell) cell.push(p);
        else cells.set(key, [p]);
      }
    }

    function touch(p, q, calm) {
      const dx = p.x - q.x;
      const dy = p.y - q.y;
      const reach = p.r + q.r;
      const square = dx * dx + dy * dy;
      if (square >= reach * reach) return;
      if (q.free) return;
      if (!p.solid) {
        p.solid = true;
        p.vx *= 0.4;
      }
      const far = Math.sqrt(square) || 0.01;
      const nx = square ? dx / far : rand(-1, 1);
      const ny = square ? dy / far : -1;
      // A hit wakes what it lands on, less easily as the pile grows old.
      if (q.asleep && p.vy * p.vy + p.vx * p.vx > 70000 * calm && p.r > q.r / 2)
        wake(q);
      const heavy = q.asleep ? 0 : (p.r * p.r) / (p.r * p.r + q.r * q.r);
      const push = Math.min(4, (reach - far) * 0.5);
      p.x += nx * push * (1 - heavy);
      p.y += ny * push * (1 - heavy);
      q.x -= nx * push * heavy;
      q.y -= ny * push * heavy;
      // Friction: the two lose part of how fast they slide along each other.
      const tx = -ny;
      const ty = nx;
      const slide =
        ((p.x - p.px - (q.x - q.px)) * tx + (p.y - p.py - (q.y - q.py)) * ty) *
        0.3;
      p.x -= tx * slide * (1 - heavy);
      p.y -= ty * slide * (1 - heavy);
      q.x += tx * slide * heavy;
      q.y += ty * slide * heavy;
      p.rests = true;
      if (!q.asleep) q.rests = true;
      // Only something underneath lets a piece go to sleep.
      if (ny < -0.25) p.held = true;
      if (ny > 0.25) q.held = true;
    }

    function wake(p) {
      p.asleep = false;
      p.still = 0;
    }

    /** `time` runs from the break and `age` from the last blow, which the pile needs to settle again. */
    function step(dt, time, age) {
      // From 1 to 3 over time: an old pile gives up moving sooner.
      const calm = 1 + Math.min(2, Math.max(0, age - 2.6));
      let awake = 0;
      for (const p of pieces) {
        if (p.asleep) {
          p.px = p.x;
          p.py = p.y;
          continue;
        }
        awake++;
        p.r = radius(p);
        p.px = p.x;
        p.py = p.y;
        p.rests = p.held = false;
        if (p.vy > 0) p.free = false;
        if (time < p.wait) continue;
        p.vy += GRAVITY * dt;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.size += (p.end - p.size) * Math.min(1, dt * 7);
      }
      sortIntoCells();
      for (let round = 0; round < 3; round++)
        for (const p of pieces) {
          if (p.asleep || time < p.wait) continue;
          if (p.y > -40 && !p.free)
            for (let i = -1; i <= 1; i++)
              for (let j = -1; j <= 1; j++) {
                const cell = cells.get(cellOf(p.x + i * CELL, p.y + j * CELL));
                if (cell) for (const q of cell) if (q !== p) touch(p, q, calm);
              }
          if (p.y > height - p.r) {
            p.y = height - p.r;
            p.solid = p.rests = p.held = true;
            p.x -= (p.x - p.px) * 0.25;
          }
          p.x = Math.max(p.r, Math.min(width - p.r, p.x));
        }
      for (const p of pieces) {
        if (p.asleep || time < p.wait) continue;
        const vx = (p.x - p.px) / dt;
        const vy = (p.y - p.py) / dt;
        if (!p.rests) {
          p.vx = vx;
          p.a += p.va * dt;
          p.still = 0;
          continue;
        }
        // Being pushed out of another piece moves it, but must not throw it.
        p.vx = Math.max(-420, Math.min(420, vx)) * (1 - 0.05 * calm);
        p.vy = Math.max(-30, vy) * 0.9;
        p.va *= 0.8;
        p.a += (vx * dt) / Math.max(p.r, 6);
        // Resting is staying near one spot, so a piece that only trembles there counts too.
        if (Math.hypot(p.x - p.sx, p.y - p.sy) > 2 + calm) {
          p.sx = p.x;
          p.sy = p.y;
          p.still = 0;
        } else p.still += dt;
        if ((p.held || age > 3.2) && p.still > 0.3 / calm) {
          p.asleep = true;
          p.vx = p.vy = p.va = 0;
        }
      }
      return awake > 0;
    }

    function keep(wanted) {
      const left = pieces.filter(wanted);
      pieces.length = 0;
      pieces.push(...left);
    }

    return {
      /** Moves the world by `dt` seconds in steps of at most `size`; true while anything moves. */
      step(dt, time, age, size) {
        const parts = Math.max(1, Math.ceil(dt / size));
        let moving = false;
        for (let i = 0; i < parts; i++) moving = step(dt / parts, time, age);
        return moving;
      },
      /** Takes out every second piece. */
      thin() {
        keep((_, i) => i % 2 === 0);
      },
      /** Takes out what hasn't landed, so nothing hangs in the air once it all stops. */
      clearAir() {
        keep((p) => p.solid);
      },
      /** Blows out what lies near a point: over the top of the pile and down to either side. */
      kick(x, y) {
        const REACH = Math.min(120, width * 0.17);
        let top = height;
        for (const p of pieces)
          if (p.solid && Math.abs(p.x - x) < REACH) top = Math.min(top, p.y);
        for (const p of pieces) {
          const dx = p.x - x;
          if (Math.hypot(dx, p.y - y) < REACH) {
            wake(p);
            p.solid = false;
            // It passes the others until it is over the pile and falling again.
            p.free = true;
            const rise = Math.max(0, p.y - top) + rand(50, 260);
            const up = Math.sqrt(2 * GRAVITY * rise);
            const away = Math.sign(dx + rand(-50, 50)) || 1;
            p.vy = -up;
            p.vx =
              (away * rand(0.25, 1) * Math.min(520, width * 0.6)) /
              ((2 * up) / GRAVITY);
            p.va = rand(-12, 12);
          } else if (Math.abs(dx) < REACH * 2 && p.y < y + REACH) wake(p);
        }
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

    const world = worldOf(pieces, width, height);
    let building = false;
    // Seconds the visitor has watched, and seconds the pieces have moved, which are fewer on a slow device.
    let clock = 0;
    let time = 0;
    /** When the rubble was last kicked, on each of the two. */
    let kicked = { clock: 0, time: 0 };
    /** How many times it fell behind: first it takes longer steps, then it drops pieces. */
    let late = 0;
    let lateAt = 0;
    let then = performance.now();
    let frame = requestAnimationFrame(step);

    function fallOn(passed) {
      const dt = Math.min(late ? 0.12 : 0.032, passed);
      time += dt;
      const age = time - kicked.time;
      const watched = clock - kicked.clock;
      // Nobody waits for the last pebble.
      const moving =
        age < SETTLED &&
        watched < LIMIT &&
        world.step(dt, time, age, late ? 0.017 : 0.009);
      if (!moving) world.clearAir();
      else if (age < watched * 0.65 - 0.1 && clock - lateAt > 0.3 && late < 5) {
        if (late++) world.thin();
        lateAt = clock;
      }
      return moving;
    }

    function step(now) {
      // Capped, since a tab in the background gets no frames and nothing fell meanwhile.
      const passed = Math.min(0.5, (now - then) / 1000);
      then = now;
      clock += passed;
      let moving = false;
      if (!building) moving = fallOn(passed);
      else
        for (const p of pieces) {
          const t = Math.max(0, Math.min(1, (clock - p.wait) / 0.75));
          const k = 1 - (1 - t) ** 3;
          p.x = p.from.x + (p.home.x - p.from.x) * k;
          p.y = p.from.y + (p.home.y - p.from.y) * k;
          p.a = p.from.a * (1 - k);
          p.size = p.from.size + (1 - p.from.size) * k;
          if (t < 1) moving = true;
        }
      const shake = !building && time < 0.4 ? (0.4 - time) * 16 : 0;
      pen.setTransform(ratio(), 0, 0, ratio(), 0, 0);
      pen.clearRect(0, 0, width, height);
      pen.translate(rand(-shake, shake), rand(-shake, shake));
      for (const p of pieces) draw(pen, p);
      if (building && !moving) return finish();
      if (!moving || time > 2.4 || clock > 3.5) offer();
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
      building = true;
      ask.hidden = true;
      clock = 0;
      then = performance.now();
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
      kicked = { clock, time };
      world.kick(e.clientX, e.clientY);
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
