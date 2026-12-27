/* The prompt under the window. It types the next step; only a press of Enter runs it. */
/* global demo, heads, rubble */
const deck = (() => {
  const RELEASE = "https://github.com/Amritesh-878/Cerberus/releases/latest";
  const form = document.getElementById("deck");
  const input = document.getElementById("line");
  const ghost = document.getElementById("ghost");
  const answer = document.getElementById("answer");
  const enter = document.getElementById("enter");
  const app = document.getElementById("app");
  const keys = [...form.querySelectorAll("[data-feature]")];
  const about = [...document.querySelectorAll("[data-about]")];

  let mine = false;
  let offered = null;
  let wanted = null;
  let typing = 0;
  let toured = false;
  let empties = 0;
  let presses = store.get("cerberus-enters") ?? 0;

  /* ---------- the tally ---------- */

  function tally() {
    for (const el of document.querySelectorAll("[data-tally]"))
      el.textContent = presses;
  }
  on("enter", () => {
    presses++;
    store.set("cerberus-enters", presses);
    tally();
  });

  /* ---------- the display ---------- */

  function put(text) {
    input.value = text;
    ghost.textContent = text;
    form.classList.toggle("ready", text.trim() !== "");
  }

  function type(text) {
    clearInterval(typing);
    mine = false;
    // With the cursor in the box the line comes whole and selected, so typing replaces it.
    if (document.activeElement === input) {
      put(text);
      return input.select();
    }
    if (still.matches || !text) return put(text);
    let i = 0;
    put("");
    typing = setInterval(() => {
      put(text.slice(0, ++i));
      if (i >= text.length) clearInterval(typing);
    }, 26);
  }

  /** Offers the next step, unless someone is typing their own line. */
  function offer(force = false) {
    const line = demo.next(wanted);
    // A key stays lit only while its own feature runs; the text about it stays to be read.
    if (!wanted && demo.startsNew(line)) press(null);
    const busy = input.value || document.activeElement === input;
    if (mine && busy && !force) return;
    const text = line ?? "download";
    if (text === offered && !force) return;
    if (text === "download" && !toured) {
      toured = true;
      say(`That was the tour. Enter presses: ${presses}, all yours.`);
    }
    offered = text;
    type(text);
  }

  const say = (text) => (answer.textContent = text);
  on("tell", say);

  function press(name) {
    for (const k of keys)
      k.setAttribute("aria-pressed", String(k.dataset.feature === name));
  }
  function light(name) {
    press(name);
    for (const el of about) el.hidden = el.dataset.about !== name;
  }
  on("feature", (name) => {
    wanted = null;
    light(name);
  });
  on("drawn", () => {
    offer();
    const pop = app.querySelector(".pop");
    if (pop) heads.lookAt(pop);
  });

  const HINTS = {
    limit: "It typed that. You press Enter.",
    message: "The chats have something to discuss.",
    task: "There's a task file waiting. It's a good one.",
    search: "Yes, it's spelled wrong. On purpose.",
    services: "It has done nothing to deserve this.",
    crash: "Nothing here is saved by you. That's the point.",
  };
  for (const k of keys)
    k.addEventListener("click", () => {
      const name = k.dataset.feature;
      sound.click();
      wanted = name;
      light(name);
      say(HINTS[name]);
      mine = false;
      offered = null;
      demo.aim(name);
      nudge();
    });

  function nudge() {
    enter.classList.remove("nudge");
    void enter.offsetWidth;
    enter.classList.add("nudge");
  }

  /* ---------- commands ---------- */

  const refuse = () => {
    emit("found", "yellow");
    return "Cerberus never reads that file, so there's nothing to show you.";
  };
  const visit = (url, text) => {
    window.open(url, "_blank", "noopener");
    return text;
  };

  /** Dresses the page in one of the app's eight account colours. */
  function paint(name) {
    if (!COLOURS[name])
      return `There are eight: ${Object.keys(COLOURS).join(", ")}.`;
    const c = COLOURS[name];
    const heads = [
      `color-mix(in srgb, ${c} 70%, #fff)`,
      c,
      `color-mix(in srgb, ${c} 80%, #000)`,
    ];
    const root = document.documentElement.style;
    root.setProperty("--accent", c);
    // Terracotta goes back to the icon's own three.
    heads.forEach((mix, i) =>
      name === "terracotta"
        ? root.removeProperty(`--h${i + 1}`)
        : root.setProperty(`--h${i + 1}`, mix),
    );
    return name === "silver"
      ? "Silver. Very serious."
      : `${name[0].toUpperCase()}${name.slice(1)}. It suits you.`;
  }

  /** Shortens the headline for a moment, as compacting shortens a chat. */
  let compact = 0;
  function squeeze() {
    const title = document.getElementById("title");
    title.dataset.full ??= title.textContent;
    title.textContent = "Accts. Enter.";
    clearTimeout(compact);
    compact = setTimeout(() => (title.textContent = title.dataset.full), 7000);
    return "Compacted the headline. The important parts are still there.";
  }

  /** Deletes the website, if it is asked the way a real shell wants it. Nothing is run, here or anywhere. */
  function remove({ input: line }) {
    // Phones turn two hyphens into a dash.
    const words = line.replace(/[\u2013\u2014]/g, "--").split(/\s+/);
    const sudo = words[0] === "sudo";
    const rest = words.slice(sudo ? 2 : 1);
    const flags = rest.filter((word) => word.startsWith("-"));
    const has = (letter, name) =>
      flags.some((f) => f === name || new RegExp(`^-\\w*${letter}`).test(f));
    if (rest.filter((word) => !word.startsWith("-")).join(" ") !== "/")
      return "Removed nothing, very quickly.";
    if (!has("r", "--recursive"))
      return "rm: cannot remove '/': Is a directory. That takes an -r.";
    if (!sudo)
      return "rm: cannot remove '/': Permission denied. Someone with sudo could.";
    if (!has("f", "--force"))
      return "rm: remove every file, with a question for each? There is an -f for that.";
    if (!flags.includes("--no-preserve-root"))
      return "rm: it is dangerous to operate recursively on '/'. Use --no-preserve-root to override this failsafe.";
    // Time to read the line, and longer if the window is only just starting again.
    if (!wiping) wiping = setTimeout(wipe, 900);
    rubble.warmUp();
    return WIPED;
  }
  const WIPED = "Removed '/'. That was load-bearing.";
  let wiping = 0;
  function wipe() {
    if (!demo.begin("crash", WIPED, "hole")) wiping = setTimeout(wipe, 900);
  }
  // Any crash that starts while the command waits has done its job, so it never crashes the page twice.
  on("feature", (name) => {
    if (name !== "crash" || !wiping) return;
    clearTimeout(wiping);
    wiping = 0;
    emit("found", "blue");
  });

  const run = (name) => (words) => {
    demo.begin(name, words);
    return null;
  };
  const step = (verb, otherwise) => (m) =>
    demo.step(verb, m[1]) ? null : otherwise;

  const COMMANDS = [
    [/^(?:use up the |hit the )?limit$/, () => run("limit")()],
    [/^message\b/, () => run("message")()],
    [/^(?:start )?(?:the |a )?task\b/, () => run("task")()],
    [/^(?:find|search)$/, () => run("search")("")],
    [/^(?:find|search)\s+(.+)$/, (m) => run("search")(m[1])],
    [/^kill\b/, () => run("services")()],
    [/^(?:crash|reboot)(?: it)?$/, () => run("crash")()],
    [
      /^move(?: it)?(?: to)?\s*(\w*)$/,
      step("move", "Nothing has hit a limit yet. Try limit."),
    ],
    [
      /^approve\b/,
      step("approve", "Nothing is waiting for you. Enjoy the quiet."),
    ],
    [/^reject\b/, step("reject", "Nothing to reject. Save it for later.")],
    [/^(?:not now|close|cancel)$/, step("close", "Nothing is open.")],
    [/^open (?:it|the first hit)$/, step("openit", "Nothing to open here.")],
    [
      /^(?:send(?: it)?|continue)$/,
      step("send", "No line is waiting to be sent in the window."),
    ],
    [/^send (?:the )?handoff$/, step("handoff", "No handoff is ready yet.")],
    [
      /^restart\b/,
      step("restart", "The dev server is fine. It's nervous, but it's fine."),
    ],
    [
      /^(?:cerberus )?open\s+(?:the )?(.+)$/,
      (m) =>
        demo.step("open", m[1])
          ? null
          : `No match. There is ${demo.projects().join(", ")}.`,
    ],
    [/^cerberus\b/, () => "You're looking at it."],
    [
      /^(help|\?)$/,
      () =>
        "limit, message, task, find, kill, crash, colour rose, sound on, found, guide, download. Others exist. They won't introduce themselves.",
    ],
    [/^(found|finds|hints)$/, () => (finds.open(), "Eight things to find.")],
    [/^colou?rs?\s*(\w*)$/, (m) => paint(m[1])],
    [
      /^(terracotta|blue|green|purple|yellow|rose|teal|silver)$/,
      (m) => paint(m[1]),
    ],
    [/^sound\s*(on|off)?$/, (m) => sound.set(m[1] !== "off")],
    [/^(?:sudo\s+)?rm(?:\s|$)/, remove],
    [
      /^sudo\b/,
      () => "You already hold the Enter key. There is no higher rank.",
    ],
    [/^whoami$/, () => "The one who presses Enter."],
    [/^(ls|dir)\b/, () => "api  blog  shop  .credentials.json (don't)"],
    [/^(cat|type|less|open|read)\b.*(credential|history)/, refuse],
    [/credentials|history\.jsonl/, refuse],
    [
      /^cat\b/,
      () => "You want a real terminal for that. We happen to know one.",
    ],
    [/^cd\b/, () => "You're already in the right place."],
    [/^pwd$/, () => "On a web page, talking to a prompt. No judgement."],
    [/^\/?compact$/, squeeze],
    [/^\/?clear$/, () => "Cleared. It was mostly jokes."],
    [
      /^\/?(exit|quit|logout)$/,
      () =>
        "In the app the tab becomes a shell, and Resume chat brings the chat back. Here you just stay.",
    ],
    [/^(vi|vim|nvim)$/, () => "You're in vim now. Good luck, everyone."],
    [/^:(q|wq|q!|x)$/, () => "You got out. Tell the others how."],
    [/^(emacs|nano)$/, () => "All three heads have an opinion. All differ."],
    [
      /^(claude|codex|agy)\b/,
      (m) =>
        `${m[1]} runs in the real one. This prompt has a script and no AI.`,
    ],
    [
      /^git push.*(-f|--force)/,
      () => "Three heads look at you, then at the branch, then at you.",
    ],
    [/^git\b/, () => "On branch main. Nothing to commit, nothing to explain."],
    [
      /^(npm|pnpm|yarn|bun)\b/,
      () => "This page has 0 dependencies. There is nothing to install.",
    ],
    [/^ping\b/, () => "pong. If that fails, again in 1 s, then 2, then 4."],
    [
      /^(yes|always allow|allow all)$/,
      () => "There is no “always allow”. Nice try, though.",
    ],
    [/^telemetry$/, () => "There is none, so nobody will know you asked."],
    [
      /^(hi|hello|hey)\b/,
      () => "Hello. Don't get attached, there's no AI in here.",
    ],
    [/^(thanks|thank you|please)\b/, () => "Manners. In a terminal. Lovely."],
    [
      /^(coffee|tea|make coffee)$/,
      () => "Not supported. A usage limit is a good time to go and make one.",
    ],
    [
      /^(joke|tell me a joke)$/,
      () => "A usage limit walks into a bar. It comes back in five hours.",
    ],
    [/^enter$/, () => "That's the word. The key is on the right."],
    [
      /^(heads|good dog|good boy|woof|bark|sit)$/,
      () => (heads.duckAll(), "They prefer “the security team”."),
    ],
    [
      /^(download|install)\b/,
      () => visit(RELEASE, "The release page is open. That one was all you."),
    ],
    [
      /^(guide|docs|man)\b/,
      () => visit("guide/index.html", "The guide is open in another tab."),
    ],
    [
      /^github$/,
      () =>
        visit(
          "https://github.com/Amritesh-878/Cerberus",
          "All of it is in there, in another tab.",
        ),
    ],
  ];

  const EMPTY = [
    "Nothing typed, nothing sent.",
    "Still nothing. The key works, though.",
    "You're only testing the key now.",
    "It's a good key. We get it.",
    "Fine. That counts as a find.",
  ];

  function submit() {
    clearInterval(typing);
    // A line still being typed for you runs whole, not cut short.
    const line = !mine && offered ? offered : input.value.trim();
    emit("enter");
    sound.thock();
    enter.classList.add("down");
    setTimeout(() => enter.classList.remove("down"), 110);
    if (!line) {
      if (demo.next() === "" && !mine)
        return say("One moment, it's working. Your Enter was noted.");
      say(EMPTY[Math.min(empties, EMPTY.length - 1)]);
      if (++empties === EMPTY.length) emit("found", "rose");
      return;
    }
    empties = 0;
    const typedHere = mine;
    mine = false;
    offered = null;
    put("");
    for (const [match, act] of COMMANDS) {
      const m = line.toLowerCase().match(match);
      if (!m) continue;
      const text = act(m);
      if (text) {
        say(text);
        // After a line of your own the prompt stays empty for the next one.
        if (!typedHere) return offer(true);
        mine = true;
        setTimeout(offer, 3000);
      } else offer();
      return;
    }
    mine = true;
    say(`“${line.slice(0, 40)}” isn't a command here. Try help, or sudo.`);
  }

  form.addEventListener("submit", (e) => {
    e.preventDefault();
    submit();
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.repeat || e.isComposing)) e.preventDefault();
  });
  input.addEventListener("input", () => {
    clearInterval(typing);
    mine = true;
    ghost.textContent = input.value;
    form.classList.toggle("ready", input.value.trim() !== "");
  });
  input.addEventListener("focus", () => {
    if (mine) return;
    type(offered ?? "");
    // Safari drops the selection when the click that focused the box ends.
    requestAnimationFrame(() => {
      // A fast Tab has moved on by then, and select() would pull the focus back.
      if (!mine && document.activeElement === input) input.select();
    });
  });
  input.addEventListener("blur", () => {
    if (mine && !input.value) offer(true);
  });

  let hold = 0;
  enter.addEventListener("pointerdown", () => {
    hold = setTimeout(() => say("You can let go. It counts either way."), 1800);
  });
  for (const end of ["pointerup", "pointerleave", "pointercancel"])
    enter.addEventListener(end, () => clearTimeout(hold));

  /* ---------- the sound of the keys, off until asked for ---------- */

  const sound = (() => {
    const button = document.getElementById("sound");
    let ctx = null;
    let isOn = false;
    function hit(tone, length) {
      if (!isOn || !ctx) return;
      const t = ctx.currentTime;
      const out = ctx.createGain();
      out.gain.setValueAtTime(0.22, t);
      out.gain.exponentialRampToValueAtTime(0.001, t + length);
      out.connect(ctx.destination);
      const body = ctx.createOscillator();
      body.frequency.setValueAtTime(tone, t);
      body.frequency.exponentialRampToValueAtTime(tone / 2, t + length);
      body.connect(out);
      body.start(t);
      body.stop(t + length);
      const noise = ctx.createBufferSource();
      const buffer = ctx.createBuffer(1, ctx.sampleRate * 0.02, ctx.sampleRate);
      const data = buffer.getChannelData(0);
      for (let i = 0; i < data.length; i++)
        data[i] = (Math.random() * 2 - 1) * (1 - i / data.length);
      noise.buffer = buffer;
      noise.connect(out);
      noise.start(t);
    }
    const api = {
      click: () => hit(320, 0.05),
      thock: () => hit(150, 0.11),
      set(value) {
        const Context = window.AudioContext ?? window.webkitAudioContext;
        if (value && !Context) return "This browser has no sound to give.";
        isOn = value;
        ctx ??= value ? new Context() : null;
        ctx?.resume();
        button.setAttribute("aria-pressed", String(isOn));
        button.textContent = isOn ? "Key sound on" : "Key sound off";
        api.thock();
        return isOn
          ? "Clicky. Your colleagues have been warned."
          : "Quiet again.";
      },
    };
    button.addEventListener("click", () => say(api.set(!isOn)));
    return api;
  })();

  /* ---------- eight things to find, one for each account colour ---------- */

  const finds = (() => {
    const ALL = {
      terracotta: "Three heads, one ledge. Poke them all.",
      blue: "Delete something important.",
      green: "Be unkind to the dev server until it gives up.",
      purple: "Put words in another chat's mouth.",
      yellow: "Try to read the one file nobody reads.",
      rose: "Press Enter with nothing to say. Keep going.",
      teal: "On the big keyboard, press the key that Cerberus blocks.",
      silver: "Do something, then leave or reload. See what's still here.",
    };
    const got = new Set(store.get("cerberus-finds") ?? []);
    const box = document.getElementById("finds");
    const buttons = [...document.querySelectorAll("[data-finds]")];
    function show() {
      for (const b of buttons) {
        b.replaceChildren(
          `Found ${got.size} of 8`,
          h(
            "span",
            { class: "eight", "aria-hidden": "true" },
            Object.entries(COLOURS).map(([name, c]) =>
              h("i", { c, class: got.has(name) ? "got" : undefined }),
            ),
          ),
        );
      }
      document
        .getElementById("finds-list")
        .replaceChildren(
          ...Object.entries(ALL).map(([name, hint]) =>
            h(
              "li",
              { c: COLOURS[name], class: got.has(name) ? "got" : undefined },
              hint,
              got.has(name) ? h("span", null, " Found") : null,
            ),
          ),
        );
      document.getElementById("finds-end").textContent =
        got.size === 8
          ? "All eight. There's no prize. The app was already free."
          : "They stay found until you close this tab.";
      document.documentElement.classList.toggle("all-found", got.size === 8);
    }
    on("found", (name) => {
      if (got.has(name)) return;
      got.add(name);
      store.set("cerberus-finds", [...got]);
      show();
      const b = buttons[0];
      b.classList.remove("new");
      void b.offsetWidth;
      b.classList.add("new");
    });
    const open = () => box.showModal();
    for (const b of buttons) b.addEventListener("click", open);
    box.addEventListener("click", (e) => {
      if (e.target === box) box.close();
    });
    show();
    return { open };
  })();

  /* ---------- start ---------- */

  // Until the first press, the key shows now and then that it can be pressed, while someone is there.
  let beckoning = 0;
  function beckon() {
    beckoning = 0;
    if (presses || presence.quiet()) return;
    if (!document.hidden) nudge();
    beckoning = setTimeout(beckon, 6000);
  }
  on("awake", () => (beckoning ||= setTimeout(beckon, 6000)));
  beckoning = setTimeout(beckon, 6000);

  tally();
  light("limit");
  offer();
  if (demo.back) {
    emit("found", "silver");
    say("Back already? Everything is where you left it.");
  }
  return { paint, sound, say };
})();
