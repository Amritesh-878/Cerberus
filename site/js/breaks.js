/* The ways the page can break. Each sets how the pieces start; the pile and the way back are rubble.js's. */
/* global pieces */
/* exported breaks */
const breaks = (() => {
  const { rand } = pieces;
  const GRAVITY = 2700;
  const KEY = "cerberus-breaks";
  const ease = (t) => t * t * (3 - 2 * t);
  const share = (time, from, to) =>
    Math.max(0, Math.min(1, (time - from) / (to - from)));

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

  /** Flies out from the key and bounces off the sides. */
  const blast = {
    bounce: 0.55,
    begin({ list, key, width, height }) {
      for (const p of list) {
        const dx = p.x - key.x;
        const dy = p.y - key.y - 60;
        const far = Math.hypot(dx, dy) || 1;
        const speed = rand(0.5, 1) * Math.min(1700, 500 + width * 0.9);
        p.wait = 0.05 + far / 9000;
        p.vx = (dx / far) * speed;
        // Never so high that it is still coming down when the rest lies still, nor all equally high.
        const most = -height * rand(0.8, 1.5);
        p.vy = Math.max(most, (dy / far) * speed - rand(100, 500));
        p.va = rand(-9, 9);
      }
    },
  };

  /** Comes loose, drifts up, hangs, and drops at once. */
  const weightless = {
    drop: 1.5,
    begin({ list }) {
      for (const p of list) {
        p.wait = rand(0, 0.4);
        p.vy = -rand(25, 120);
        p.vx = rand(-22, 22);
        p.va = rand(-0.9, 0.9);
      }
    },
    field(time, out) {
      out.y = time < 1.5 ? 0 : GRAVITY;
      out.drag = time < 1.5 ? 1.3 : 0;
    },
  };

  /** Tips to one side as a whole, slides into that corner and spreads out from there. */
  const tilt = {
    drop: 0.9,
    begin(scene) {
      this.scene = scene;
      this.side = Math.random() < 0.5 ? -1 : 1;
      for (const p of scene.list) {
        p.wait = 0.75 + Math.random() * 0.05;
        p.va = rand(-1.5, 1.5);
      }
    },
    steer(time, dt) {
      const { list, width, height } = this.scene;
      if (time > 0.85) return;
      const angle = this.side * 0.13 * share(time, 0, 0.75) ** 2;
      const cos = Math.cos(angle);
      const sin = Math.sin(angle);
      const pivot = this.side > 0 ? width : 0;
      for (const p of list) {
        if (time >= p.wait) continue;
        const dx = p.homeX - pivot;
        const dy = p.homeY - height;
        // Leaning in by as much as its top leans out, so it stays on screen.
        const x = pivot + dx * cos - (dy + height) * sin;
        const y = height + dx * sin + dy * cos;
        p.vx = (x - p.x) / dt;
        p.vy = (y - p.y) / dt;
        p.x = p.px = x;
        p.y = p.py = y;
        p.a = angle;
      }
    },
    field(time, out) {
      out.x = this.side * 2100 * (1 - ease(share(time, 0.95, 1.35)));
    },
  };

  /** Comes down line by line, from the top. */
  const strings = {
    drop: 0.4,
    begin({ list, height }) {
      const LINE = 26;
      for (const p of list) {
        p.wait = 0.1 + (Math.floor(p.y / LINE) * LINE * 0.95) / height;
        p.vx = rand(-14, 14);
        p.va = rand(-1.2, 1.2);
      }
    },
  };

  /** The three heads bite pieces out of the page, and then it all comes down, they too. */
  const heads = {
    drop: 1.65,
    begin(scene) {
      const { list, width, height } = scene;
      this.scene = scene;
      this.next = 0;
      this.dropped = false;
      const ledge = list.find((p) => p.head >= 0)?.head ?? -1;
      const first = ledge - (ledge % 3);
      const big = Math.max(92, Math.min(168, width * 0.115));
      const css = getComputedStyle(document.documentElement);
      this.actors = [0, 1, 2].map((i) => {
        const face =
          ledge < 0
            ? undefined
            : list.find((p) => p.head === first + i && !p.text);
        const home = face
          ? { x: face.homeX, y: face.homeY }
          : { x: width * (0.3 + 0.2 * i), y: height + big };
        const rows = [0.24, 0.5, 0.74].sort(() => Math.random() - 0.5).slice(1);
        const near = [0.17, 0.5, 0.83][i];
        const stops = rows.map((row) => ({
          x: width * (near + rand(-0.1, 0.1)),
          y: height * row,
        }));
        const up = Math.min(home.y, height - big) - big / 2;
        const rise = { x: home.x, y: Math.max(big * 0.5, up) };
        return {
          home,
          path: [home, rise, ...stops],
          foot: face ? home.y + face.h / 2 - 12 : Infinity,
          x: home.x,
          y: home.y,
          size: 72 / big,
          big,
          sprite: portrait(css.getPropertyValue(`--h${i + 1}`), big),
        };
      });
      // The ones on the ledge are these three now, eyes included.
      if (ledge >= 0) scene.remove((p) => p.head >= 0);
      for (const p of list) p.wait = Infinity;
    },
    /** When the bite with this number falls: left, middle, right, and once more. */
    biteAt: (n) => 0.6 + n * 0.15,
    pose(time) {
      if (this.dropped) return;
      this.actors.forEach((actor, i) => {
        const [home, rise] = actor.path;
        const up = ease(share(time, 0, 0.22));
        actor.x = home.x;
        actor.y = home.y + (rise.y - home.y) * up;
        for (let bite = 0; bite < 2; bite++) {
          const end = this.biteAt(bite * 3 + i);
          const go = ease(share(time, end - 0.36, end - 0.03));
          const to = actor.path[bite + 2];
          actor.x += (to.x - actor.x) * go;
          actor.y += (to.y - actor.y) * go;
          // A short nod is the bite.
          const nod = share(time, end - 0.06, end + 0.1);
          actor.y += Math.sin(nod * Math.PI) * actor.big * 0.13;
        }
        // It grows on its first way, or the three would cover each other over the window.
        const from = 72 / actor.big;
        const first = this.biteAt(i);
        const grown = ease(share(time, first - 0.36, first - 0.05));
        actor.out = grown > 0;
        actor.size = from + (1 - from) * grown;
      });
      while (this.next < 6 && time >= this.biteAt(this.next)) {
        const n = this.next++;
        this.bite(this.actors[n % 3].path[2 + Math.floor(n / 3)], time);
      }
      if (time > 1.55) this.fall(time);
    },
    bite(at, time) {
      const { list, make } = this.scene;
      const r = this.actors[0].big * 0.42;
      // Three rounds beside each other: the mark a row of teeth leaves.
      const marks = [-0.72, 0, 0.72].map((off) => ({
        x: at.x + off * r,
        y: at.y + (off ? 0.2 : 0.38) * r,
        r: r * 0.78,
      }));
      const inBite = (x, y) =>
        marks.some((m) => Math.hypot(x - m.x, y - m.y) < m.r);
      const crumbs = [];
      for (const p of list) {
        if (p.wait <= time || p.gone) continue;
        const touches = marks.some(
          (m) =>
            Math.abs(p.x - m.x) < m.r + p.w / 2 &&
            Math.abs(p.y - m.y) < m.r + p.h / 2,
        );
        if (!touches) continue;
        if (!p.shape && inBite(p.x, p.y)) {
          p.wait = time;
          p.vx = rand(-90, 90);
          p.vy = rand(-160, 20);
          p.va = rand(-6, 6);
          continue;
        }
        if (p.shape && crumbs.length < 14)
          for (let i = 0; i < 3; i++) {
            const x = p.x + rand(-0.4, 0.4) * p.w;
            const y = p.y + rand(-0.4, 0.4) * p.h;
            if (inBite(x, y)) crumbs.push(crumb(make, p, x, y, time));
          }
        if (p.shape?.every(([x, y]) => inBite(p.x + x, p.y + y))) p.gone = true;
        else punch(p, marks);
      }
      list.push(...crumbs);
    },
    /** What is left comes down, the heads a moment later. */
    fall(time) {
      const { list, make } = this.scene;
      this.dropped = true;
      for (const p of list) {
        if (p.wait !== Infinity || p.gone) continue;
        p.wait = time + Math.random() * 0.22;
        p.vx = rand(-50, 50);
        p.vy = rand(-120, 20);
        p.va = rand(-3, 3);
      }
      for (const actor of this.actors) {
        const tall = (actor.big * 60) / 72;
        const small = 72 / actor.big;
        const piece = make({
          homeX: actor.home.x,
          homeY: actor.home.y,
          w: actor.big,
          h: tall,
          sprite: actor.sprite,
          dx: -actor.big / 2,
          dy: -tall / 2,
          dw: actor.big,
          dh: tall,
          homeSize: small,
          foot: actor.foot,
          end: Math.max(0.55, small),
          wait: time + 0.12,
          vy: -240,
          va: rand(-2, 2),
        });
        piece.x = piece.px = piece.lastX = piece.seenX = actor.x;
        piece.y = piece.py = piece.lastY = piece.seenY = actor.y;
        list.push(piece);
      }
    },
    over(pen, scale) {
      if (this.dropped) return;
      for (const actor of this.actors) {
        const w = actor.big * actor.size;
        const h = (w * 60) / 72;
        pen.setTransform(scale, 0, 0, scale, 0, 0);
        pen.save();
        // Behind the window until it has come up over its edge.
        if (actor.y + h / 2 > actor.foot && !actor.out) {
          pen.beginPath();
          pen.rect(0, 0, this.scene.width, actor.foot);
          pen.clip();
        }
        const { sheet } = actor.sprite;
        pen.drawImage(sheet, actor.x - w / 2, actor.y - h / 2, w, h);
        pen.restore();
      }
    },
  };

  /** Pulls everything in and closes. Only for whoever deletes the page, so it isn't in the deck. */
  const hole = {
    line: "Everything is gone. Even the rubble.",
    empties: true,
    begin({ list, width, height }) {
      this.list = list;
      this.x = width / 2;
      this.y = height * 0.45;
      this.r = Math.max(38, Math.min(84, width * 0.07));
      const most = Math.hypot(width / 2, height * 0.55);
      for (const p of list) {
        const far = Math.hypot(p.x - this.x, p.y - this.y);
        const share = Math.min(1, far / most);
        p.far = far;
        p.turn = Math.atan2(p.y - this.y, p.x - this.x);
        p.wait = 0.3 + share * 1.05 + Math.random() * 0.12;
        p.last = 1 + share * 0.5;
        p.va = rand(-5, 5);
      }
      this.sprite = glow(this.r);
    },
    /** Each place follows from the time alone, so a slow device sees the same way in fewer pictures. */
    carry(time) {
      const { list, x, y, r } = this;
      for (const p of list) {
        if (p.gone || time < p.wait) continue;
        const t = Math.min(1, (time - p.wait) / p.last);
        const far = p.far * (1 - t * t) ** 0.75;
        if (t === 1 || far < r * 0.4) {
          p.gone = true;
          p.seenX = x;
          p.seenY = y;
          p.size = 0.02;
          continue;
        }
        // Faster round the closer it gets, as water in a drain.
        const turn = p.turn + 2.1 * Math.log((p.far + r) / (far + r));
        p.seenX = x + Math.cos(turn) * far;
        p.seenY = y + Math.sin(turn) * far;
        p.seenA = p.va * t * t;
        const small = Math.min(1, 0.1 + far / (r * 5));
        p.size = 1 - (1 - small) * Math.min(1, t * 2);
        p.edge = Math.min(1, t * 5);
      }
      return time < 3.45;
    },
    over(pen, scale, time) {
      const open = ease(share(time, 0, 0.7));
      // It swells a little on the last of it, then shuts.
      const full = 1 + 0.18 * ease(share(time, 2.4, 3));
      const size = open * full * (1 - ease(share(time, 3.08, 3.4)));
      if (size <= 0) return;
      const { sheet, half } = this.sprite;
      const turn = time * 2.4;
      const cos = Math.cos(turn) * size * scale;
      const sin = Math.sin(turn) * size * scale;
      pen.setTransform(cos, sin, -sin, cos, this.x * scale, this.y * scale);
      pen.drawImage(sheet, -half, -half, half * 2, half * 2);
    },
  };

  /** The hole's picture: black, with a ring of light that is brighter on one side. */
  function glow(r) {
    const half = r * 2.4;
    const scale = pieces.ratio();
    const side = Math.ceil(half * 2 * scale);
    const sheet = pieces.canvasOf(side, side);
    const pen = sheet.getContext("2d");
    pen.scale(side / (half * 2), side / (half * 2));
    pen.translate(half, half);
    const css = getComputedStyle(document.documentElement);
    const colour = (i) => css.getPropertyValue(`--h${i}`).trim();
    const disc = (radius, fill) => {
      pen.beginPath();
      pen.arc(0, 0, radius, 0, 7);
      pen.fillStyle = fill;
      pen.fill();
    };
    // Dark around it, so it stands out from what it pulls in.
    const shade = pen.createRadialGradient(0, 0, r, 0, 0, half);
    shade.addColorStop(0, "rgb(0 0 0 / 85%)");
    shade.addColorStop(1, "rgb(0 0 0 / 0%)");
    disc(half, shade);
    pen.lineCap = "round";
    for (let i = 0; i < 90; i++) {
      const from = rand(0, 7);
      const out = Math.random() ** 2;
      pen.beginPath();
      pen.arc(0, 0, r * (1.04 + out * 0.75), from, from + rand(0.5, 1.9));
      pen.globalAlpha = (0.55 - out * 0.45) * (0.65 + 0.35 * Math.cos(from));
      pen.lineWidth = rand(0.8, 2.6);
      pen.strokeStyle = colour(1 + (i % 3));
      pen.stroke();
    }
    pen.globalAlpha = 1;
    disc(r, "#000");
    pen.lineWidth = 2;
    pen.strokeStyle = colour(1);
    pen.stroke();
    return { sheet, half };
  }

  /** A head by itself: its colour and two eyes. */
  function portrait(colour, big) {
    const scale = pieces.ratio();
    const sheet = pieces.canvasOf(
      Math.ceil(big * scale),
      Math.ceil(((big * 60) / 72) * scale),
    );
    const pen = sheet.getContext("2d");
    pen.scale(sheet.width / 72, sheet.height / 60);
    pen.fillStyle = colour;
    pen.beginPath();
    pen.roundRect(0, 0, 72, 60, [14, 14, 10, 10]);
    pen.fill();
    pen.fillStyle = "#1c1c1e";
    for (const x of [23, 42]) {
      pen.beginPath();
      pen.roundRect(x, 15, 7, 14, 3.5);
      pen.fill();
    }
    return { sheet, x: 0, y: 0, w: sheet.width, h: sheet.height };
  }

  /** Takes the marks out of a piece's picture; its whole one is kept for the way back. */
  function punch(p, marks) {
    const { w, h } = p.sprite;
    if (!p.bitten) {
      const sheet = pieces.canvasOf(w, h);
      const from = p.sprite;
      sheet
        .getContext("2d")
        .drawImage(from.sheet, from.x, from.y, w, h, 0, 0, w, h);
      p.bitten = { sheet, x: 0, y: 0, w, h };
    }
    const pen = p.bitten.sheet.getContext("2d");
    const scale = w / p.dw;
    pen.globalCompositeOperation = "destination-out";
    for (const m of marks) {
      pen.beginPath();
      pen.arc(
        (m.x - p.x - p.dx) * scale,
        (m.y - p.y - p.dy) * scale,
        m.r * scale,
        0,
        7,
      );
      pen.fill();
    }
  }

  /** A small square of a shard, cut from its picture. */
  function crumb(make, p, x, y, time) {
    const scale = p.sprite.w / p.dw;
    const side = rand(9, 22);
    const cut = Math.round(side * scale);
    const place = (from, middle, start, length) =>
      from +
      Math.max(
        0,
        Math.min(length - cut, Math.round((middle - start) * scale - cut / 2)),
      );
    return make({
      homeX: x,
      homeY: y,
      w: side,
      h: side,
      sprite: {
        sheet: p.sprite.sheet,
        x: place(p.sprite.x, x, p.x + p.dx, p.sprite.w),
        y: place(p.sprite.y, y, p.y + p.dy, p.sprite.h),
        w: cut,
        h: cut,
      },
      dx: -side / 2,
      dy: -side / 2,
      dw: side,
      dh: side,
      crumb: true,
      wait: time,
      vx: rand(-160, 160),
      vy: rand(-260, 0),
      va: rand(-8, 8),
    });
  }

  /* ---------- which one comes next ---------- */

  const ALL = { crumble, blast, weightless, tilt, strings, heads };
  const names = Object.keys(ALL);
  let deck = null;

  /** Like cards: all of them in a random order, then shuffled again, and never one twice in a row. */
  function next(wanted) {
    if (wanted === "hole") return { drop: 0, bounce: 0, ...hole };
    // Another tab may have drawn since.
    deck = store.get(KEY, true) ?? deck;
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
    store.set(KEY, deck, true);
    return { drop: 0, bounce: 0, ...ALL[name] };
  }

  return { next, GRAVITY };
})();
