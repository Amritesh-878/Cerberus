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
      "Pick a project, an account and a program: Claude Code, Antigravity CLI, Codex CLI or a plain shell. Type claude in the shell and it becomes a chat tab.",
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
      "The chat is still there. Find it again with search, on the account it ran on.",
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
      "Without Shift, it sends. That one is yours: Cerberus types, and never presses it.",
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
    0: "Times Cerberus has pressed Enter.",
    "-": "Not used on this page. We checked.",
    Backspace: "For taking it back before you press Enter.",
    Q: "Cerberus leaves this one alone.",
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
  if (isMac) TALK.K = "Cmd+K clears the terminal and its scrollback.";
  const SHRUG = [
    (k) => `${k}. A letter. It does letters.`,
    (k) => `Not lit. ${k} is happy that way.`,
    (k) => `${k} is free, if you want a shortcut of your own on it.`,
  ];
  // On a phone only the lit keys and a few of the talkers fit.
  const SMALL = ["F5", "0", "Caps", "S"];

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
          class: `cap${lit ? " lit" : ""}${lit || SMALL.includes(name) ? "" : " wide-only"}`,
          style: `--w:${width}`,
          c: lit ? COLOURS[lit[3]] : undefined,
          "aria-label": lit ? `${lit[0]}: ${lit[1]}` : name,
          tabindex: "-1",
        },
        h("span", null, name === "Space" ? "" : name),
      );
      const cap = { name, el, lit: Boolean(lit) };
      el.addEventListener("click", () => press(cap, true));
      caps.push(cap);
      line.append(el);
    }
    board.append(line);
  }

  const steps = caps.filter((c) => c.lit);
  const REAL = {
    Escape: "Esc",
    CapsLock: "Caps",
    Delete: "Del",
    Control: "Ctrl",
    Meta: isMac ? "Cmd" : "Win",
    Alt: isMac ? "Option" : "Alt",
    " ": "Space",
    ContextMenu: "Menu",
  };
  board.addEventListener("keydown", (e) => {
    const way = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[
      e.key
    ];
    if (way) {
      e.preventDefault();
      const i = steps.indexOf(current);
      return press(steps[(i + way + steps.length) % steps.length], true);
    }
    // Tab moves on, and Enter and Space press the key that has the focus.
    if (["Tab", "Enter", " "].includes(e.key) || e.repeat) return;
    if (e.ctrlKey && e.key !== "Control") return;
    if (e.metaKey && e.key !== "Meta") return;
    const name = REAL[e.key] ?? e.key.toUpperCase();
    const cap = caps.find((c) => c.name.toUpperCase() === name.toUpperCase());
    if (cap && cap.el.offsetParent) press(cap, true);
  });

  press(
    caps.find((c) => c.name === "A"),
    false,
  );
})();
