/* The rest of the page: the unread files, download tabs, copy buttons and the tab's title. */
/* global demo */
(() => {
  const all = (selector) => [...document.querySelectorAll(selector)];

  const NO = [
    "No.",
    "Still no.",
    "Cerberus hasn't read it either. There's nothing behind the bar.",
    "You'd make a good fourth head.",
  ];
  for (const b of all("[data-secret]")) {
    let tries = 0;
    b.addEventListener("click", () => {
      const row = b.closest("li");
      row.querySelector("[role=status]").textContent =
        NO[Math.min(tries++, NO.length - 1)];
      row.classList.remove("shake");
      void row.offsetWidth;
      row.classList.add("shake");
      emit("found", "yellow");
    });
  }

  const tabs = all("#os-tabs [role=tab]");
  function choose(tab, focus) {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
    }
    if (focus) tab.focus();
  }
  tabs.forEach((t, i) => {
    t.addEventListener("click", () => choose(t));
    t.addEventListener("keydown", (e) => {
      const to = {
        ArrowRight: (i + 1) % tabs.length,
        ArrowLeft: (i + tabs.length - 1) % tabs.length,
        Home: 0,
        End: tabs.length - 1,
      }[e.key];
      if (to === undefined) return;
      // Home and End would scroll the page as well.
      e.preventDefault();
      choose(tabs[to], true);
    });
  });
  const ua = navigator.userAgent;
  const phone = /Android|iPhone|iPad/.test(ua);
  const mine = phone ? 0 : /Mac/.test(ua) ? 1 : /Linux/.test(ua) ? 2 : 0;
  choose(tabs[mine]);
  if (!phone)
    document.getElementById("get").textContent =
      `Download for ${["Windows", "macOS", "Linux"][mine]}`;

  for (const b of all(".copy"))
    b.addEventListener("click", async () => {
      const text = b.previousElementSibling.textContent
        .replace(/\s+/g, " ")
        .trim();
      try {
        await navigator.clipboard.writeText(text);
        b.textContent = "Copied";
      } catch {
        b.textContent = "Select it";
      }
      setTimeout(() => (b.textContent = "Copy"), 1600);
    });

  // As in the app, a chat that needs an answer says so while you're in another tab.
  const title = document.title;
  const retitle = () => {
    document.title =
      document.hidden && demo.needsYou()
        ? "1 chat needs you · Cerberus"
        : title;
  };
  document.addEventListener("visibilitychange", retitle);
  on("drawn", retitle);
})();
