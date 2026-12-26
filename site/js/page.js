/* The page around the demo: steps, download tabs and copy buttons. */
/* global demo */
(() => {
  const all = (selector) => [...document.querySelectorAll(selector)];

  let current = "start";
  const watcher = new IntersectionObserver(
    (seen) => {
      for (const e of seen) {
        const name = e.target.dataset.scene;
        if (!e.isIntersecting || name === current) continue;
        current = name;
        demo.scene(name);
      }
    },
    // The band sits lower on a phone, where the window covers the top half.
    {
      rootMargin:
        innerWidth <= 1000 ? "-72% 0px -26% 0px" : "-50% 0px -49% 0px",
    },
  );
  all(".step").forEach((el) => watcher.observe(el));

  for (const b of all("[data-do]"))
    b.addEventListener("click", () => {
      current = b.closest(".step").dataset.scene;
      demo.run(b.dataset.do, b.dataset.words);
    });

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
      const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (step) choose(tabs[(i + step + tabs.length) % tabs.length], true);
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
})();
