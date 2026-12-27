/* What the crash does to the page: everything on screen breaks off, falls and piles up, until you press Enter. */
/* global pieces, breaks */
const rubble = (() => {
  const { rand, ratio } = pieces;
  const { GRAVITY } = breaks;
  /** Seconds of falling after which the pile stays as it is, and the most a slow device may take to get there. */
  const SETTLED = 3.9;
  const LIMIT = 7.5;
  const INWARD = 8;
  const MOST_STEPS = 5;
  /** Milliseconds: a slice of taking the page apart, and how long all of it or a frame may take before it goes light. */
  const SLICE = 35;
  const SLOW_START = 130;
  const SLOW_FRAME = 24;
  /** Frames longer than this, first and later, and what moves is drawn less sharp, if the drawing is what takes long. */
  const COARSE_START = 60;
  const COARSE_FRAME = 40;
  /** Pixels for each CSS pixel, one step at a time; the first is as sharp as the page, or nearly. */
  const SHARP = [1.5, 1, 0.75, 0.55];
  const PLAY = 3;
  const FAR = 70;
  /** How far above its place a head comes back, and how long it takes to go down behind the window's edge. */
  const ABOVE = 62;
  const SINK = 0.3;
  let running = false;
  /** The place in SHARP. The next crash starts one step sharper, so one bad moment doesn't blur them all. */
  let blur = 0;

  function print(pen, p, sprite, alpha) {
    pen.globalAlpha = alpha;
    const { sheet, x, y, w, h: tall } = sprite;
    pen.drawImage(sheet, x, y, w, tall, p.dx, p.dy, p.dw, p.dh);
  }

  /** `back` runs from 0 to 1 on the way back, when what was bitten off grows again. */
  function draw(pen, p, scale, shiftX, back) {
    if (p.gone && !back) return;
    const cos = Math.cos(p.seenA) * p.size * scale;
    const sin = Math.sin(p.seenA) * p.size * scale;
    const x = (p.seenX + shiftX) * scale;
    pen.setTransform(cos, sin, -sin, cos, x, p.seenY * scale);
    if (p.gone) print(pen, p, p.sprite, back);
    else if (p.crumb) print(pen, p, p.sprite, 1 - back);
    else if (p.bitten) {
      print(pen, p, p.bitten, 1);
      if (back) print(pen, p, p.sprite, back);
    } else if (!p.rimmed || !p.edge) print(pen, p, p.sprite, 1);
    else {
      // Two pictures of each piece cost too much, so they only blend as it comes back to its place.
      const rim = back ? Math.min(1, p.edge * 60) : 1;
      if (rim < 1) print(pen, p, p.sprite, 1);
      print(pen, p, p.rimmed, rim);
    }
  }

  /**
   * The falling and the pile. A piece is a disc to the others: it passes them while it falls, and pushes, rolls
   * and rests once it has touched the floor or something lying on it. One that has stopped sleeps until it is hit.
   */
  function worldOf(list, width, height, kind) {
    const CELL = 56;
    const across = Math.ceil(width / CELL) + 2;
    const down = Math.ceil(height / CELL) + 2;
    // The first piece in each cell and the next one after each piece, so a step makes no garbage.
    const first = new Int32Array(across * down);
    const next = new Int32Array(8192);
    const force = { x: 0, y: GRAVITY, drag: 0 };

    const radius = (p) => {
      if (p.text)
        return Math.max(2.5, Math.sqrt(Math.max(p.w, p.tall) * p.tall) * 0.55);
      return Math.max(2.5, Math.sqrt(p.w * p.h) / 2) * p.size;
    };
    const column = (x) =>
      Math.max(0, Math.min(across - 1, Math.floor(x / CELL) + 1));
    const rowOf = (y) =>
      Math.max(0, Math.min(down - 1, Math.floor(y / CELL) + 1));

    function sortIntoCells() {
      first.fill(-1);
      for (let i = 0; i < list.length; i++) {
        const p = list[i];
        if (!p.solid) continue;
        const cell = rowOf(p.y) * across + column(p.x);
        next[i] = first[cell];
        first[cell] = i;
      }
    }

    function touch(p, q, calm) {
      const dx = p.x - q.x;
      const dy = p.y - q.y;
      const reach = p.r + q.r;
      const square = dx * dx + dy * dy;
      if (square >= reach * reach || q.free) return;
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

    function touchNear(p, i, calm) {
      const col = column(p.x);
      const row = rowOf(p.y);
      const right = Math.min(across - 1, col + 1);
      const foot = Math.min(down - 1, row + 1);
      for (let x = Math.max(0, col - 1); x <= right; x++)
        for (let y = Math.max(0, row - 1); y <= foot; y++)
          for (let j = first[y * across + x]; j >= 0; j = next[j])
            if (j !== i) touch(p, list[j], calm);
    }

    /** `time` runs from the break and `age` from the last blow, which the pile needs to settle again. */
    function step(dt, time, age, rounds) {
      // From 1 to 3 over time: an old pile gives up moving sooner.
      const calm = 1 + Math.min(2, Math.max(0, age - 2.6));
      const slow = Math.max(0, 1 - force.drag * dt);
      const keepX = 1 - 0.05 * calm;
      for (const p of list) {
        p.px = p.x;
        p.py = p.y;
        if (p.asleep || time < p.wait) continue;
        p.r = radius(p);
        p.rests = p.held = false;
        if (p.vy > 0) p.free = false;
        p.vx = (p.vx + force.x * dt) * slow;
        p.vy = (p.vy + force.y * dt) * slow;
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        // Once everything falls, not while it only hangs loose.
        if (force.y) p.size += (p.end - p.size) * Math.min(1, dt * 7);
        p.edge = Math.min(1, p.edge + dt * 5);
      }
      sortIntoCells();
      for (let round = 0; round < rounds; round++)
        for (let i = 0; i < list.length; i++) {
          const p = list[i];
          if (p.asleep || time < p.wait) continue;
          if (p.y > -40 && !p.free) touchNear(p, i, calm);
          if (p.y > height - p.r) {
            p.y = height - p.r;
            p.solid = p.rests = p.held = true;
            p.x -= (p.x - p.px) * 0.25;
          }
          // One that a leaning page left outside comes in step by step, not at once.
          p.x = Math.max(Math.min(p.r, p.px + INWARD), p.x);
          p.x = Math.min(Math.max(width - p.r, p.px - INWARD), p.x);
        }
      let awake = 0;
      let flying = 0;
      for (const p of list) {
        if (p.asleep || p.gone) continue;
        awake++;
        if (!p.solid) flying++;
        if (time < p.wait) continue;
        const vx = (p.x - p.px) / dt;
        const vy = (p.y - p.py) / dt;
        if (!p.rests) {
          const wall = p.x === p.r || p.x === width - p.r;
          p.vx = wall ? -p.vx * kind.bounce : vx;
          p.a += p.va * dt;
          p.still = 0;
          continue;
        }
        // Being pushed out of another piece moves it, but must not throw it.
        p.vx = Math.max(-420, Math.min(420, vx)) * keepX;
        p.vy = Math.max(-30, vy) * 0.9;
        p.va *= 0.8;
        p.a += (vx * dt) / Math.max(p.r, 6);
        // Resting is staying near one spot, so a piece that only trembles there counts too.
        if (Math.hypot(p.x - p.sx, p.y - p.sy) > 2 + calm) {
          p.sx = p.x;
          p.sy = p.y;
          p.still = 0;
        } else p.still += dt;
        const drowsy = (p.held || age > 3.2) && p.still > 0.3 / calm;
        // Late ones have half a second to glide to their place.
        if (drowsy || age > SETTLED - 0.5) {
          p.asleep = true;
          p.vx = p.vy = p.va = 0;
        }
      }
      world.flying = flying / list.length;
      return awake > 0 || (checks < 4 && age < 3.4 && dropLoose());
    }

    /** Seconds that are less than a step, kept for the next frame. */
    let spare = 0;
    let moving = true;
    let checks = 0;
    /** Wakes what fell asleep on something that then moved away; true if there was any. */
    function dropLoose() {
      checks++;
      let found = false;
      for (const p of list) {
        if (p.gone || p.y >= height - p.r - 1 || supported(p)) continue;
        wake(p);
        found = true;
      }
      return found;
    }
    function supported(p) {
      const col = column(p.x);
      const row = rowOf(p.y);
      const right = Math.min(across - 1, col + 1);
      const foot = Math.min(down - 1, row + 1);
      for (let x = Math.max(0, col - 1); x <= right; x++)
        for (let y = row; y <= foot; y++)
          for (let j = first[y * across + x]; j >= 0; j = next[j]) {
            const q = list[j];
            const reach = p.r + q.r + 2;
            if (q.y > p.y + 1 && Math.hypot(q.x - p.x, q.y - p.y) < reach)
              return true;
          }
      return false;
    }

    /**
     * How far to move what is drawn on one axis. Once a piece lies, a push of less than PLAY pixels isn't worth a
     * move, less so each time it turns back, and after one it stays unless it really goes somewhere. Asleep,
     * it glides to where it lies.
     */
    function follow(p, off, went, near) {
      if (p.asleep) return Math.abs(off) < 0.2 ? 0 : off * near;
      const far = Math.abs(off);
      const back = off * went < 0;
      const play = Math.min(PLAY * (1 + p.turns), p.landed * 40);
      if (far <= play || (back && p.turns && far < FAR)) return 0;
      if (back) p.turns++;
      return off * (1 - play / far) * near;
    }
    /** Moves what is drawn after what is worked out, `part` of a step past the last one; true while it still moves. */
    function show(dt, part) {
      let moved = false;
      for (const p of list) {
        if (!p.solid) {
          p.landed = p.turns = p.goX = p.goY = 0;
          p.seenX = p.lastX + (p.x - p.lastX) * part;
          p.seenY = p.lastY + (p.y - p.lastY) * part;
          p.seenA = p.lastA + (p.a - p.lastA) * part;
          continue;
        }
        p.landed += dt;
        const near = Math.max(1 - Math.exp(-dt * 6), 1 - p.landed * 10);
        const dx = follow(p, p.x - p.seenX, p.goX, near);
        const dy = follow(p, p.y - p.seenY, p.goY, near);
        if (!dx && !dy) continue;
        p.goX = dx || p.goX;
        p.goY = dy || p.goY;
        p.seenX += dx;
        p.seenY += dy;
        p.seenA += (p.a - p.seenA) * near;
        if (Math.abs(dx) + Math.abs(dy) > 0.05) moved = true;
      }
      return moved;
    }

    /** Keeps only some of the pieces, in the same list. */
    function keep(wanted) {
      let kept = 0;
      for (let i = 0; i < list.length; i++)
        if (wanted(list[i], i)) list[kept++] = list[i];
      list.length = kept;
    }

    const world = {
      kind,
      /** The share of the pieces that haven't landed. */
      flying: 1,
      keep,
      /** Moves the world by `dt` seconds in steps of `size`, the same on every screen; true while anything moves. */
      step(dt, time, age, size, rounds) {
        if (kind.carry) return kind.carry(time);
        // More steps than this in a frame and the next one comes later still.
        spare = Math.min(spare, MOST_STEPS * size - dt);
        for (spare += dt; spare >= size; spare -= size) {
          const now = time - spare + size;
          for (const p of list) {
            p.lastX = p.x;
            p.lastY = p.y;
            p.lastA = p.a;
          }
          kind.field?.(now, force);
          kind.steer?.(now, size);
          moving = step(size, now, age, rounds);
        }
        kind.pose?.(time);
        return show(dt, spare / size) || moving;
      },
      /** Takes out every second piece that is still in the air. */
      thin() {
        let odd = false;
        for (const p of list)
          if (!p.solid && !p.gone && (odd = !odd)) {
            p.gone = true;
            p.wait = Infinity;
          }
      },
      /** Takes out what hasn't landed, so nothing hangs in the air once it all stops. */
      clearAir() {
        for (const p of list) if (!p.solid) p.gone = true;
      },
      /** Blows out what lies near a point: over the top of the pile and down to either side. */
      kick(x, y) {
        checks = 0;
        moving = true;
        const REACH = Math.min(120, width * 0.17);
        let top = height;
        for (const p of list)
          if (p.solid && Math.abs(p.x - x) < REACH) top = Math.min(top, p.y);
        for (const p of list) {
          if (!p.solid) continue;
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
    return world;
  }

  /**
   * Breaks the page and calls `rebuilt` once the visitor has put it back. `how` names a break that isn't drawn by lot.
   * With reduced motion, or where it can't be drawn, it calls it at once.
   */
  function fall(rebuilt, how) {
    const [canvas, bed] = [0, 1].map(() => document.createElement("canvas"));
    const pen = canvas.getContext("2d");
    // What lies still is drawn here once, and only what moves is drawn in every frame.
    const bedPen = bed.getContext("2d");
    if (running || still.matches || !pen?.roundRect) return rebuilt();
    running = true;
    blur = Math.max(0, blur - 1);
    const width = innerWidth;
    const height = innerHeight;
    const box = document.getElementById("enter").getBoundingClientRect();
    const list = [];
    const world = worldOf(list, width, height, breaks.next(how));
    const { kind } = world;
    const before = document.activeElement;
    const place = [scrollX, scrollY];
    document.querySelector("dialog[open]")?.close();
    const again = h(
      "button",
      { type: "button", class: "btn", onclick: rebuild },
      "Enter",
    );
    const ask = h(
      "div",
      { class: "rubble-ask", hidden: true },
      h("p", null, kind.line ?? "Well. That was the website."),
      h("p", { class: "line" }, "> put it back"),
      again,
    );
    const layer = h(
      "div",
      { class: "rubble", role: "dialog", "aria-label": "The page crashed" },
      bed,
      canvas,
      ask,
    );

    let building = false;
    // Seconds the visitor has watched, and seconds the pieces have moved, which are fewer on a slow device.
    let clock = 0;
    let time = 0;
    /** When the pile last got a blow, on each of the two. */
    let hit = { clock: kind.drop, time: kind.drop };
    /** For a slow device: a coarser picture, longer steps and fewer rounds; later, if need be, fewer pieces. */
    let light = false;
    let scale = 1;
    let bedScale = 1;
    let frames = 0;
    /** The average frame in milliseconds, the newest ones counting most. */
    let pace = 0;
    /** The part of it that is spent here and not on putting the picture on the screen. */
    let ours = 0;
    let blurredAt = 0;
    /** What lies on the lower canvas, in the order it was laid there. */
    let bedded = [];
    /** What can't be reached while the crash lies over it. */
    let under = [];
    let thinnedAt = 0;
    let then = 0;
    let frame = 0;

    /** Runs one frame's work. If it fails, the page comes back at once, since it would stay locked otherwise. */
    const next = (work) =>
      requestAnimationFrame((now) => {
        try {
          const from = performance.now();
          work(now);
          ours += (performance.now() - from - ours) / 8;
        } catch (error) {
          console.error("the crash stopped:", error);
          finish();
        }
      });

    function resize(one, to) {
      one.width = width * to;
      one.height = height * to;
    }
    function setScale(to) {
      if (scale === to) return;
      scale = to;
      resize(canvas, to);
    }

    /* The page still shows while it is taken apart, a slice of it in each frame. */
    const taking = pieces.takeApart(list);
    let spent = 0;
    function take() {
      const from = performance.now();
      let done = false;
      while (!done && performance.now() - from < SLICE)
        done = Boolean(taking.next().done);
      spent += performance.now() - from;
      frame = next(done ? open : take);
    }

    /** The first picture is the page itself, so nobody sees the change. */
    function open(now) {
      // The pieces were cut from the page as it stood here.
      goBack();
      kind.begin({
        list,
        width,
        height,
        key: {
          x: box.left + box.width / 2,
          y: Math.min(height, box.top + box.height / 2),
        },
        make: pieces.make,
        remove: (unwanted) => world.keep((p) => !unwanted(p)),
      });
      light = spent > SLOW_START;
      scale = bedScale = ratio();
      for (const one of [canvas, bed]) resize(one, scale);
      then = now;
      step(now);
      // The layer covers the page, so it needs no hiding, which would have to be painted again at the end.
      under = [...document.body.children].filter((el) => !el.inert);
      for (const el of under) el.inert = true;
      document.body.append(layer);
      document.documentElement.classList.add("crumbled");
    }

    function fallOn(passed) {
      time += Math.min(light ? 0.07 : 0.032, passed);
      const age = time - hit.time;
      const watched = clock - hit.clock;
      const size = light ? 1 / 60 : 1 / 120;
      const dt = Math.min(light ? 0.07 : 0.032, passed);
      // Nobody waits for the last pebble.
      const moving =
        age < SETTLED &&
        watched < LIMIT &&
        world.step(dt, time, age, size, light ? 2 : 3);
      if (!moving) world.clearAir();
      else adapt(passed);
      return moving;
    }

    /** The first frames say how fast the device is; the first two of them are the browser getting ready. */
    function adapt(passed) {
      frames++;
      if (frames > 2 && passed < 0.4)
        pace += (passed * 1000 - pace) / Math.min(8, frames - 2);
      if (frames < 5) return;
      const later = frames > 7;
      if (later && pace > SLOW_FRAME) light = true;
      const slow = pace > (later ? COARSE_FRAME : COARSE_START);
      // With a graphics chip the pixels cost next to nothing, and a blurred picture would be no faster.
      if (slow && ours < pace / 2 && clock - blurredAt > 0.4) {
        blur = Math.min(SHARP.length - 1, blur + 1);
        blurredAt = clock;
      }
      // By now everything moves, so nobody sees that it is less sharp.
      if (later || blur) setScale(Math.min(SHARP[blur], scale));
      if (time < clock * 0.65 - 0.3 && clock - thinnedAt > 0.5) {
        world.thin();
        thinnedAt = clock;
      }
    }

    /** Everything flies back to its place; true until it is there. */
    function flyBack() {
      let moving = false;
      for (const p of list) {
        const t = Math.max(0, Math.min(1, (clock - p.wait) / 0.75));
        const k = 1 - (1 - t) ** 3;
        p.seenX = p.fromX + (p.homeX - p.fromX) * k;
        const behind = p.foot < Infinity;
        const homeY = behind ? p.homeY - ABOVE : p.homeY;
        p.seenY = p.fromY + (homeY - p.fromY) * k;
        if (behind) {
          p.sunk = Math.max(0, Math.min(1, (clock - p.wait - 0.65) / SINK));
          p.seenY += ABOVE * p.sunk * p.sunk;
          if (p.sunk < 1) moving = true;
        }
        p.seenA = p.fromA * (1 - k);
        p.size = p.fromSize + (p.homeSize - p.fromSize) * k;
        p.edge = 1 - k;
        if (t < 1) moving = true;
      }
      // As sharp as the page again when everything is about to lie still.
      if (!moving || (clock > 1.05 && blur < 2)) setScale(bedScale);
      return moving;
    }

    function step(now) {
      // Capped, since a tab in the background gets no frames and nothing fell meanwhile.
      const passed = Math.min(0.5, (now - then) / 1000);
      then = now;
      clock += passed;
      const moving = building ? flyBack() : fallOn(passed);
      if (!building) layDown(moving);
      pen.setTransform(1, 0, 0, 1, 0, 0);
      pen.globalAlpha = 1;
      pen.clearRect(0, 0, canvas.width, canvas.height);
      // A shudder that starts and ends at nothing.
      const shudder =
        building || time > 0.4
          ? 0
          : Math.sin(time * 75) * Math.sin((time / 0.4) * Math.PI) * 3;
      const back = building ? Math.min(1, clock / 1.1) ** 2 : 0;
      for (const p of list) {
        if (p.laid) continue;
        if (!p.sunk) {
          draw(pen, p, scale, shudder, back);
          continue;
        }
        pen.setTransform(scale, 0, 0, scale, 0, 0);
        pen.save();
        pen.beginPath();
        pen.rect(0, 0, width, p.foot);
        pen.clip();
        draw(pen, p, scale, 0, back);
        pen.restore();
      }
      pen.globalAlpha = 1;
      if (!building) kind.over?.(pen, scale, time);
      if (building && !moving) {
        // After the last picture, which can take the browser a while.
        frame = requestAnimationFrame(finish);
        return;
      }
      const quiet = time > 2.2 && world.flying < 0.02 && clear();
      if (!moving || quiet || clock > kind.drop + 3.5) offer();
      frame = moving ? next(step) : 0;
    }

    /** Moves what has come to rest to the lower canvas, a few frames' worth at a time, and takes off it what wakes. */
    function layDown(moving) {
      const holes = [];
      const fresh = [];
      const now = !moving || frames % (blur > 1 ? 12 : 4) === 0;
      for (const p of list) {
        const rests =
          p.asleep &&
          !p.gone &&
          Math.abs(p.x - p.seenX) < 0.2 &&
          Math.abs(p.y - p.seenY) < 0.2;
        if (rests === p.laid || (rests && !now)) continue;
        if (rests) fresh.push(p);
        else holes.push(p.bed);
        p.laid = rests;
      }
      if (holes.length) {
        bedded = bedded.filter((p) => p.laid);
        patch(holes);
      }
      for (const p of fresh) {
        p.bed = placeOf(p);
        bedded.push(p);
        draw(bedPen, p, bedScale, 0, 0);
      }
    }
    /** The pixels of the lower canvas that a piece covers. */
    function placeOf(p) {
      const reach =
        (Math.hypot(p.dw, p.dh) / 2 + Math.abs(p.dw + 2 * p.dx) + 1) * p.size;
      return {
        left: Math.floor((p.seenX - reach) * bedScale),
        top: Math.floor((p.seenY - reach) * bedScale),
        right: Math.ceil((p.seenX + reach) * bedScale),
        bottom: Math.ceil((p.seenY + reach) * bedScale),
      };
    }
    /** Draws only these parts of the lower canvas again, or all of it if there are many. */
    function patch(holes) {
      const all = holes.length > 30;
      bedPen.save();
      if (all) clearBed();
      else {
        bedPen.setTransform(1, 0, 0, 1, 0, 0);
        bedPen.beginPath();
        for (const b of holes)
          bedPen.rect(b.left, b.top, b.right - b.left, b.bottom - b.top);
        bedPen.clip();
        bedPen.clearRect(0, 0, bed.width, bed.height);
      }
      const meets = ({ bed: a }) =>
        holes.some(
          (b) =>
            a.left < b.right &&
            a.right > b.left &&
            a.top < b.bottom &&
            a.bottom > b.top,
        );
      for (const p of bedded)
        if (all || meets(p)) draw(bedPen, p, bedScale, 0, 0);
      bedPen.restore();
    }
    function clearBed() {
      bedPen.setTransform(1, 0, 0, 1, 0, 0);
      bedPen.clearRect(0, 0, bed.width, bed.height);
    }

    /** Whether the pile has sunk below the place of the prompt. */
    function clear() {
      const foot = height * 0.24 + 160;
      for (const p of list)
        if (!p.gone && p.y < foot && Math.abs(p.x - width / 2) < 170)
          return false;
      return true;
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
      clearBed();
      for (const p of list) {
        p.laid = false;
        // What the hole took comes out of it whole.
        if (kind.empties) p.gone = false;
        p.fromX = p.seenX;
        p.fromY = p.seenY;
        p.fromA = p.seenA % (Math.PI * 2);
        p.fromSize = p.size;
        p.wait = ((height - p.homeY) / height) * 0.35 + Math.random() * 0.12;
      }
      if (!frame) frame = next(step);
    }

    function finish() {
      cancelAnimationFrame(frame);
      removeEventListener("resize", finish);
      removeEventListener("keydown", onKey, true);
      for (const type of ["wheel", "touchmove"])
        document.removeEventListener(type, stay);
      layer.remove();
      for (const el of under) el.inert = false;
      document.documentElement.classList.remove("crumbled");
      running = false;
      goBack();
      if (before?.isConnected) before.focus({ preventScroll: true });
      rebuilt();
    }

    // A click in the rubble throws the pieces near it up again.
    canvas.addEventListener("pointerdown", (e) => {
      // The focus stays on the button, so Enter still works.
      e.preventDefault();
      if (building || time < kind.drop || kind.empties) return;
      hit = { clock, time };
      world.kick(e.clientX, e.clientY);
      then = performance.now();
      if (!frame) frame = next(step);
    });
    /** The page is gone, so it gets no keys; the browser keeps its own shortcuts. */
    function onKey(e) {
      if (e.ctrlKey || e.metaKey || e.altKey || /^F\d/.test(e.key)) return;
      e.stopPropagation();
      if (e.key === " " && e.target === again && !e.repeat) return;
      if (e.key !== "Tab" && e.key !== "Escape") e.preventDefault();
      if (e.key === "Enter" && !e.repeat && !ask.hidden) rebuild();
    }
    addEventListener("keydown", onKey, true);
    function goBack() {
      if (scrollX !== place[0] || scrollY !== place[1])
        scrollTo({ left: place[0], top: place[1], behavior: "instant" });
    }
    const stay = (e) => e.preventDefault();
    for (const type of ["wheel", "touchmove"])
      document.addEventListener(type, stay, { passive: false });
    // The page moved under the pieces, so their places are wrong: back to the page at once.
    addEventListener("resize", finish);

    // The key goes down first.
    frame = next(take);
  }

  let warm = false;
  /** A browser's first canvas costs it a tenth of a second, so one is drawn before the crash needs it. */
  function warmUp() {
    if (warm || still.matches) return;
    warm = true;
    const from = pieces.canvasOf(64, 64);
    const pen = from.getContext("2d");
    const to = pieces.canvasOf(innerWidth, innerHeight);
    const over = to.getContext("2d");
    if (!pen || !over) return;
    pen.fillRect(0, 0, 40, 40);
    over.setTransform(0.9, 0.1, -0.1, 0.9, 20, 20);
    over.drawImage(from, 0, 0);
    over.strokeRect(5, 5, 30, 30);
    // Reading it back is what makes the browser draw, and this way it does so without holding up the page.
    to.toBlob(() => undefined);
    rehearse();
  }

  /** Takes the page apart once for nothing in the browser's spare time, which makes the real one a third faster. */
  function rehearse() {
    if (!window.requestIdleCallback) return;
    const taking = pieces.takeApart([]);
    const go = (idle) => {
      while (!running && idle.timeRemaining() > 5)
        if (taking.next().done) return;
      if (!running) requestIdleCallback(go);
    };
    requestIdleCallback(go);
  }

  return { fall, warmUp };
})();
