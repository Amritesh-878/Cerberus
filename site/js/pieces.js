/* Takes the visible page apart for the crash: words, icons and boxes as a picture that can be moved. */
/* exported pieces */
const pieces = (() => {
  /** How much of the screen the boxes fill once they lie in the pile. */
  const PILE = 0.2;
  const SHEET = 2048;
  const COLOUR = /(?:rgba?|color|oklab|oklch)\([^)]*\)/g;
  const rand = (low, high) => low + Math.random() * (high - low);
  /** Pixels for each CSS pixel, fewer on a big sharp screen; a phone's are few enough to take them all. */
  const ratio = () =>
    Math.min(
      devicePixelRatio || 1,
      Math.max(1.5, Math.sqrt(3e6 / (innerWidth * innerHeight))),
    );
  /** Text smaller than this falls as bits of words, which nobody can tell from letters in a pile. */
  const SMALL_TEXT = 22;
  const canvasOf = (width, height) => {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    return canvas;
  };

  /** One piece. All have the same fields, so the browser can run through them fast. */
  const make = (set) => ({
    homeX: 0,
    homeY: 0,
    x: set.homeX,
    y: set.homeY,
    /** Where it was a step ago, and where it last lay still. */
    px: set.homeX,
    py: set.homeY,
    lastX: set.homeX,
    lastY: set.homeY,
    lastA: 0,
    sx: -1e4,
    sy: -1e4,
    /** Where it is drawn: once landed, a little behind, so the pile's small pushes don't show as trembling. */
    seenX: set.homeX,
    seenY: set.homeY,
    seenA: 0,
    landed: 0,
    /** The way it was last drawn moving, and how often that turned back. */
    goX: 0,
    goY: 0,
    turns: 0,
    fromX: 0,
    fromY: 0,
    fromA: 0,
    fromSize: 1,
    w: 0,
    h: 0,
    r: 0,
    /** Its picture, the same with its edge drawn, and what is left of it after a bite. */
    sprite: null,
    rimmed: null,
    bitten: null,
    dx: 0,
    dy: 0,
    dw: 0,
    dh: 0,
    /** A shard's corners, and how much of the line along its edge shows, all of it once it is loose. */
    shape: null,
    edge: 0,
    text: false,
    /** Drawn on the lower canvas, which holds what lies still, and the pixels it covers there. */
    laid: false,
    bed: null,
    tall: 0,
    head: -1,
    crumb: false,
    /** The edge it goes down behind at the end of the way back. */
    foot: Infinity,
    sunk: 0,
    gone: false,
    a: 0,
    size: 1,
    homeSize: 1,
    end: 1,
    /** Seconds until it comes loose. */
    wait: 0,
    /** For the black hole: how far off it starts, at what angle, and how many seconds its way in takes. */
    far: 0,
    turn: 0,
    last: 0,
    vx: 0,
    vy: 0,
    va: 0,
    solid: false,
    asleep: false,
    free: false,
    rests: false,
    held: false,
    still: 0,
    ...set,
  });

  /** Shared pictures that every piece is drawn from, which is much faster than a canvas for each. */
  function sheets() {
    let pen = null;
    let x = 0;
    let y = 0;
    let row = 0;
    const made = [];
    /** Turns the sheets into plain bitmaps: WebKit copies a whole canvas each time something is drawn from it. */
    function seal() {
      const bitmaps = new Map();
      for (const sprite of made) {
        const from = sprite.sheet;
        if (!from.transferToImageBitmap) return;
        if (!bitmaps.has(from)) bitmaps.set(from, from.transferToImageBitmap());
        sprite.sheet = bitmaps.get(from);
      }
    }
    /** Paints a `width` by `height` picture, in CSS pixels, whose left top is the pen's origin. */
    function add(width, height, paint) {
      const scale = ratio();
      const w = Math.min(SHEET, Math.ceil(width * scale));
      const h = Math.min(SHEET, Math.ceil(height * scale));
      if (x + w > SHEET) {
        x = 0;
        y += row + 1;
        row = 0;
      }
      if (!pen || y + h > SHEET) {
        pen = (
          window.OffscreenCanvas
            ? new OffscreenCanvas(SHEET, SHEET)
            : canvasOf(SHEET, SHEET)
        ).getContext("2d");
        x = y = row = 0;
      }
      pen.save();
      pen.beginPath();
      pen.rect(x, y, w, h);
      pen.clip();
      pen.translate(x, y);
      pen.scale(scale, scale);
      paint(pen);
      pen.restore();
      const sprite = { sheet: pen.canvas, x, y, w, h };
      made.push(sprite);
      x += w + 1;
      row = Math.max(row, h);
      return sprite;
    }
    return { add, seal };
  }

  /* ---------- what is on the page ---------- */

  const cut = (view, box) => ({
    ...view,
    left: Math.max(view.left, box.left),
    top: Math.max(view.top, box.top),
    right: Math.min(view.right, box.right),
    bottom: Math.min(view.bottom, box.bottom),
  });

  /** The part of the screen each element can show in, so nothing falls that couldn't be seen. */
  function views() {
    const bar = document.querySelector(".bar");
    const page = {
      left: 0,
      top: 0,
      right: innerWidth,
      bottom: innerHeight,
      // What lies wholly under the bar isn't seen; what is half under it is.
      under: bar.getBoundingClientRect().bottom,
    };
    const known = new Map([
      [document.body, page],
      [bar, { ...page, under: 0 }],
    ]);
    /** What an element's own content shows in: its parent's part, cut by its box if it scrolls or clips. */
    return function within(el) {
      let view = known.get(el);
      if (view) return view;
      view = within(el.parentElement);
      if (
        el.closest(".app") &&
        /auto|clip|hidden|scroll/.test(getComputedStyle(el).overflowY)
      )
        view = cut(view, el.getBoundingClientRect());
      known.set(el, view);
      return view;
    };
  }

  /** Part of it is on screen, and its middle in what clips it. */
  const inside = (box, view) => {
    const x = box.left + box.width / 2;
    const y = box.top + box.height / 2;
    const within = (middle, half, low, high, edge) =>
      middle + (low > 0 ? 0 : half) > low &&
      middle - (high < edge ? 0 : half) < high;
    return (
      box.top + box.height > view.under &&
      within(x, box.width / 2, view.left, view.right, innerWidth) &&
      within(y, box.height / 2, view.top, view.bottom, innerHeight)
    );
  };

  const shows = (colour) =>
    colour !== "transparent" && !/^rgba\(.*, 0\)$/.test(colour);

  /** What a box is painted with, or null for one that shows nothing. */
  function lookOf(style) {
    const shadows = [
      ...style.boxShadow.matchAll(
        /((?:rgba?|color|oklab|oklch)\([^)]*\)) (-?[\d.]+)px (-?[\d.]+)px (-?[\d.]+)px (-?[\d.]+)px( inset)?/g,
      ),
    ].map(([, colour, x, y, , spread, inset]) => ({
      colour,
      x: Number(x),
      y: Number(y),
      spread: Number(spread),
      inset: Boolean(inset),
    }));
    const sides = ["Top", "Right", "Bottom", "Left"].map((side) => ({
      width: parseFloat(style[`border${side}Width`]) || 0,
      colour: style[`border${side}Color`],
    }));
    for (const side of sides) if (!shows(side.colour)) side.width = 0;
    const gradient = style.backgroundImage.startsWith("linear-gradient")
      ? style.backgroundImage.match(COLOUR)
      : null;
    const fill = shows(style.backgroundColor) ? style.backgroundColor : null;
    const lined = sides.some((s) => s.width);
    if (!fill && !gradient && !lined && !shadows.length) return null;
    const outer = shadows.filter((s) => !s.inset);
    const reach = (way) =>
      Math.max(0, ...outer.map((s) => s.spread + way.x * s.x + way.y * s.y));
    return {
      fill,
      gradient,
      sides,
      lined,
      inner: shadows.filter((s) => s.inset),
      outer,
      round: parseFloat(style.borderTopLeftRadius) || 0,
      footRound: parseFloat(style.borderBottomLeftRadius) || 0,
      left: reach({ x: -1, y: 0 }),
      right: reach({ x: 1, y: 0 }),
      top: reach({ x: 0, y: -1 }),
      bottom: reach({ x: 0, y: 1 }),
    };
  }

  /** Paints a box as the browser does, its left top at the origin. */
  function paintBox(pen, look, width, height) {
    const corner = (r) => Math.max(0, Math.min(r, width / 2, height / 2));
    const outline = (grow) => {
      const top = corner(look.round) && corner(look.round) + grow;
      const foot = corner(look.footRound) && corner(look.footRound) + grow;
      return [top, top, foot, foot].map((r) => Math.max(0, r));
    };
    const path = (x, y, grow) =>
      pen.roundRect(
        x - grow,
        y - grow,
        Math.max(0, width + 2 * grow),
        Math.max(0, height + 2 * grow),
        outline(grow),
      );
    // The first shadow in the list lies on top.
    for (const s of [...look.outer].reverse()) {
      pen.beginPath();
      path(s.x, s.y, s.spread);
      pen.fillStyle = s.colour;
      pen.fill();
    }
    if (look.fill || look.gradient) {
      pen.beginPath();
      path(0, 0, 0);
      pen.fillStyle = look.fill ?? "transparent";
      if (look.gradient) {
        const down = pen.createLinearGradient(0, 0, 0, height);
        look.gradient.forEach((c, i, all) =>
          down.addColorStop(i / Math.max(1, all.length - 1), c),
        );
        pen.fillStyle = down;
      }
      pen.fill();
    }
    pen.save();
    pen.beginPath();
    path(0, 0, 0);
    pen.clip();
    for (const s of [...look.inner].reverse()) {
      pen.beginPath();
      pen.rect(-9, -9, width + 18, height + 18);
      path(s.x, s.y, -s.spread);
      pen.fillStyle = s.colour;
      pen.fill("evenodd");
    }
    pen.restore();
    const [top, right, bottom, left] = look.sides;
    if (look.sides.every((s) => s.width === top.width && top.width)) {
      pen.beginPath();
      path(0, 0, -top.width / 2);
      pen.lineWidth = top.width;
      pen.strokeStyle = top.colour;
      pen.stroke();
      return;
    }
    const line = (side, ...area) => {
      if (!side.width) return;
      pen.fillStyle = side.colour;
      pen.fillRect(...area);
    };
    line(top, 0, 0, width, top.width);
    line(bottom, 0, height - bottom.width, width, bottom.width);
    line(left, 0, 0, left.width, height);
    line(right, width - right.width, 0, right.width, height);
  }

  /** An icon's shapes, drawn at the size it has on the page. */
  function paintIcon(pen, svg, width, height) {
    const view = svg.viewBox.baseVal;
    pen.translate(width / 2, height / 2);
    const scale = Math.min(width / view.width, height / view.height);
    pen.scale(scale, scale);
    pen.translate(-view.x - view.width / 2, -view.y - view.height / 2);
    for (const el of svg.querySelectorAll("path, rect")) {
      const style = getComputedStyle(el);
      const shape = new Path2D(el.getAttribute("d") ?? "");
      if (el.matches("rect")) {
        const at = (name) => Number(el.getAttribute(name) ?? 0);
        shape.roundRect(at("x"), at("y"), at("width"), at("height"), at("rx"));
      }
      if (style.fill !== "none") {
        pen.fillStyle = style.fill;
        pen.fill(shape);
      }
      if (style.stroke === "none") continue;
      pen.strokeStyle = style.stroke;
      pen.lineWidth = parseFloat(style.strokeWidth);
      pen.lineCap = style.strokeLinecap;
      pen.lineJoin = style.strokeLinejoin;
      pen.stroke(shape);
    }
  }

  /**
   * Everything on screen as pieces, in the order the page paints them, each with its place and its picture.
   * It fills `list` bit by bit, so a slow computer can show frames in between.
   */
  function* takeApart(list) {
    const { add: paint, seal } = sheets();
    const drawn = new Map();
    const ruler = canvasOf(1, 1).getContext("2d");
    // A bigger screen breaks into bigger shards, not into more of them.
    const grain = Math.max(1, Math.sqrt((innerWidth * innerHeight) / 1.3e6));

    /** `box` is what falls; the picture may reach past it by `more`, as a key's lower edge does. */
    function add(box, sprite, more, extra) {
      const x = box.left + box.width / 2;
      const y = box.top + box.height / 2;
      list.push(
        make({
          homeX: x,
          homeY: y,
          w: box.width,
          h: box.height,
          sprite,
          dx: -box.width / 2 - more.left,
          dy: -box.height / 2 - more.top,
          dw: sprite.w / ratio(),
          dh: sprite.h / ratio(),
          ...extra,
        }),
      );
    }

    const NONE = { left: 0, top: 0 };

    /**
     * Sprites start on a whole pixel of the screen, with the rest of the place inside them, or the first picture
     * would be softer than the page. This is how far a picture that starts at `left`, `top` lies inside its sprite.
     */
    const inset = (left, top) => {
      const scale = ratio();
      const rest = (at) => at - Math.floor(at * scale + 0.01) / scale;
      return { x: rest(left), y: rest(top) };
    };
    /** A box as the browser paints it, on whole pixels. */
    const snapped = (box) => {
      const scale = devicePixelRatio || 1;
      const snap = (at) => Math.round(at * scale) / scale;
      const left = snap(box.left);
      const top = snap(box.top);
      const width = snap(box.left + box.width) - left;
      const height = snap(box.top + box.height) - top;
      return { left, top, width, height };
    };

    /** Adds the piece `box`, whose picture reaches past it by `more` and is `width` by `height`. */
    function addPicture(box, more, width, height, picture, extra, outline) {
      const by = inset(box.left - more.left, box.top - more.top);
      const moved = (what) => (pen) => {
        pen.translate(by.x, by.y);
        what(pen);
      };
      const wide = width + by.x;
      const tall = height + by.y;
      add(
        box,
        paint(wide, tall, moved(picture)),
        { left: more.left + by.x, top: more.top + by.y },
        {
          rimmed: outline
            ? rim(wide, tall, moved(picture), moved(outline))
            : null,
          ...extra,
        },
      );
    }

    /** The same picture with a line along its edge, which shows the piece on the dark page once it is loose. */
    const rim = (width, height, picture, outline) =>
      paint(width, height, (pen) => {
        pen.save();
        picture(pen);
        pen.restore();
        pen.beginPath();
        outline(pen);
        // It shrinks with the piece.
        pen.lineWidth = 1.5;
        pen.strokeStyle = "#4a4a4a";
        pen.stroke();
      });

    /** Where a font's letters stand in a line. */
    const fonts = new Map();
    const fontOf = (style) => {
      const name = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
      let font = fonts.get(name);
      if (!font) {
        ruler.font = name;
        const size = ruler.measureText("x");
        font = {
          name,
          up: size.fontBoundingBoxAscent,
          down: size.fontBoundingBoxDescent,
          tall: parseFloat(style.fontSize),
        };
        fonts.set(name, font);
      }
      return font;
    };

    /** A letter or a few; `box` is its place in the line. */
    function letters(text, box, style, font) {
      const scale = ratio();
      const by = inset(box.left - 2, box.top);
      const middle = box.top + (box.height - font.up - font.down) / 2;
      // The browser puts a line's foot on a whole pixel.
      const foot = Math.round((middle + font.up) * scale) / scale;
      const down = foot - box.top + by.y;
      const start = Math.round(by.x * scale * 4) / 4 / scale;
      const key = `${text}|${style.color}|${font.name}|${start.toFixed(2)}|${down.toFixed(2)}`;
      let sprite = drawn.get(key);
      if (!sprite) {
        sprite = paint(box.width + 4 + by.x, box.height + by.y, (pen) => {
          pen.font = font.name;
          pen.fillStyle = style.color;
          pen.fillText(text, 2 + start, down);
        });
        drawn.set(key, sprite);
      }
      const at = { left: 2 + by.x, top: by.y };
      add(box, sprite, at, { text: true, tall: font.tall * 0.6 });
    }

    const bitsOf = (text, font) =>
      text.matchAll(font.tall < SMALL_TEXT ? /\S{1,6}/g : /\S/g);

    const range = document.createRange();
    function textOf(node, style, view) {
      const font = fontOf(style);
      for (const { 0: bit, index } of bitsOf(node.data, font)) {
        range.setStart(node, index);
        range.setEnd(node, index + bit.length);
        const box = range.getBoundingClientRect();
        // A bit that was broken across two lines stays out, as it has no one place.
        if (!box.width || box.height > font.tall * 2.4) continue;
        if (inside(box, view)) letters(bit, box, style, font);
      }
    }

    /** Text with no node to measure: what a field holds or hints at, and a bullet. */
    function loose(text, left, top, height, style, view) {
      const font = fontOf(style);
      ruler.font = font.name;
      let x = left;
      let read = 0;
      for (const { 0: bit, index } of bitsOf(text, font)) {
        x += ruler.measureText(text.slice(read, index)).width;
        // A long line goes on out of sight.
        if (x > view.right) break;
        const { width } = ruler.measureText(bit);
        const box = { left: x, top, width, height };
        if (inside(box, view)) letters(bit, box, style, font);
        x += width;
        read = index + bit.length;
      }
    }
    function hidden(el, box, style, view) {
      const within = (side) =>
        parseFloat(style[`padding${side}`]) +
        parseFloat(style[`border${side}Width`]);
      const tall = parseFloat(style.lineHeight) || box.height;
      if (el.matches("input[type=text], input[type=search], textarea")) {
        const text = el.value || el.placeholder;
        const look = el.value ? style : getComputedStyle(el, "::placeholder");
        const top = box.top + within("Top");
        const own = cut(view, box);
        loose(text, box.left + within("Left"), top, tall, look, own);
      }
      if (el.matches(".log .b"))
        loose(
          "●",
          box.left,
          box.top,
          tall,
          getComputedStyle(el, "::before"),
          view,
        );
      // On a phone a key shows its short name, drawn by the style sheet in place of the long one.
      if (el.matches(".cap span") && style.fontSize === "0px")
        loose(
          el.dataset.short,
          box.left,
          box.top,
          box.height,
          getComputedStyle(el, "::before"),
          view,
        );
    }

    /** Small boxes fall whole; a big one breaks into shards. */
    function boxOf(el, style, view, extra) {
      const box = el.getBoundingClientRect();
      if (box.width < 3 || box.height < 3) return;
      const at = snapped(box);
      if (el instanceof HTMLImageElement) {
        // A picture that didn't load can't be drawn.
        if (!el.naturalWidth) return;
        const picture = (pen) => pen.drawImage(el, 0, 0, at.width, at.height);
        if (inside(at, view))
          addPicture(at, NONE, at.width, at.height, picture, extra);
        return;
      }
      if (el instanceof SVGElement) {
        if (!inside(box, view)) return;
        const { width, height } = box;
        const icon = (pen) => paintIcon(pen, el, width, height);
        addPicture(box, NONE, width, height, icon, extra);
        return;
      }
      hidden(el, box, style, view);
      const look = lookOf(style);
      if (!look) return;
      const { width, height } = at;
      const small = width <= 190 && height <= 100;
      if (small && Math.max(width / height, height / width) < 2) {
        if (!inside(at, view)) return;
        const wide = width + look.left + look.right;
        const tall = height + look.top + look.bottom;
        const picture = (pen) => {
          pen.translate(look.left, look.top);
          paintBox(pen, look, width, height);
        };
        const round = Math.min(look.round, width / 2, height / 2);
        const outline = look.lined
          ? null
          : (pen) => pen.roundRect(look.left, look.top, width, height, round);
        addPicture(at, look, wide, tall, picture, extra, outline);
        return;
      }
      shards(at, look, small, view);
    }

    function shards(at, look, small, view) {
      // A long box breaks into lengths, so every piece can roll.
      const side = Math.max(5, Math.min(at.width, at.height) * 1.3);
      const count = (length, big) =>
        Math.max(1, Math.round(length / (small ? side : big)));
      const across = count(at.width, rand(90, 130) * grain);
      const down = count(at.height, rand(66, 96) * grain);
      const crack = (length, parts) => Math.min(22, (length / parts) * 0.2);
      const cx = crack(at.width, across);
      const cy = crack(at.height, down);
      // The corners the shards share, moved about so the cracks aren't straight.
      const grid = Array.from({ length: across + 1 }, (_, i) =>
        Array.from({ length: down + 1 }, (_, j) => [
          (at.width * i) / across + (i % across ? rand(-cx, cx) : 0),
          (at.height * j) / down + (j % down ? rand(-cy, cy) : 0),
        ]),
      );
      const filled = look.fill || look.gradient;
      const [top, right, bottom, left] = look.sides;
      for (let i = 0; i < across; i++)
        for (let j = 0; j < down; j++) {
          const edge =
            (i === 0 && left.width) ||
            (i === across - 1 && right.width) ||
            (j === 0 && top.width) ||
            (j === down - 1 && bottom.width);
          if (!filled && !edge) continue;
          const corners = [
            grid[i][j],
            grid[i + 1][j],
            grid[i + 1][j + 1],
            grid[i][j + 1],
          ];
          // A frame without a filling is only as thick as its line.
          if (!filled && down === 1 && !bottom.width)
            corners[2][1] = corners[3][1] = 6;
          shard(at, look, corners, { i, j, across, down }, view, filled);
        }
    }

    function shard(at, look, corners, cell, view, filled) {
      const xs = corners.map((c) => c[0]);
      const ys = corners.map((c) => c[1]);
      const x = Math.min(...xs);
      const y = Math.min(...ys);
      const width = Math.max(...xs) - x;
      const height = Math.max(...ys) - y;
      const part = { left: at.left + x, top: at.top + y, width, height };
      if (!inside(part, view)) return;
      const more = {
        left: cell.i ? 1 : look.left,
        right: cell.i < cell.across - 1 ? 1 : look.right,
        top: cell.j ? 1 : look.top,
        bottom: cell.j < cell.down - 1 ? 1 : look.bottom,
      };
      const midX = x + width / 2;
      const midY = y + height / 2;
      const wide = width + more.left + more.right;
      const tall = height + more.top + more.bottom;
      const picture = (pen) => {
        pen.translate(more.left - x, more.top - y);
        pen.beginPath();
        // A little past the cracks, or a hairline of background shows along them.
        for (const [cornerX, cornerY] of corners)
          pen.lineTo(
            cornerX + (cornerX < midX ? -more.left : more.right),
            cornerY + (cornerY < midY ? -more.top : more.bottom),
          );
        pen.closePath();
        pen.clip();
        paintBox(pen, look, at.width, at.height);
      };
      const outline = (pen) => {
        for (const [cornerX, cornerY] of corners)
          pen.lineTo(cornerX - x + more.left, cornerY - y + more.top);
        pen.closePath();
      };
      const shape = corners.map(([a, b]) => [a - midX, b - midY]);
      const edge = filled ? outline : null;
      addPicture(part, more, wide, tall, picture, { shape }, edge);
    }

    const walk = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
      (node) =>
        node.nodeType === 1 &&
        node.matches("script, noscript, dialog, .skip, [hidden], svg *")
          ? NodeFilter.FILTER_REJECT
          : NodeFilter.FILTER_ACCEPT,
    );
    const within = views();
    const heads = [...document.querySelectorAll(".head")];
    const bar = document.querySelector(".bar");
    let ofBar = 0;
    let seen = 0;
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      if (node === bar.nextElementSibling) ofBar = list.length;
      const el = node.nodeType === 3 ? node.parentElement : node;
      if (++seen % 24 === 0) yield;
      const css = getComputedStyle(el);
      const view = within(el);
      if (css.display === "none" || css.visibility === "hidden") continue;
      if (node !== el) {
        if (node.data.trim()) textOf(node, css, view);
        continue;
      }
      const head = heads.indexOf(el.closest(".head"));
      boxOf(el, css, view, { head });
    }
    // The bar comes first in the page and lies over the rest.
    list.push(...list.splice(0, ofBar));
    // Shrunk as they fall, or the boxes alone would fill the screen again.
    const area = list
      .filter((p) => !p.text)
      .reduce((sum, p) => sum + p.w * p.h, 0);
    const fit = Math.sqrt((innerWidth * innerHeight * PILE) / (area || 1));
    for (const p of list)
      if (!p.text) p.end = Math.min(1, p.w * p.h > 3000 ? fit * 0.9 : 0.85);
    yield;
    seal();
  }

  return { takeApart, make, canvasOf, rand, ratio };
})();
