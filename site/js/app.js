/* The demo window. It follows what the guide says the app does; change both together. */
const demo = (() => {
  const root = document.getElementById("app");
  const ACCOUNTS = {
    Work: COLOURS.blue,
    Personal: COLOURS.green,
    Spare: COLOURS.purple,
  };
  const FIRST = {
    limit: "use up the limit",
    message: "message the api chat",
    task: "start the task",
    search: "find authentcation",
    services: "kill the dev server",
    crash: "crash it",
  };
  const tell = (text) => emit("tell", text);
  const USED = { Work: [64, 31], Personal: [12, 8], Spare: [0, 3] };
  const WARN = 90;
  const KEY = "cerberus-demo";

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

  /** Each chat's checklist as it is first seen: a text, whether it is ticked, and its label if it has one. */
  const LISTS = {
    planner: [
      ["Write the tax line up as TASK-012", true],
      ["Try a cart with no tax", false, "to test"],
      ["Ask who rounds the old invoices", false, "question"],
    ],
    coder: [["Run the tests once more after the review", false, "to test"]],
    api: [
      ["Find out why sign-ins fail", true, "bug"],
      ["Set the test server's clock", false],
    ],
  };
  const SHOWS = [
    ["all", "All"],
    ["todo", "To do"],
    ["done", "Done"],
  ];
  /** Whether a filter and a label let an item show. */
  const shows = ([, done, own], show, label) =>
    (show === "all" || done === (show === "done")) && (!label || own === label);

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
  let drawnPop = null;
  let opener = {};
  // A phone sees the whole window until something is tapped.
  let view = "all";
  /** The feature last pointed at or run, whose part of the window a phone shows. */
  let look = "";
  let leaving = false;
  let dead = "";
  // True while the page lies in pieces: what they fly back to must not change meanwhile.
  let broken = false;
  let focus = "";
  let waiting = false;
  // True while the prompt under the window runs a step: it keeps the focus it has.
  let outside = false;
  const done = new Set();
  // Each tab's newest reply, so an older one still being written stops.
  const turns = new Map();
  const services = [
    { name: "dev server", up: "localhost:5173", state: "up", exits: [] },
    { name: "tunnel", up: "cloudflared, port 5173", state: "up", exits: [] },
  ];

  const tab = (id) => s.tabs.find((t) => t.id === id);
  const active = () => tab(s.active);
  const listOf = (t) => (t.list ??= structuredClone(LISTS[t.id] ?? []));
  const ticked = (list) => list.filter(([, done]) => done).length;
  const top = (t) => (t?.parent ? tab(t.parent) : t);

  /* ---------- kept for this browser tab, so a reload brings the tabs back ---------- */

  const kept = store.get(KEY);
  const back = Boolean(kept?.tabs?.length);
  let acted = back;
  if (back) {
    s = kept;
    sleep();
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

  /** Adds the lines one by one, then runs done. A restart, a newer reply or the tab's end stops it. */
  function reply(t, lines, done) {
    t.state = "busy";
    const turn = {};
    turns.set(t.id, turn);
    draw();
    let i = 0;
    const next = () => {
      if (t.state !== "busy" || turns.get(t.id) !== turn) return;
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
    // A press on the prompt under the window was already counted there.
    if (!outside) emit("enter");
    t.chat = [...t.chat, ["u", text]];
    if (t.stage === "typed") {
      t.stage = "working";
      tell("The coder is on it.");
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
        () => {
          t.stage = "Handoff ready";
          tell("Done, and it wrote a handoff. Back to the planner with it?");
        },
      );
    }
    if (/handoff is ready/.test(text))
      return reply(t, [
        ["b", "Read the handoff and the diff."],
        ["t", "It matches the task. Ready for your review."],
      ]);
    if (/^continue$/i.test(text)) {
      tell("Same chat, other account.");
      return reply(t, [
        ["b", `Picked the chat up on ${t.account}.`],
        ["t", "Carrying on with the task that hit the limit."],
      ]);
    }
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
    waiting = true;
    tell("Filling up…");
    draw();
    later(1100, () => {
      waiting = false;
      if (used[t.account][0] < 100 || pop) return;
      const free = Object.keys(ACCOUNTS)
        .filter((a) => a !== t.account && used[a][0] < WARN)
        .sort((a, b) => used[a][0] - used[b][0]);
      pop = { kind: "limit", from: t.account, until: clock(2.2), free };
      tell(`${t.account} ran out. Where should the planner go?`);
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
    tell("Moved. It typed continue, and stopped there.");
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
    tell("Held at the gate. Read it before you let it through.");
    draw();
  }

  function approve() {
    const { from, to, text, edited, handoff } = pop;
    pop = null;
    if (edited) emit("found", "purple");
    tell(edited ? "Let through, in your words." : "Let through, by you.");
    if (handoff) {
      to.chat = [
        ...to.chat,
        [
          "m",
          `Message from @${from.account.toLowerCase()}-coder\n${text}`,
          ACCOUNTS[from.account],
        ],
      ];
      return reply(to, [
        ["b", "Read the handoff and the diff."],
        ["t", "It matches the task. Ready for your review."],
      ]);
    }
    to.chat = [
      ...to.chat,
      [
        "m",
        `Message from @${from.account.toLowerCase()}-${from.name}\n${text}`,
        ACCOUNTS[from.account],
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
    tell("Turned away. The sender was told, and is being an adult about it.");
    draw();
  }

  function task() {
    const t = planner();
    view = "chat";
    pop = { kind: "task", account: t.account, tree: true };
    tell("Pick an account. A new worktree keeps it off your branch.");
    draw();
  }

  function startTask() {
    const id = "TASK-013";
    s.tabs = s.tabs.filter((t) => t.id !== "coder-2");
    turns.delete("coder-2");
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
    tell("The prompt is typed. It can wait. You can't be rushed.");
    draw();
  }

  function sendBack(t) {
    const p = tab(t.parent);
    if (p.state === "asleep") p.state = "idle";
    t.stage = "handoff sent";
    s.split = [p.id, t.id];
    s.active = p.id;
    const line = `${t.task} handoff is ready: plans/completed/${t.task.toLowerCase()}.md`;
    tell("The planner gets the last word. You get the last Enter.");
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
    if (words === "authentcation") tell("A letter short. Found it anyway.");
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
    tell("Opened on the account it was written on.");
    show(id);
  }

  function kill() {
    const v = services[0];
    view = "tabs";
    pop = null;
    if (v.state !== "up") {
      tell(
        v.state === "crashed"
          ? "It's already down. Let it rest."
          : "It's still getting up.",
      );
      return draw();
    }
    const now = Date.now();
    v.exits = [...v.exits.filter((t) => now - t < 120e3), now];
    if (v.exits.length >= 5) {
      v.state = "crashed";
      emit("found", "green");
      tell("Five times in two minutes. It has made its point.");
      return draw();
    }
    v.state = "wait";
    v.left = 2 ** (v.exits.length - 1);
    tell(
      [
        "Down. Give it a second.",
        "Again? Two seconds this time.",
        "Four seconds. It's pacing itself.",
        "Eight. You could stop now.",
      ][v.exits.length - 1],
    );
    draw();
    const tick = () => {
      if (v.state !== "wait") return;
      v.left--;
      if (v.left <= 0) {
        v.state = "up";
        tell("And it's back. Nobody had to ask.");
      } else setTimeout(tick, 1000);
      draw();
    };
    setTimeout(tick, 1000);
  }

  function restart() {
    services[0].exits = [];
    services[0].state = "up";
    tell("Up again. Be nice.");
    draw();
  }

  function crash(line = "Well.", how) {
    pop = null;
    tell(line);
    // The page breaks and comes back as it was, so the window says that it closed only then.
    broken = true;
    rubble.fall(() => {
      broken = false;
      setTimeout(draw, still.matches ? 0 : 200);
      setTimeout(() => {
        dead = "Starting Cerberus…";
        sleep();
        draw();
      }, 1100);
      setTimeout(() => {
        dead = "";
        view = "tabs";
        tell("Everything is back, and nothing has started.");
        draw();
      }, 2100);
    }, how);
    dead = "Cerberus closed unexpectedly.";
  }

  function addCheck(t, field) {
    const text = field.value.trim();
    if (!text) return;
    listOf(t).push([text, false, pop.label]);
    if (pop.show === "done") pop.show = "all";
    pop.draft = "";
    focus = "check-add";
    draw();
    root.querySelector(".checks ul").scrollTop = 1e4;
  }

  /** What the list shows, and the labels in use, as in the app; each number is what that press would show. */
  function filters(list) {
    const show = pop.show ?? "all";
    const labels = [...new Set(list.map((item) => item[2]).filter(Boolean))];
    const choice = (name, key, on, count, pick) =>
      h(
        "button",
        {
          type: "button",
          class: "choice",
          "aria-pressed": String(on),
          "data-key": key,
          onclick: () => {
            pick();
            draw();
          },
        },
        `${name} ${count}`,
      );
    const count = (s, l) => list.filter((item) => shows(item, s, l)).length;
    const line = (name, cls, ...choices) =>
      h(
        "div",
        { class: "by", role: "group", "aria-label": name },
        h("span", { "aria-hidden": "true" }, name),
        h("div", { class: cls }, ...choices),
      );
    return [
      line(
        "Show",
        "parts",
        ...SHOWS.map(([id, name]) =>
          choice(
            name,
            `show-${id}`,
            show === id,
            count(id, pop.label),
            () => (pop.show = id),
          ),
        ),
      ),
      labels.length
        ? line(
            "Label",
            "pills",
            ...labels.map((label) =>
              choice(
                label,
                `label-${label}`,
                pop.label === label,
                count(show, label),
                () => (pop.label = pop.label === label ? undefined : label),
              ),
            ),
          )
        : null,
    ];
  }

  /* ---------- drawing ---------- */

  const glyph = (account) => {
    const box = h("span", { class: "glyph", c: ACCOUNTS[account] });
    box.innerHTML =
      '<svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 5.5 8.5 10 4 14.5M11 15h5"/></svg>';
    return box;
  };
  const dot = (account) => h("span", { class: "dot", c: ACCOUNTS[account] });
  const button = (label, onclick, cls, key) =>
    h(
      "button",
      {
        type: "button",
        class: cls,
        onclick,
        "data-key": key ?? `button-${label}`,
      },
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
        { class: "services", "data-spot": "services" },
        h("h3", null, "Services"),
        services.map((v, i) =>
          h(
            "div",
            { class: v.small ? "service small" : "service" },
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
              // As in the app, a small one still says when something is wrong.
              v.small && v.state === "up"
                ? null
                : h(
                    "small",
                    null,
                    {
                      up: v.up,
                      wait: `starting again in ${v.left} s`,
                      crashed: "crashed",
                    }[v.state],
                  ),
            ),
            h(
              "button",
              {
                type: "button",
                class: "shrink",
                "aria-label": `${v.small ? "Expand" : "Minimize"} ${v.name}`,
                "aria-expanded": String(!v.small),
                "data-key": `shrink-${i}`,
                onclick: () => {
                  v.small = !v.small;
                  draw();
                },
              },
              "\u203a",
            ),
            v.state === "crashed"
              ? button("Restart", restart, "mini", "restart")
              : null,
          ),
        ),
      ),
    );
  }

  const unsplit = () => {
    s.split = null;
    draw();
  };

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
      { class: `pane${t.id === s.active ? " shown" : ""}` },
      inSplit
        ? h(
            "div",
            { class: "who" },
            dot(t.account),
            h("span", null, `${t.project} / ${t.name}`),
            // For a phone, where the window's own button is out of the picture.
            t.id === s.active
              ? button("Close split", unsplit, "mini", "unsplit-here")
              : null,
          )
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
          "data-key": `log-${t.id}`,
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
    return h(
      "div",
      { class: "main" },
      h(
        "div",
        { class: "top" },
        h("span", null, `${t.project} / `, h("b", null, t.name)),
        split
          ? button("Close split", unsplit, "mini", "unsplit")
          : h("span", { class: "pill" }, dot(t.account), t.account),
      ),
      h(
        "div",
        { class: `panes${split ? " split" : ""}` },
        split ? split.map((o) => pane(o, true)) : pane(t, false),
      ),
    );
  }

  function meter(label, value, c) {
    const bar = h("i", { c });
    bar.style.width = `${value}%`;
    return h(
      "div",
      { class: "meter" },
      h("span", null, label),
      h("span", { class: "track" }, bar),
      h("span", null, `${value}%`),
    );
  }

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
        h(
          "button",
          {
            type: "button",
            class: "row",
            "data-key": "checklist",
            onclick: () => {
              pop = { kind: "checklist", tab: t.id };
              draw();
            },
          },
          h("em", null, "Checklist"),
          h(
            "span",
            null,
            listOf(t).length
              ? `${ticked(listOf(t))} of ${listOf(t).length}`
              : "Empty",
          ),
        ),
        p.id === "planner"
          ? button("Start a task…", () => begin("task"), "mini", "task")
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
        { class: "card", "data-spot": "limit" },
        h("h3", null, "Usage"),
        Object.keys(ACCOUNTS).map((a) =>
          h(
            "div",
            { class: "usage" },
            h("div", { class: "name" }, dot(a), a),
            meter(
              "5h",
              used[a][0],
              used[a][0] >= 100 ? "var(--bad)" : ACCOUNTS[a],
            ),
            meter("7d", used[a][1], ACCOUNTS[a]),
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
        approve,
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
          h("input", {
            type: "radio",
            name,
            checked: on,
            onchange: pick,
            "data-key": `radio-${label}`,
          }),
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
          Object.keys(ACCOUNTS).map((a) =>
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
    if (pop.kind === "checklist") {
      const t = tab(pop.tab);
      const list = listOf(t);
      const shown = list.filter((item) =>
        shows(item, pop.show ?? "all", pop.label),
      );
      const field = h("input", {
        type: "text",
        placeholder: "Add an item",
        "aria-label": "Add an item",
        autocomplete: "off",
        maxlength: 80,
        value: pop.draft ?? "",
        "data-key": "check-add",
        oninput: () => (pop.draft = field.value),
        onkeydown: (e) => {
          if (e.key !== "Enter" || e.isComposing) return;
          e.preventDefault();
          addCheck(t, field);
        },
      });
      return box(
        "Checklist",
        "checks",
        h(
          "div",
          { class: "title-line" },
          h("h3", null, "Checklist"),
          h(
            "button",
            { type: "button", "aria-label": "Close", onclick: close },
            "\u00d7",
          ),
        ),
        ...(list.length ? filters(list) : []),
        shown.length
          ? h(
              "ul",
              { "data-scroll": "checks" },
              shown.map((item, i) =>
                h(
                  "li",
                  null,
                  h(
                    "label",
                    { class: item[1] ? "done" : undefined },
                    h("input", {
                      type: "checkbox",
                      checked: item[1],
                      "data-key": `check-${list.indexOf(item)}`,
                      onchange: () => {
                        item[1] = !item[1];
                        // One that leaves the filter hands the focus to its neighbour.
                        if (!shows(item, pop.show ?? "all", pop.label)) {
                          const next = shown[i + 1] ?? shown[i - 1];
                          focus = next
                            ? `check-${list.indexOf(next)}`
                            : "check-add";
                        }
                        draw();
                      },
                    }),
                    h(
                      "span",
                      null,
                      h("span", { class: "words" }, item[0]),
                      item[2] ? " " : null,
                      item[2] ? h("i", null, item[2]) : null,
                    ),
                  ),
                ),
              ),
            )
          : h("p", null, list.length ? "None to show." : "Nothing here yet."),
        h(
          "div",
          { class: "add" },
          field,
          button("Add", () => addCheck(t, field), "mini"),
        ),
        h("p", null, "In the app, Claude can see and change this list too."),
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

  /** After a popup: what opened it, or the chat on screen. Never a text box, which opens a phone's keyboard. */
  function focusBack() {
    const from = opener.tab === s.active && opener.key;
    const places = [
      from && !from.startsWith("prompt-") && `[data-key="${from}"]`,
      `[data-key="log-${s.active}"]`,
      ".views [aria-pressed=true]",
      `[data-key="tab-${s.active}"]`,
    ];
    for (const place of places.filter(Boolean)) {
      focusIn(place);
      if (root.contains(document.activeElement)) return;
    }
  }

  /* ---------- a phone sees the whole window small, and close up where something is tapped ---------- */

  const parts = h("div", {
    class: "views",
    role: "group",
    "aria-label": "Part of the window",
  });
  const win = h("div", { class: "win" });
  const cam = h("div", { class: "cam" }, win);
  root.append(parts, cam);
  const SIDES = { left: 208, right: 236 };
  const SPOTS = {
    limit: '[data-spot="limit"]',
    task: '[data-key="task"]',
    services: '[data-spot="services"]',
  };
  let scale = 1;

  /** An element's place in the window, whatever the window's scale is at the moment. */
  function placeOf(el) {
    let x = 0;
    let y = 0;
    for (let at = el; at && at !== win; at = at.offsetParent) {
      x += at.offsetLeft;
      y += at.offsetTop - (at === el ? el.parentElement.scrollTop : 0);
    }
    return { x, y, w: el.offsetWidth, h: el.offsetHeight };
  }

  /** Moves the window under the camera: all of it, or one part at its real size. */
  function frame(cut) {
    const small = root.clientWidth <= 700;
    root.classList.toggle("small", small);
    scale = 1;
    if (!small) return win.removeAttribute("style");
    const width = cam.clientWidth;
    const height = cam.clientHeight;
    // Two chats side by side get the panel's width too, and the panel stays beside them.
    const both = win.querySelector(".no-panel") ? SIDES.right : 0;
    const whole = SIDES.left + width + both + SIDES.right;
    const tall = Math.max(height, (height * whole) / width);
    win.style.width = `${whole}px`;
    win.style.height = `${tall}px`;
    cam.style.setProperty("--cam", `${height}px`);
    const box = win.querySelector(".pop");
    const spot = SPOTS[look] && win.querySelector(SPOTS[look]);
    let to = { x: 0, y: 0 };
    if (box) {
      const at = placeOf(box);
      to = { x: at.x + at.w / 2 - width / 2, y: at.y + at.h / 2 - height / 2 };
    } else if (view === "all") scale = width / whole;
    else if (view === "chat") {
      const at = placeOf(
        win.querySelector(".pane.shown") ?? win.querySelector(".main"),
      );
      to = { x: at.x + at.w / 2 - width / 2, y: tall };
    } else {
      const side = win.querySelector(view === "panel" ? ".panel" : ".sidebar");
      const at = spot && side.contains(spot) ? placeOf(spot) : null;
      to = {
        x: view === "panel" ? whole : 0,
        y: at ? at.y + at.h / 2 - height / 2 : 0,
      };
    }
    const keep = (at, most) => Math.round(Math.max(0, Math.min(most, at)));
    const x = scale < 1 ? 0 : keep(to.x, whole - width);
    const y = scale < 1 ? 0 : keep(to.y, tall - height);
    win.style.transition = cut ? "none" : "";
    win.style.transform = `translate(${-x}px, ${-y}px) scale(${scale})`;
  }
  const sizes = new ResizeObserver(() => frame(true));
  sizes.observe(cam);
  // On a wide page the camera has no box of its own, so only the window shows that it got narrow.
  sizes.observe(root);

  // From far away a tap goes closer, since nobody can hit a button that small.
  cam.addEventListener(
    "click",
    (e) => {
      if (scale === 1 || !e.detail) return;
      e.preventDefault();
      e.stopPropagation();
      look = "";
      view = e.target.closest(".sidebar")
        ? "tabs"
        : e.target.closest(".panel")
          ? "panel"
          : "chat";
      draw();
    },
    true,
  );
  // The focus must never be somewhere the camera isn't.
  let tabbed = false;
  addEventListener("keydown", (e) => (tabbed = e.key === "Tab"), true);
  cam.addEventListener("focusin", (e) => {
    if (!tabbed || !root.classList.contains("small") || pop) return;
    const part = e.target.closest(".sidebar")
      ? "tabs"
      : e.target.closest(".panel")
        ? "panel"
        : "chat";
    if (part === view) return;
    view = part;
    look = "";
    drawParts();
    frame();
  });

  function drawParts() {
    parts.replaceChildren(
      ...[
        ["all", "All of it"],
        ["tabs", "Tabs"],
        ["chat", "Chat"],
        ["panel", "Panel"],
      ].map(([id, label]) =>
        h(
          "button",
          {
            type: "button",
            "aria-pressed": String(view === id),
            "data-key": `view-${id}`,
            onclick: () => ((view = id), (look = ""), draw()),
          },
          label,
        ),
      ),
    );
  }

  /** Draws everything again, keeping the focus, the caret, the scroll and the moving bars. */
  function draw() {
    if (broken) return;
    if (outside) focus = "";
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

    drawParts();
    win.replaceChildren(
      ...[
        h(
          "div",
          { class: `body${s.split?.includes(s.active) ? " no-panel" : ""}` },
          sidebar(),
          main(),
          panel(),
        ),
        popup(),
      ].filter(Boolean),
    );
    root.querySelector(".dead")?.remove();
    if (dead) root.append(h("div", { class: "dead", role: "status" }, dead));

    for (const log of root.querySelectorAll(".log"))
      log.scrollTop = log.scrollHeight;
    for (const [name, at] of scrolls) {
      const el = root.querySelector(`[data-scroll="${name}"]`);
      if (el) el.scrollTop = at;
    }
    frame();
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
    // A popup that opened from a click in the window takes the focus, but never from someone typing.
    const opened = pop !== drawnPop && !had?.matches("textarea");
    if (pop && !drawnPop) opener = { key: had?.dataset.key, tab: s.active };
    drawnPop = pop;
    if (had && pop && (opened || !root.contains(document.activeElement)))
      focusIn(".pop textarea, .pop input, .pop button");
    if (had && !pop && !root.contains(document.activeElement)) focusBack();
    // Nothing is kept until something was done, so nobody is welcomed back to a page they only looked at.
    if (acted) store.set(KEY, s);
    acted = true;
    emit("drawn");
  }

  const ACTIONS = {
    limit,
    message,
    task,
    search: (words = "authentcation") => search(words),
    services: kill,
    crash,
  };
  function begin(name, words, how) {
    if (dead || leaving) return false;
    // The page breaks into pieces of the size they are on screen, so the camera goes close first.
    if (name === "crash" && scale < 1) {
      view = "tabs";
      leaving = true;
      draw();
      later(520, () => {
        leaving = false;
        begin(name, words, how);
      });
      return true;
    }
    done.add(name);
    look = name;
    delete root.dataset.spot;
    emit("feature", name);
    ACTIONS[name](words, how);
    return true;
  }

  /** Points at the part of the window a feature lives in, before it runs. */
  function aim(name) {
    if (dead) return;
    pop = null;
    s.split = null;
    waiting = false;
    if (name === "crash") rubble.warmUp();
    look = name;
    root.dataset.spot = name;
    view = { limit: "panel", task: "panel", message: "chat" }[name] ?? "tabs";
    if (["limit", "message", "task"].includes(name)) planner();
    draw();
  }

  /** The tab on screen that has a line typed and not sent. */
  const typed = () =>
    [active(), ...(s.split ?? []).map(tab)].find(
      (t) => t?.draft.trim() && t.state === "idle",
    );

  /** The command to suggest now: the next step of what is on screen, else the next feature. */
  function next(wanted) {
    if (dead || leaving) return "";
    if (wanted) return FIRST[wanted];
    if (waiting || s.tabs.some((t) => t.state === "busy")) return "";
    if (pop?.kind === "limit") return `move it to ${pop.free[0]}`;
    if (pop?.kind === "message") return "approve";
    if (pop?.kind === "task") return "open it";
    if (pop?.kind === "search") return "open the first hit";
    if (typed()) return typed().draft === "continue" ? "continue" : "send it";
    if (active()?.stage === "Handoff ready") return "send the handoff";
    if (services[0].state === "wait") return "";
    if (services[0].state === "crashed") return "restart the dev server";
    if (!s.active) return "open the planner";
    const left = Object.keys(FIRST).find((name) => !done.has(name));
    if (left === "crash") rubble.warmUp();
    return left ? FIRST[left] : null;
  }

  /** Whether a suggested line starts something new, so the last feature is over. */
  const startsNew = (line) =>
    line === null ||
    line === "open the planner" ||
    Object.values(FIRST).includes(line);

  /** Runs a step someone typed or accepted. False when there is nothing it applies to. */
  function step(verb, word = "") {
    if (dead) return false;
    const act = {
      move: () => {
        const to = Object.keys(ACCOUNTS).find(
          (a) => a.toLowerCase() === word.toLowerCase(),
        );
        return pop?.kind === "limit" && pop.free.includes(to) && move(to);
      },
      approve: () => pop?.kind === "message" && approve(),
      reject: () => pop?.kind === "message" && reject(),
      close: () => pop && ((pop = null), draw()),
      openit: () =>
        pop?.kind === "task"
          ? startTask()
          : pop?.kind === "search" &&
            root.querySelector(".hit") &&
            root.querySelector(".hit").click(),
      send: () => Boolean(typed()) && send(typed()),
      handoff: () => active()?.stage === "Handoff ready" && sendBack(active()),
      restart: () => services[0].state === "crashed" && restart(),
      open: () => {
        const hit = s.tabs.find((t) =>
          `${t.project} ${t.name}`.toLowerCase().includes(word.toLowerCase()),
        );
        if (!hit) return false;
        pop = null;
        s.split = null;
        tell(
          hit.state === "asleep" ? "Picked up where it was." : "There it is.",
        );
        show(hit.id);
      },
    }[verb];
    outside = true;
    const ran = act();
    outside = false;
    return ran !== false && ran !== null;
  }

  root.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && pop && pop.kind !== "message") {
      pop = null;
      draw();
    }
  });

  draw();
  return {
    begin,
    aim,
    next,
    startsNew,
    step,
    back,
    projects: () => [...new Set(s.tabs.map((t) => t.project))],
    needsYou: () => Boolean(pop && pop.kind !== "search"),
  };
})();
