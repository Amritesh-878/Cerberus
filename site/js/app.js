/* The demo window. It follows what the guide says the app does; change both together. */
const demo = (() => {
  const root = document.getElementById("app");
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const COLOURS = { Work: "#4d94ff", Personal: "#45d062", Spare: "#a970ff" };
  const USED = { Work: [64, 31], Personal: [12, 8], Spare: [0, 3] };
  const WARN = 90;
  const KEY = "cerberus-demo";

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

  const CHATS = {
    planner: [
      ["u", "Plan the tax line for the cart, then write it up as TASK-012."],
      ["b", "Read cart.ts and checkout.md."],
      ["b", "Wrote plans/tasks/task-012.md, with tests for the zero-tax case."],
      ["t", "TASK-012 is ready for Start a task."],
    ],
    coder: [
      ["u", "Read AGENTS.md, then plans/tasks/task-012.md, and do that task."],
      ["b", "Updated cart.ts to round tax once, at the end."],
      ["b", "Ran the tests: 14 passed."],
      ["t", "Wrote the handoff to plans/completed/task-012.md."],
    ],
    api: [
      ["u", "Why do sign-ins fail on the test server?"],
      ["b", "Read auth/token.ts and the server log."],
      [
        "t",
        "The server's clock is four minutes ahead, so new tokens look expired.",
      ],
    ],
    blog: [
      ["u", "The images on the index page load slowly."],
      ["b", "Resized 11 images and added width and height to each."],
      ["t", "The page went from 6.2 MB to 740 KB."],
    ],
  };

  const FOUND = [
    [
      "Failing sign-ins on test",
      "api",
      "Work",
      "yesterday",
      "The authentication token was fine. The server's clock was four minutes ahead.",
    ],
    [
      "Tax rounding",
      "shop",
      "Personal",
      "3 days ago",
      "Round once, at the end. The invoice was rounding every line.",
    ],
    [
      "Postgres or SQLite",
      "api",
      "Spare",
      "last week",
      "One writer and a small file: SQLite is enough here.",
    ],
    [
      "Flaky checkout test",
      "shop",
      "Work",
      "2 weeks ago",
      "It fails at midnight UTC, because the invoice date changes during the test.",
    ],
    [
      "Move sessions to cookies",
      "api",
      "Personal",
      "3 weeks ago",
      "Cookie authentication works with the old clients too, so both can run for a while.",
    ],
    [
      "RSS feed for the blog",
      "blog",
      "Spare",
      "a month ago",
      "The feed needs absolute links. The builder now adds the site address.",
    ],
  ];

  const fresh = () => ({
    tabs: [
      {
        id: "planner",
        project: "shop",
        name: "planner",
        account: "Work",
        chat: CHATS.planner,
      },
      {
        id: "coder",
        project: "shop",
        name: "TASK-012 · Tax line",
        account: "Work",
        parent: "planner",
        task: "TASK-012",
        stage: "handoff sent",
        chat: CHATS.coder,
      },
      {
        id: "api",
        project: "api",
        name: "planner",
        account: "Personal",
        chat: CHATS.api,
      },
      {
        id: "blog",
        project: "blog",
        name: "planner",
        account: "Spare",
        chat: CHATS.blog,
      },
    ].map((t) => ({ state: "idle", draft: "", context: 38, ...t })),
    active: "planner",
    split: null,
  });

  let s = fresh();
  let used = structuredClone(USED);
  let pop = null;
  let view = "chat";
  let dead = "";
  let focus = "";
  const services = [
    { name: "dev server", up: "localhost:5173", state: "up", exits: [] },
    { name: "tunnel", up: "cloudflared, port 5173", state: "up", exits: [] },
  ];

  const tab = (id) => s.tabs.find((t) => t.id === id);
  const active = () => tab(s.active);
  const top = (t) => (t?.parent ? tab(t.parent) : t);

  /* ---------- kept for this browser tab, so a reload brings the tabs back ---------- */

  function save() {
    try {
      sessionStorage.setItem(KEY, JSON.stringify(s));
    } catch {
      // Storage can be blocked; the demo then starts over on a reload.
    }
  }
  try {
    const kept = JSON.parse(sessionStorage.getItem(KEY));
    if (kept?.tabs?.length) {
      s = kept;
      sleep();
    }
  } catch {
    s = fresh();
  }

  function sleep() {
    for (const t of s.tabs) {
      t.state = "asleep";
      t.draft = "";
    }
    s.active = null;
    s.split = null;
  }

  const later = (ms, fn) =>
    setTimeout(fn, still.matches ? Math.min(ms, 150) : ms);

  /* ---------- actions ---------- */

  /** Adds the lines one by one, then runs done. A restart in between stops it. */
  function reply(t, lines, done) {
    t.state = "busy";
    draw();
    let i = 0;
    const next = () => {
      if (t.state !== "busy") return;
      if (i < lines.length) {
        t.chat = [...t.chat, lines[i++]];
        draw();
        later(750, next);
        return;
      }
      t.state = "idle";
      done?.();
      draw();
    };
    later(700, next);
  }

  function show(id) {
    const t = tab(id);
    s.active = id;
    view = "chat";
    if (t.state === "asleep") {
      t.state = "busy";
      later(700, () => {
        if (t.state !== "busy") return;
        t.state = "idle";
        draw();
      });
    }
    draw();
  }

  function send(t) {
    const text = t.draft.trim();
    if (!text || t.state !== "idle") return;
    t.draft = "";
    t.chat = [...t.chat, ["u", text]];
    if (t.stage === "typed") {
      t.stage = "working";
      return reply(
        t,
        [
          ["b", `Read plans/tasks/${t.task.toLowerCase()}.md.`],
          ["b", "Updated invoice.ts to use the cart's rounding."],
          ["b", "Ran the tests: 19 passed."],
          [
            "t",
            `Wrote the handoff to plans/completed/${t.task.toLowerCase()}.md.`,
          ],
        ],
        () => (t.stage = "Handoff ready"),
      );
    }
    if (/handoff is ready/.test(text))
      return reply(t, [
        ["b", "Read the handoff and the diff."],
        ["t", "It matches the task. Ready for your review."],
      ]);
    if (/^continue$/i.test(text))
      return reply(t, [
        ["b", `Picked the chat up on ${t.account}.`],
        ["t", "Carrying on with the task that hit the limit."],
      ]);
    if (/^\/compact$/i.test(text)) {
      t.context = 9;
      return reply(t, [["d", "Compacted. The Context card went down."]]);
    }
    if (/^\/clear$/i.test(text)) {
      t.chat = [];
      t.context = 2;
      return draw();
    }
    if (/^\/?help$/i.test(text))
      return reply(t, [
        [
          "d",
          "Try: /compact, /clear, or cerberus open <project>. Anything else would go to Claude Code in the app.",
        ],
      ]);
    const open = text.match(/^cerberus open\s*(.*)$/i);
    if (open) {
      const word = open[1].toLowerCase();
      const hit = s.tabs.find(
        (o) => word && `${o.project} ${o.name}`.toLowerCase().includes(word),
      );
      if (hit) return show(hit.id);
      return reply(t, [
        [
          "d",
          `No match. Projects: ${[...new Set(s.tabs.map((o) => o.project))].join(", ")}.`,
        ],
      ]);
    }
    return reply(t, [
      [
        "d",
        "This is only a demo, so no AI answers here. In the app, your message goes to Claude Code.",
      ],
    ]);
  }

  const clock = (hours) =>
    new Date(Date.now() + hours * 3600e3)
      .toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })
      .toLowerCase();

  /** The planner of the shop project, awake and on screen. */
  function planner() {
    const t = tab("planner");
    if (t.state === "asleep") t.state = "idle";
    s.active = t.id;
    s.split = null;
    return t;
  }

  function limit() {
    const t = planner();
    used = structuredClone(USED);
    used[t.account][0] = 100;
    view = "panel";
    pop = null;
    draw();
    later(1100, () => {
      if (used[t.account][0] < 100 || pop) return;
      const free = Object.keys(COLOURS)
        .filter((a) => a !== t.account && used[a][0] < WARN)
        .sort((a, b) => used[a][0] - used[b][0]);
      pop = { kind: "limit", from: t.account, until: clock(2.2), free };
      draw();
    });
  }

  function move(account) {
    const t = tab("planner");
    t.account = account;
    t.draft = "continue";
    pop = null;
    view = "chat";
    focus = `prompt-${t.id}`;
    draw();
  }

  function message() {
    const from = planner();
    const to = ["api", "blog"].map(tab).find((t) => t.account !== from.account);
    if (to.state === "asleep") to.state = "idle";
    view = "chat";
    pop = {
      kind: "message",
      from,
      to,
      text: `The cart now rounds tax once, at the end. Please do the same wherever ${to.project} shows a total.`,
      edited: false,
    };
    draw();
  }

  function deliver() {
    const { from, to, text, edited } = pop;
    pop = null;
    to.chat = [
      ...to.chat,
      [
        "m",
        `Message from @${from.account.toLowerCase()}-${from.name}\n${text}`,
        COLOURS[from.account],
      ],
    ];
    from.chat = [
      ...from.chat,
      ["d", edited ? "Delivered as you edited it." : "Delivered."],
    ];
    s.active = to.id;
    s.split = [from.id, to.id];
    reply(to, [
      ["b", "Found one place that rounds each line."],
      ["t", "Changed it to round once, like the cart."],
    ]);
  }

  function reject() {
    const { from } = pop;
    pop = null;
    from.chat = [...from.chat, ["d", "Rejected. Nothing was sent."]];
    draw();
  }

  function task() {
    const t = planner();
    view = "chat";
    pop = { kind: "task", account: t.account, tree: true };
    draw();
  }

  function startTask() {
    const id = "TASK-013";
    s.tabs = s.tabs.filter((t) => t.id !== "coder-2");
    const at = s.tabs.findIndex((t) => t.id === "coder");
    s.tabs.splice(at + 1, 0, {
      id: "coder-2",
      project: "shop",
      name: `${id} · Invoice rounding`,
      account: pop.account,
      parent: "planner",
      task: id,
      stage: "typed",
      branch: pop.tree ? "feat/task-013" : "main",
      folder: pop.tree ? "shop-task-013" : "shop",
      state: "idle",
      context: 6,
      chat: [
        [
          "d",
          pop.tree
            ? "New worktree shop-task-013 on feat/task-013"
            : "Opened in shop",
        ],
      ],
      draft: "Read AGENTS.md, then plans/tasks/task-013.md, and do that task.",
    });
    s.active = "coder-2";
    pop = null;
    focus = "prompt-coder-2";
    draw();
  }

  function sendBack(t) {
    const p = tab(t.parent);
    if (p.state === "asleep") p.state = "idle";
    t.stage = "handoff sent";
    s.split = [p.id, t.id];
    s.active = p.id;
    const line = `${t.task} handoff is ready: plans/completed/${t.task.toLowerCase()}.md`;
    if (p.account === t.account) {
      p.draft = line;
      focus = `prompt-${p.id}`;
      return draw();
    }
    // Another account's planner gets the line through the approval popup, as in the app.
    pop = {
      kind: "message",
      from: t,
      to: p,
      text: line,
      edited: false,
      handoff: true,
    };
    draw();
  }

  function search(words) {
    pop = { kind: "search", words };
    draw();
  }

  /** One letter added, missing or changed, or two neighbours swapped. */
  function oneOff(a, b) {
    if (Math.abs(a.length - b.length) > 1) return false;
    let i = 0;
    while (i < a.length && a[i] === b[i]) i++;
    const x = a.slice(i);
    const y = b.slice(i);
    return (
      x.slice(1) === y ||
      x === y.slice(1) ||
      x.slice(1) === y.slice(1) ||
      (x[0] === y[1] && x[1] === y[0] && x.slice(2) === y.slice(2))
    );
  }

  function spot(word, text) {
    const low = text.toLowerCase();
    const at = low.indexOf(word);
    if (at >= 0) return [at, at + word.length];
    if (!/^[a-z0-9]{5,}$/.test(word)) return null;
    for (const m of low.matchAll(/[a-z0-9]+/g))
      if (oneOff(word, m[0])) return [m.index, m.index + m[0].length];
    return null;
  }

  function lit(text, words) {
    const spans = words
      .map((w) => spot(w, text))
      .filter(Boolean)
      .sort((a, b) => a[0] - b[0]);
    const out = [];
    let at = 0;
    for (const [from, to] of spans) {
      if (from < at) continue;
      out.push(text.slice(at, from), h("mark", null, text.slice(from, to)));
      at = to;
    }
    out.push(text.slice(at));
    return out;
  }

  function openFound([name, project, account, , said]) {
    const id = `found-${name}`;
    if (!tab(id)) {
      const last = s.tabs.findLastIndex((t) => t.project === project);
      s.tabs.splice(last + 1, 0, {
        id,
        project,
        name,
        account,
        state: "asleep",
        draft: "",
        context: 21,
        chat: [
          ["d", "Resumed from search"],
          ["t", said],
        ],
      });
    }
    pop = null;
    s.split = null;
    show(id);
  }

  function kill() {
    const v = services[0];
    view = "tabs";
    pop = null;
    if (v.state !== "up") return draw();
    const now = Date.now();
    v.exits = [...v.exits.filter((t) => now - t < 120e3), now];
    if (v.exits.length >= 5) {
      v.state = "crashed";
      return draw();
    }
    v.state = "wait";
    v.left = 2 ** (v.exits.length - 1);
    draw();
    const tick = () => {
      if (v.state !== "wait") return;
      v.left--;
      if (v.left <= 0) v.state = "up";
      else setTimeout(tick, 1000);
      draw();
    };
    setTimeout(tick, 1000);
  }

  function crash() {
    pop = null;
    dead = "Cerberus closed unexpectedly.";
    draw();
    setTimeout(() => {
      dead = "Starting Cerberus…";
      sleep();
      draw();
    }, 1100);
    setTimeout(() => {
      dead = "";
      view = "tabs";
      draw();
    }, 2100);
  }

  /* ---------- drawing ---------- */

  const glyph = (account) => {
    const box = h("span", { class: "glyph", c: COLOURS[account] });
    box.innerHTML =
      '<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5.5 8.5 10 4 14.5M11 15h5"/></svg>';
    return box;
  };
  const dot = (account) => h("span", { class: "dot", c: COLOURS[account] });
  const button = (label, onclick, cls, key) =>
    h(
      "button",
      { type: "button", class: cls, onclick, "data-key": key },
      label,
    );

  function sidebar() {
    const projects = [...new Set(s.tabs.map((t) => t.project))];
    const WORDS = {
      busy: "working",
      wait: "needs you",
      asleep: "not started",
      idle: "idle",
    };
    return h(
      "div",
      { class: "sidebar" },
      button(
        "Search tabs and chats",
        () => (search(""), focusIn(".pop input")),
        "finder",
        "finder",
      ),
      h(
        "div",
        { class: "tree", "data-scroll": "tree" },
        projects.map((p) => [
          h("h3", null, p),
          s.tabs
            .filter((t) => t.project === p)
            .map((t) =>
              h(
                "button",
                {
                  type: "button",
                  class: `tab${t.parent ? " sub" : ""}${t.state === "asleep" ? " asleep" : ""}`,
                  "aria-current": String(t.id === s.active),
                  "aria-label": `${t.project}, ${t.name}, ${t.account}, ${WORDS[t.state]}`,
                  title: `${t.name} on ${t.account}`,
                  "data-key": `tab-${t.id}`,
                  onclick: () => {
                    if (!s.split?.includes(t.id)) s.split = null;
                    show(t.id);
                  },
                },
                glyph(t.account),
                h("b", null, t.name),
                h("i", { "data-s": t.state }),
                t.stage && t.stage !== "typed"
                  ? h("small", null, t.stage)
                  : null,
              ),
            ),
        ]),
      ),
      h(
        "div",
        { class: "services" },
        h("h3", null, "Services"),
        services.map((v) =>
          h(
            "div",
            { class: "service" },
            h("span", {
              class: "dot",
              c: {
                up: "var(--good)",
                wait: "var(--warn)",
                crashed: "var(--bad)",
              }[v.state],
            }),
            h(
              "span",
              null,
              v.name,
              h(
                "small",
                null,
                {
                  up: v.up,
                  wait: `starting again in ${v.left} s`,
                  crashed: "crashed",
                }[v.state],
              ),
            ),
            v.state === "crashed"
              ? button(
                  "Restart",
                  () => {
                    v.exits = [];
                    v.state = "up";
                    draw();
                  },
                  "mini",
                  "restart",
                )
              : null,
          ),
        ),
      ),
    );
  }

  function pane(t, inSplit) {
    const area = h("textarea", {
      rows: 1,
      value: t.draft,
      spellcheck: "false",
      autocomplete: "off",
      "aria-label": `Prompt of ${t.project}, ${t.name}`,
      placeholder: t.state === "busy" ? "" : "Type here, or try help",
      "data-key": `prompt-${t.id}`,
      oninput: () => {
        t.draft = area.value;
        form.classList.toggle("ready", t.draft.trim() !== "");
      },
      onkeydown: (e) => {
        if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
        e.preventDefault();
        send(t);
      },
    });
    const form = h(
      "form",
      {
        class: `prompt${t.draft ? " ready" : ""}`,
        onsubmit: (e) => {
          e.preventDefault();
          send(t);
        },
      },
      h("span", { "aria-hidden": "true" }, ">"),
      area,
      h(
        "button",
        { type: "submit", class: "enter", "data-key": `enter-${t.id}` },
        "Enter",
      ),
    );
    return h(
      "div",
      { class: "pane" },
      inSplit
        ? h("div", { class: "who" }, dot(t.account), `${t.project} / ${t.name}`)
        : null,
      t.stage === "Handoff ready"
        ? h(
            "div",
            { class: "handoff" },
            h("span", null, `${t.task}: handoff ready`),
            button("Send to planner", () => sendBack(t), "mini", "back"),
          )
        : null,
      h(
        "div",
        {
          class: "log",
          "data-log": t.id,
          tabindex: 0,
          role: "log",
          "aria-label": `Chat of ${t.name}`,
        },
        t.chat.map(([kind, text, c]) =>
          h("p", { class: kind, c }, kind === "u" ? `> ${text}` : text),
        ),
        t.state === "busy" ? h("p", { class: "d" }, "Working…") : null,
      ),
      form,
    );
  }

  function main() {
    const t = active();
    if (!t)
      return h(
        "div",
        { class: "main" },
        h(
          "div",
          { class: "home" },
          h("b", null, "Your tabs are back"),
          h("p", null, "Nothing has started. Open a tab to resume its chat."),
        ),
      );
    const split = s.split?.includes(t.id) ? s.split.map(tab) : null;
    // The shown tab sits last, since a narrow window shows only the last one.
    return h(
      "div",
      { class: "main" },
      h(
        "div",
        { class: "top" },
        h("span", null, `${t.project} / `, h("b", null, t.name)),
        split
          ? button(
              "Close split",
              () => {
                s.split = null;
                draw();
              },
              "mini",
              "unsplit",
            )
          : h("span", { class: "pill" }, dot(t.account), t.account),
      ),
      h(
        "div",
        { class: `panes${split ? " split" : ""}` },
        split ? split.map((o) => pane(o, true)) : pane(t, false),
      ),
    );
  }

  const meter = (label, value, c) =>
    h(
      "div",
      { class: "meter" },
      h("span", null, label),
      h("span", { class: "track" }, h("i", { style: `width:${value}%`, c })),
      h("span", null, `${value}%`),
    );

  function panel() {
    const t = active() ?? tab("planner");
    const p = top(t);
    return h(
      "div",
      { class: "panel", "data-scroll": "panel" },
      h(
        "div",
        { class: "card" },
        h("h3", null, "Environment"),
        h(
          "div",
          { class: "row" },
          h("em", null, "Account"),
          dot(t.account),
          h("span", null, t.account),
        ),
        h(
          "div",
          { class: "row" },
          h("em", null, "Folder"),
          h("span", null, t.folder ?? t.project),
        ),
        h(
          "div",
          { class: "row" },
          h("em", null, "Branch"),
          h("span", null, t.branch ?? "main"),
        ),
        p.id === "planner"
          ? button("Start a task…", task, "mini", "task")
          : null,
      ),
      h(
        "div",
        { class: "card" },
        h("h3", null, "Context"),
        meter("", t.context),
      ),
      h(
        "div",
        { class: "card" },
        h("h3", null, "Usage"),
        Object.keys(COLOURS).map((a) =>
          h(
            "div",
            { class: "usage" },
            h("div", { class: "name" }, dot(a), a),
            meter(
              "5h",
              used[a][0],
              used[a][0] >= 100 ? "var(--bad)" : COLOURS[a],
            ),
            meter("7d", used[a][1], COLOURS[a]),
          ),
        ),
      ),
    );
  }

  function popup() {
    if (!pop) return null;
    const close = () => {
      pop = null;
      draw();
    };
    const box = (label, cls, ...kids) =>
      h(
        "div",
        { class: "veil" },
        h(
          "div",
          { class: `pop ${cls}`, role: "dialog", "aria-label": label },
          ...kids,
        ),
      );
    if (pop.kind === "limit")
      return box(
        "Limit reached",
        "",
        h("h3", null, `${pop.from} is out until ${pop.until}`),
        h("p", null, "Move planner to:"),
        h(
          "div",
          { class: "btns" },
          pop.free.map((a, i) =>
            h(
              "button",
              {
                type: "button",
                class: i ? "" : "first",
                onclick: () => move(a),
              },
              i ? dot(a) : null,
              a,
            ),
          ),
          button("Not now", close),
        ),
      );
    if (pop.kind === "message") {
      const p = pop;
      const ok = button(
        p.edited ? "Approve edited" : "Approve",
        () => {
          if (!p.handoff) return deliver();
          pop = null;
          p.to.chat = [
            ...p.to.chat,
            [
              "m",
              `Message from @${p.from.account.toLowerCase()}-coder\n${p.text}`,
              COLOURS[p.from.account],
            ],
          ];
          reply(p.to, [
            ["b", "Read the handoff and the diff."],
            ["t", "It matches the task. Ready for your review."],
          ]);
        },
        "first",
      );
      return box(
        "Message between accounts",
        "",
        h("h3", null, "Message between accounts"),
        h(
          "p",
          { class: "route" },
          dot(p.from.account),
          h("b", null, `${p.from.project} / ${p.from.name}`),
          `on ${p.from.account}, to`,
          dot(p.to.account),
          h("b", null, `${p.to.project} / ${p.to.name}`),
          `on ${p.to.account}`,
        ),
        h("textarea", {
          rows: 4,
          value: p.text,
          "aria-label": "The message. You can edit it.",
          "data-key": "message",
          oninput: (e) => {
            p.text = e.target.value;
            p.edited = true;
            ok.textContent = "Approve edited";
          },
        }),
        h("div", { class: "btns" }, ok, button("Reject", reject)),
      );
    }
    if (pop.kind === "task") {
      const p = pop;
      const radio = (name, label, on, pick, account) =>
        h(
          "label",
          null,
          h("input", { type: "radio", name, checked: on, onchange: pick }),
          account ? dot(account) : null,
          label,
        );
      return box(
        "Start a task",
        "",
        h("h3", null, "Start a task"),
        h("p", null, "task-013.md · Invoice rounding"),
        h(
          "fieldset",
          null,
          h("legend", null, "Account"),
          Object.keys(COLOURS).map((a) =>
            radio("account", a, a === p.account, () => (p.account = a), a),
          ),
        ),
        h(
          "fieldset",
          null,
          h("legend", null, "Folder"),
          radio("folder", "New worktree", p.tree, () => (p.tree = true)),
          radio("folder", "Project folder", !p.tree, () => (p.tree = false)),
        ),
        h(
          "div",
          { class: "btns" },
          button("Open", startTask, "first"),
          button("Cancel", close),
        ),
      );
    }
    const hits = h("div", { class: "hits", role: "status" });
    const fill = () => {
      const words = pop.words.toLowerCase().split(/\s+/).filter(Boolean);
      const list = FOUND.filter((f) =>
        words.every((w) => [0, 1, 4].some((i) => spot(w, f[i]))),
      );
      hits.replaceChildren(
        ...(list.length
          ? list.map((f) =>
              h(
                "button",
                { type: "button", class: "hit", onclick: () => openFound(f) },
                h(
                  "span",
                  { class: "name" },
                  dot(f[2]),
                  h("b", null, ...lit(f[0], words)),
                ),
                h("small", null, ...lit(f[1], words), ` · ${f[2]} · ${f[3]}`),
                words.length ? h("small", null, ...lit(f[4], words)) : null,
              ),
            )
          : [
              h("p", null, "No chats match. Try “authentcation” or “invoice”."),
            ]),
      );
    };
    fill();
    return box(
      "Search tabs and chats",
      "search",
      h("input", {
        type: "search",
        value: pop.words,
        placeholder: "Search tabs and chats",
        "aria-label": "Search the demo's chats",
        autocomplete: "off",
        spellcheck: "false",
        "data-key": "search",
        oninput: (e) => {
          pop.words = e.target.value;
          fill();
        },
      }),
      hits,
      h("div", { class: "btns" }, button("Close", close)),
    );
  }

  const focusIn = (selector) =>
    root.querySelector(selector)?.focus({ preventScroll: true });

  /** Draws everything again, keeping the focus, the caret, the scroll and the moving bars. */
  function draw() {
    const had = root.contains(document.activeElement)
      ? document.activeElement
      : null;
    const key = focus || had?.dataset.key;
    const caret =
      !focus && had?.selectionStart !== undefined
        ? [had.selectionStart, had.selectionEnd]
        : null;
    const scrolls = [...root.querySelectorAll("[data-scroll]")].map((el) => [
      el.dataset.scroll,
      el.scrollTop,
    ]);
    const widths = [...root.querySelectorAll(".track i")].map(
      (el) => el.style.width,
    );
    focus = "";

    root.replaceChildren(
      h(
        "div",
        { class: "views", role: "group", "aria-label": "Part of the window" },
        [
          ["tabs", "Tabs"],
          ["chat", "Chat"],
          ["panel", "Usage"],
        ].map(([id, label]) =>
          h(
            "button",
            {
              type: "button",
              "aria-pressed": String(view === id),
              "data-key": `view-${id}`,
              onclick: () => ((view = id), draw()),
            },
            label,
          ),
        ),
      ),
      h(
        "div",
        {
          class: `body${s.split?.includes(s.active) ? " no-panel" : ""}`,
          "data-view": view,
        },
        sidebar(),
        main(),
        panel(),
      ),
      ...[
        popup(),
        dead ? h("div", { class: "dead", role: "status" }, dead) : null,
      ].filter(Boolean),
    );

    for (const log of root.querySelectorAll(".log"))
      log.scrollTop = log.scrollHeight;
    for (const [name, at] of scrolls)
      root.querySelector(`[data-scroll="${name}"]`).scrollTop = at;
    [...root.querySelectorAll(".track i")].forEach((el, i) => {
      const now = el.style.width;
      if (widths[i] === undefined || widths[i] === now) return;
      el.style.width = widths[i];
      void el.offsetWidth;
      el.style.width = now;
    });
    if (key) {
      const el = root.querySelector(`[data-key="${CSS.escape(key)}"]`);
      el?.focus({ preventScroll: true });
      if (el && caret && caret[0] !== null) el.setSelectionRange(...caret);
    }
    // A popup that opened from a click in the window takes the focus that click had.
    if (had && pop && !root.contains(document.activeElement))
      focusIn(".pop textarea, .pop input, .pop button");
    save();
  }

  /** What a step shows when it scrolls into view. Never takes the focus. */
  const SCENES = {
    start: () => (view = "chat"),
    limit,
    message,
    task,
    search: () => search("authentcation"),
    services: () => (view = "tabs"),
    crash: () => (view = "tabs"),
  };
  function scene(name) {
    if (dead || root.contains(document.activeElement)) return;
    pop = null;
    if (name !== "limit") used = structuredClone(USED);
    SCENES[name]?.();
    draw();
  }

  root.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && pop && pop.kind !== "message") {
      pop = null;
      draw();
    }
  });

  draw();
  return {
    scene,
    run: (name, words) =>
      ({ limit, message, task, kill, crash, search: () => search(words) })[
        name
      ](),
  };
})();
