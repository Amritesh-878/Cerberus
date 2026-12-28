/* The keyboard: lit keys are Cerberus's shortcuts, as the guide lists them. The rest talk back. */
/* global deck */
(() => {
  const board = document.getElementById("board");
  const combo = document.getElementById("combo");
  const title = document.getElementById("key-title");
  const text = document.getElementById("key-text");
  const extra = document.getElementById("key-extra");
  const mod = isMac ? "Cmd" : "Ctrl+Shift";

  // [widths in quarter units] per row; a plain name is one unit wide.
  const ROWS = [
    [
      "Esc:6",
      "F1",
      "F2",
      "F3",
      "F4",
      "F5",
      "F6",
      "F7",
      "F8",
      "F9",
      "F10",
      "F11",
      "F12",
      "Del:6",
    ],
    ["`", ..."1234567890", "-", "=", "Backspace:8"],
    ["Tab:6", ..."QWERTYUIOP", "[", "]", "\\:6"],
    ["Caps:7", ..."ASDFGHJKL", ";", "'", "Enter:9"],
    ["Shift:9", ..."ZXCVBNM", ",", ".", "/", "Shift:11"],
    isMac
      ? [
          "Ctrl:5",
          "Option:5",
          "Cmd:5",
          "Space:25",
          "Cmd:5",
          "Option:5",
          "Fn:5",
          "Ctrl:5",
        ]
      : [
          "Ctrl:5",
          "Win:5",
          "Alt:5",
          "Space:25",
          "Alt:5",
          "Fn:5",
          "Menu:5",
          "Ctrl:5",
        ],
  ];

  const LIT = {
    T: [
      `${mod}+T`,
      "New tab",
      isMac
        ? "Pick a project, an account and a program: Claude Code, Antigravity CLI, Codex CLI or a plain shell. With Shift, it brings back the tab you just closed."
        : "Pick a project, an account and a program: Claude Code, Antigravity CLI, Codex CLI or a plain shell. Type claude in the shell and it becomes a chat tab.",
      "terracotta",
    ],
    A: [
      isMac ? "Cmd+Shift+A" : `${mod}+A`,
      "Next chat waiting for you",
      "Each tab shows if its chat is working, waiting for you or out of usage. A desktop notification tells you when one in another tab needs an answer.",
      "blue",
    ],
    B: [
      isMac ? "Cmd+Shift+B" : `${mod}+B`,
      "The right panel",
      "How full the chat is, what each account has used, the files the chat wrote with their diffs, each repo's changes and its pull requests.",
      "green",
    ],
    F: [
      isMac ? "Cmd+Shift+F" : `${mod}+F`,
      "Find a tab or a chat",
      "One box for every open tab and every account's chats. Or paste a chat's id and it finds whichever account has it.",
      "yellow",
    ],
    E: [
      isMac ? "Cmd+Shift+E" : `${mod}+E`,
      "Fold the sidebar away",
      "For small screens, and for people who say they can only look at one thing at a time.",
      "purple",
    ],
    W: [
      `${mod}+W`,
      "Close the tab",
      `Closed the wrong one? ${isMac ? "Cmd+Shift+T" : "Ctrl+Shift+Z"} brings it back. Later on, search finds the chat, on the account it ran on.`,
      "rose",
    ],
    N: [
      isMac ? "Cmd+Shift+N" : `${mod}+N`,
      "New tab, with questions",
      "The same box as the new tab key, even when you've set a program to open at once.",
      "terracotta",
    ],
    Tab: [
      isMac ? "Cmd+Shift+] or Ctrl+Tab" : "Ctrl+Tab",
      "Next tab",
      "Or have two at once: drag a tab onto the right half of the chat and they sit side by side.",
      "teal",
    ],
    F2: [
      "F2",
      "Rename",
      "Works on tabs and projects. “planner” is fine. So is “the one that knows about tax”.",
      "silver",
    ],
    ",": [
      isMac ? "Cmd+," : "Ctrl+,",
      "Settings",
      "Your accounts live here. Each one gets a colour, and its tabs wear it. There are eight. Try them on this page:",
      "rose",
    ],
    "/": [
      isMac ? "Cmd+/" : "Ctrl+Shift+/",
      "Change the shortcuts",
      "Press a shortcut in the list, then the new keys. Cerberus says so if they're taken, by itself or by Claude Code.",
      "blue",
    ],
    Enter: [
      "Shift+Enter",
      "A new line in a Claude Code message",
      "Without Shift, it sends. That one is yours: Cerberus types a prompt, and never sends it for you.",
      "terracotta",
    ],
  };

  const TALK = {
    Esc: "Escape. Closes the lists and the search. Doesn't close meetings.",
    F1: "Help is spelled help here. The prompt up there knows it.",
    F3: "Three heads, F3. A coincidence.",
    F5: "Blocked on purpose. A reload would end every tab's program, so an installed Cerberus ignores it.",
    F11: "Full screen, says your browser. Please press the drawn one.",
    F12: "Go on, look at the source. No build step. It's all just there.",
    Del: "Nothing here to delete. Moving a chat only copies it, too.",
    "`": "The key nobody can name out loud.",
    1: "One account. Cerberus works with that as well.",
    2: "Two tabs fit side by side. Three is a meeting.",
    3: "A sensible number of heads.",
    4: "Seconds before the third restart of a dev server.",
    5: "Exits in two minutes, and a service is marked as crashed.",
    8: "Account colours. Pick one with the comma key.",
    0: "Prompts Cerberus has sent by itself.",
    "-": "Not used on this page. We checked.",
    Backspace: "For taking it back before you press Enter.",
    Q: "Quietly unemployed.",
    R: "Reload is blocked here too. In a terminal, Ctrl+R still reaches your shell.",
    Caps: "LOUDER ISN'T A FEATURE.",
    S: "Nothing to save. Projects and tabs are saved as you change them.",
    C: "Ctrl+C belongs to Claude Code and your shell. Cerberus keeps its hands off.",
    V: isMac
      ? "Cmd+V pastes an image into Claude Code."
      : "Alt+V pastes an image into Claude Code on Windows. On Linux it's Ctrl+V.",
    Shift: "Half of every shortcut here. Never gets the credit.",
    Ctrl: "In control. It says so on the key.",
    Cmd: "In command. It says so on the key.",
    Alt: "The alternative.",
    Option: "One of several.",
    Win: "Ask your computer about this one.",
    Menu: "Nobody has pressed this on purpose. Well done.",
    Fn: "Between you and your laptop.",
    Space: "The biggest key. Mostly says nothing.",
    H: "One of three. Left, Middle and Right are on the window up there.",
    J: "Down, if you're that kind of person.",
    K: "Ctrl+K is left to your shell, where it deletes to the end of the line.",
    X: "Marks nothing.",
  };
  if (!isMac)
    LIT.Z = [
      `${mod}+Z`,
      "Bring back a closed tab",
      "In its old place, and a Claude Code chat goes on. Press again for the one before, up to ten.",
      "green",
    ];
  if (isMac) TALK.K = "Cmd+K clears the terminal and its scrollback.";
  const SHRUG = [
    (k) => `${k}. A letter. It does letters.`,
    (k) => `Not lit. ${k} is happy that way.`,
    (k) => `${k} is free, if you'd like to move a shortcut there.`,
  ];

  // What fits on the key when the whole keyboard is as wide as a phone.
  const SHORT = { Backspace: "Bksp", Option: "Opt", Space: "" };

  const caps = [];
  let shrugs = 0;
  let current = null;

  function press(cap, move) {
    const { name, el } = cap;
    const lit = LIT[name];
    el.classList.add("down");
    setTimeout(() => el.classList.remove("down"), 130);
    deck.sound.click();
    for (const c of caps) c.el.classList.toggle("on", c === cap);
    current = cap;
    extra.replaceChildren();
    combo.replaceChildren(
      ...(lit ? lit[0] : name)
        .split(/(\+| or )/)
        .map((part) =>
          /^(\+| or )$/.test(part) ? part : h("kbd", null, part),
        ),
    );
    title.textContent = lit ? lit[1] : "";
    title.hidden = !lit;
    text.textContent = lit
      ? lit[2]
      : (TALK[name] ??
        (/^[A-Z]$/.test(name)
          ? SHRUG[shrugs++ % SHRUG.length](name)
          : "This one is decoration. So are most of them, on most days."));
    if (name === "F5" || name === "R") emit("found", "teal");
    if (name === ",") extra.append(swatches());
    if (lit) for (const c of caps) c.el.tabIndex = c === cap ? 0 : -1;
    if (move) el.focus({ preventScroll: true });
  }

  const swatches = () =>
    h(
      "span",
      { class: "swatches" },
      Object.entries(COLOURS).map(([name, c]) =>
        h("button", {
          type: "button",
          c,
          "aria-label": `Use ${name}`,
          title: name,
          onclick: () => deck.say(deck.paint(name)),
        }),
      ),
    );

  for (const row of ROWS) {
    const line = h("div", { class: "row-of-keys" });
    for (const def of row) {
      const [, name, width = 4] = def.match(/^(.+?)(?::(\d+))?$/);
      const lit = LIT[name];
      const el = h(
        "button",
        {
          type: "button",
          class: `cap${lit ? " lit" : ""}${name.length > 1 ? " word" : ""}`,
          c: lit ? COLOURS[lit[3]] : undefined,
          "aria-label": lit ? `${lit[0]}: ${lit[1]}` : name,
          tabindex: "-1",
        },
        h(
          "span",
          { "data-short": SHORT[name] ?? name },
          name === "Space" ? "" : name,
        ),
      );
      el.style.setProperty("--w", width);
      const cap = { name, el, lit: Boolean(lit) };
      el.addEventListener("click", () => press(cap, true));
      caps.push(cap);
      line.append(el);
    }
    board.append(line);
  }

  const steps = caps.filter((c) => c.lit);
  board.addEventListener("keydown", (e) => {
    const way = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[
      e.key
    ];
    if (!way) return;
    e.preventDefault();
    const i = steps.indexOf(current);
    press(steps[(i + way + steps.length) % steps.length], true);
  });

  /* ---------- the visitor's own keyboard, while the drawn one is on screen ---------- */

  const byName = (name) => caps.filter((c) => c.name === name);
  const CODES = {
    Escape: "Esc",
    CapsLock: "Caps",
    Delete: "Del",
    ContextMenu: "Menu",
    Backquote: "`",
    Minus: "-",
    Equal: "=",
    BracketLeft: "[",
    BracketRight: "]",
    Backslash: "\\",
    Semicolon: ";",
    Quote: "'",
    Comma: ",",
    Period: ".",
    Slash: "/",
    NumpadEnter: "Enter",
  };
  const MODS = {
    Shift: "Shift",
    Control: "Ctrl",
    Alt: isMac ? "Option" : "Alt",
    Meta: isMac ? "Cmd" : "Win",
  };

  /** The drawn key for a real one: letters by what they type, the rest by where they are. */
  function capOf(e) {
    const mod = e.code.match(/^(Shift|Control|Alt|Meta)(Left|Right)$/);
    if (mod) {
      const pair = byName(MODS[mod[1]]);
      return mod[2] === "Left" ? pair[0] : pair[pair.length - 1];
    }
    const name = /^[a-z]$/i.test(e.key)
      ? e.key.toUpperCase()
      : (CODES[e.code] ?? e.code.replace(/^(Key|Digit)/, ""));
    return byName(name)[0];
  }

  /** True for the app's own shortcut on this key, so the browser doesn't act on it as well. */
  function isShortcut(e, cap) {
    const keys = LIT[cap.name]?.[0].split("+") ?? [];
    return (
      (e.ctrlKey || e.metaKey) &&
      !e.altKey &&
      keys.includes("Ctrl") === e.ctrlKey &&
      keys.includes("Cmd") === e.metaKey &&
      // On a Mac, T with Shift is the key that brings a tab back.
      (keys.includes("Shift") === e.shiftKey || (isMac && cap.name === "T"))
    );
  }

  let seen = false;
  let lastPress = -Infinity;
  const held = new Map();
  function letGo() {
    for (const cap of held.values()) cap.el.classList.remove("held");
    held.clear();
  }
  new IntersectionObserver(
    (entries) => {
      seen = entries[entries.length - 1].isIntersecting;
      if (!seen) letGo();
    },
    { threshold: 0.6 },
  ).observe(board);

  addEventListener("keydown", (e) => {
    if (!seen || e.isComposing) return;
    const at = e.target instanceof Element ? e.target : document.body;
    if (at.closest("input, textarea, select, dialog, .app")) return;
    const cap = capOf(e);
    if (!cap?.el.offsetParent) return;
    // Enter and Space belong to the button or link that has the focus.
    const acts = e.key === "Enter" || e.key === " ";
    if (acts && at.closest("button, a, summary")) return;
    // While someone plays the board, Space mustn't scroll it away, nor a quote open Firefox's quick find.
    const playing = e.timeStamp - lastPress < 6000;
    const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
    if (isShortcut(e, cap) || (playing && plain && " '/".includes(e.key)))
      e.preventDefault();
    // Tab alone moves the focus on; only with Ctrl is it a shortcut here.
    if (e.key === "Tab" && !e.ctrlKey) return;
    if (e.repeat) return;
    lastPress = e.timeStamp;
    held.set(e.code, cap);
    cap.el.classList.add("held");
    press(cap, false);
  });
  addEventListener("keyup", (e) => {
    held.get(e.code)?.el.classList.remove("held");
    held.delete(e.code);
    // macOS sends no keyup for a key let go while Cmd is down.
    if (e.key === "Meta") letGo();
  });
  addEventListener("blur", letGo);

  press(
    caps.find((c) => c.name === "A"),
    false,
  );
})();
