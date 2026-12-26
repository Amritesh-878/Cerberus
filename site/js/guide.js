/* The guide's pages: search across all of them, and the section being read. */
/* global GUIDE */
(() => {
  const contents = document.getElementById("contents");
  const find = document.getElementById("find");
  const none = document.getElementById("none");
  const results = document.getElementById("results");
  const menu = document.getElementById("menu");
  const small = matchMedia("(max-width: 900px)");

  const fit = () => (contents.open = !small.matches);
  small.addEventListener("change", fit);
  fit();

  /** Cuts at a space, so no word is left in half. */
  const cut = (text, length) =>
    text.length > length
      ? `${text.slice(0, length).replace(/\s\S*$/, "")}…`
      : text;

  /** The text around the first word, as nodes, with that word marked. */
  function around(text, word) {
    const at = text.toLowerCase().indexOf(word);
    if (at < 0) return [cut(text, 90)];
    const from = at < 40 ? 0 : text.indexOf(" ", at - 36) + 1;
    const mark = document.createElement("mark");
    mark.textContent = text.slice(at, at + word.length);
    return [
      (from ? "…" : "") + text.slice(from, at),
      mark,
      cut(text.slice(at + word.length), 60),
    ];
  }

  function search() {
    const words = find.value.toLowerCase().split(/\s+/).filter(Boolean);
    menu.hidden = words.length > 0;
    const hits = [];
    for (const [i, part] of words.length ? GUIDE.entries() : []) {
      const title = `${part.title} ${part.page}`.toLowerCase();
      const all = `${title} ${part.text}`.toLowerCase();
      if (!words.every((w) => all.includes(w))) continue;
      const inTitle = words.filter((w) => title.includes(w)).length;
      hits.push({ part, i, inTitle });
    }
    hits.sort((a, b) => b.inTitle - a.inTitle || a.i - b.i);
    results.replaceChildren(
      ...hits.slice(0, 12).map(({ part }) => {
        const link = document.createElement("a");
        link.href = part.href;
        const name = document.createElement("b");
        name.textContent = part.title;
        const word =
          words.find((w) => part.text.toLowerCase().includes(w)) ?? words[0];
        link.append(name, ...around(part.text, word));
        const row = document.createElement("li");
        row.append(link);
        return row;
      }),
    );
    none.textContent =
      words.length && !hits.length ? "Nothing in the guide has that." : "";
  }
  find.addEventListener("input", search);
  results.addEventListener("click", () => {
    if (small.matches) contents.open = false;
  });
  find.addEventListener("keydown", (e) => {
    if (e.key === "Enter") results.querySelector("a")?.click();
    if (e.key === "Escape") {
      find.value = "";
      search();
    }
  });

  const parts = [...document.querySelectorAll("#parts a")].map((link) => ({
    link,
    heading: document.getElementById(link.hash.slice(1)),
  }));
  let queued = false;
  function mark() {
    queued = false;
    let now = null;
    for (const p of parts)
      if (p.heading.getBoundingClientRect().top <= 150) now = p;
    for (const p of parts) {
      if (p === now) p.link.setAttribute("aria-current", "true");
      else p.link.removeAttribute("aria-current");
    }
  }
  addEventListener(
    "scroll",
    () => {
      if (queued) return;
      queued = true;
      requestAnimationFrame(mark);
    },
    { passive: true },
  );
  mark();
  // The open page may sit below the edge of a short menu.
  const here = menu.querySelector("[aria-current=page]");
  if (here && here.offsetTop > contents.clientHeight - 120)
    contents.scrollTop = here.offsetTop - contents.clientHeight / 2;
})();
