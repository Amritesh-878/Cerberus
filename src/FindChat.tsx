import {
  createMemo,
  createResource,
  createSignal,
  createUniqueId,
  For,
  onCleanup,
  onMount,
  Show,
  untrack,
} from "solid-js";

import { backdropDismiss } from "./backdrop";
import { pickFolder, type Profiles, savedColor } from "./accounts";
import { AccountTag } from "./AccountTag";
import { agySearches } from "./agy";
import {
  chatKey,
  closeFind,
  type FindBatch,
  type FoundChat,
  merged,
  startFind,
  tabWith,
  whenText,
} from "./chatSearch";
import type { Mark } from "./fuzzy";
import { CloseIcon, ProgramIcon, SearchIcon } from "./icons";
import { keepInside } from "./ui/Dialog";
import { matchTabs, type TabHit } from "./tabSearch";
import { folderName, type Project, type TabId } from "./tree";
import { Button, IconButton } from "./ui/Button";
import { Actions, Ask } from "./ui/Ask";
import { Select } from "./ui/Form";

// Long enough to skip the searches between quick keystrokes, short enough to feel live.
const TYPING_MS = 120;

const tabKey = (id: TabId) => `tab/${String(id)}`;
const AGY_SEARCH = "agy search";

/** One letter filters the open tabs; chats are searched from two on, where a match means something. */
function searchesChats(text: string): boolean {
  return text.trim().length !== 1;
}

/** `text` with the marked character ranges highlighted. */
function Marked(props: { text: string; marks: readonly Mark[] }) {
  const parts = () => {
    const chars = Array.from(props.text);
    const out: { text: string; marked: boolean }[] = [];
    let at = 0;
    for (const [start, length] of props.marks) {
      if (start < at) continue;
      if (start > at)
        out.push({ text: chars.slice(at, start).join(""), marked: false });
      out.push({
        text: chars.slice(start, start + length).join(""),
        marked: true,
      });
      at = start + length;
    }
    if (at < chars.length)
      out.push({ text: chars.slice(at).join(""), marked: false });
    return out;
  };
  return (
    <For each={parts()}>
      {(part) => (
        <Show when={part.marked} fallback={part.text}>
          <mark>{part.text}</mark>
        </Show>
      )}
    </For>
  );
}

/** One list for open tabs, every account's chats and Antigravity's: Enter on a tab shows it, on a chat opens it in its folder on its account. */
export function FindChat(props: {
  profiles: Profiles;
  /** Every open tab, in the sidebar's order. */
  tabs: TabHit["tab"][];
  onSwitch: (tab: TabId) => void;
  /** Where an Antigravity chat can open, the shown project first. */
  projects: Project[];
  /** Opens the chat, in `folder` when its own is gone or not known; the dialog closes once it resolves. Nothing opens once `wanted` says no. */
  onOpen: (
    chat: FoundChat,
    folder: string | undefined,
    wanted: () => boolean,
  ) => Promise<void>;
  /** Settles once no earlier open of this chat is under way, as a cancelled one still takes its tab away. */
  settled: (chat: FoundChat) => Promise<void>;
  /** Opens Antigravity's own search for `words` in a new tab of `project`. */
  onSearchAgy: (words: string, project: Project) => void;
  onClose: () => void;
}) {
  const [query, setQuery] = createSignal("");
  const [chats, setChats] = createSignal<FoundChat[]>([]);
  const [done, setDone] = createSignal<number>();
  /** The key of the row chosen with an arrow key or the pointer, since rows come, go and move under an index. */
  const [chosen, setChosen] = createSignal<string>();
  /** The text the listed results are for; the box can be ahead of it. */
  const [answered, setAnswered] = createSignal<string>();
  const [gone, setGone] = createSignal<FoundChat>();
  /** What came of Antigravity's titles in this search, once known. */
  const [agy, setAgy] =
    createSignal<Extract<FindBatch, { kind: "antigravity" }>>();
  /** The Antigravity chat whose project is being picked, and the pick. */
  const [asking, setAsking] = createSignal<FoundChat>();
  const [into, setInto] = createSignal(0);
  const [error, setError] = createSignal<string>();
  const [opening, setOpening] = createSignal(false);
  // Counted here, since one letter asks the core for nothing and yet outdates what it was asked before.
  let searches = 0;
  // The newest search seen; a batch from an older one is dropped, a newer one starts the list over.
  let newest = 0;
  // One search is asked for at a time, as the core ends the others once the next one reaches it, in whatever order they come.
  let taken: Promise<void> = Promise.resolve();
  let typing: ReturnType<typeof setTimeout> | undefined;

  const startOver = (search: number, text: string) => {
    newest = search;
    setAnswered(text);
    setChats([]);
    setDone(undefined);
    setAgy(undefined);
  };
  /** The core took up this search or answered it, so what an older one found goes. */
  const heard = (search: number, text: string) => {
    if (search <= newest) return;
    startOver(search, text);
    setChosen(undefined);
  };
  const onBatch = (batch: FindBatch, search: number, text: string) => {
    heard(search, text);
    if (search < newest) return;
    if (batch.kind === "found") add(batch.chats);
    else if (batch.kind === "done") setDone(batch.searched);
    else setAgy(batch);
  };
  const search = (text: string) => {
    searches += 1;
    const mine = searches;
    if (!searchesChats(text)) {
      // Only a newer search can replace the list, so the old one is cleared here.
      startOver(mine, text);
      return;
    }
    const ask = async () => {
      if (mine !== searches) return;
      await startFind(text, (batch) => {
        onBatch(batch, mine, text);
      });
      heard(mine, text);
    };
    taken = taken.then(ask).catch((failure: unknown) => {
      setError(`Could not search: ${String(failure)}`);
    });
  };

  // Claude's chats and Antigravity's are searched apart, so one's close matches go when the other holds every word.
  const listed = createMemo(() => {
    const whole = chats().filter((chat) => chat.group !== "close");
    return whole.length > 0 ? whole : chats();
  });
  // A chat already open in a tab shows once, as that tab, even when only its words matched.
  // Memos, since every row reads them and an arrow key would otherwise redo the match once per row.
  const shownTabs = createMemo((): TabHit[] => {
    const matched = matchTabs(props.tabs, query());
    const viaChats = listed().flatMap((chat) => {
      const tab = props.tabs.find((t) => t.id === chat.openIn);
      return tab && !matched.some((hit) => hit.tab.id === tab.id)
        ? [{ tab, marks: [], chat }]
        : [];
    });
    return [...matched, ...viaChats];
  });
  const shownChats = createMemo(() =>
    listed().filter((chat) => chat.openIn === null),
  );
  const closeOnly = () =>
    shownChats().length > 0 &&
    shownChats().every((chat) => chat.group === "close");
  const [searchesAgy] = createResource(() =>
    agySearches().catch((failure: unknown) => {
      console.error("agy not asked for its search:", failure);
      return false;
    }),
  );
  /** Where Antigravity's own search would open, since only it can look through what was said there. */
  const agySearchIn = () =>
    searchesAgy() === true && query().trim().length > 1
      ? props.projects[0]
      : undefined;
  const agySearchAt = () => shownTabs().length + shownChats().length;
  const rowCount = () => agySearchAt() + (agySearchIn() ? 1 : 0);
  // A chat still on its way would take its place, so it is only the first choice once every result is in.
  const complete = () =>
    answered() === query() && done() !== undefined && agy() !== undefined;
  const first = () => (agySearchAt() > 0 || complete() ? 0 : -1);
  const rowKeys = () => [
    ...shownTabs().map((hit) => tabKey(hit.tab.id)),
    ...shownChats().map(chatKey),
    ...(agySearchIn() ? [AGY_SEARCH] : []),
  ];
  const current = createMemo(() => {
    const at = rowKeys().findIndex((key) => key === chosen());
    return at === -1 ? first() : at;
  });
  const searchAgy = () => {
    const project = agySearchIn();
    if (!project || opening()) return;
    picked();
    try {
      props.onSearchAgy(query(), project);
      props.onClose();
    } catch (failure) {
      setError(`Could not open the search: ${String(failure)}`);
    }
  };
  const add = (more: FoundChat[]) => {
    setChats((list) => merged(list, more));
  };
  // Each pick outdates the one before, as closing the dialog does, so a late answer changes nothing.
  let picks = 0;
  const picked = () => {
    picks += 1;
    const mine = picks;
    return () => mine === picks;
  };
  onCleanup(picked);
  const pick = (at: number) => {
    const tabs = shownTabs();
    const hit = tabs[at];
    if (hit) goTo(hit);
    else if (at === agySearchAt()) searchAgy();
    else open(shownChats()[at - tabs.length]);
  };
  // A tab listed for its chat may have gone on to another since, and then the chat itself opens.
  const goTo = ({ tab, chat }: TabHit) => {
    if (!chat) {
      picked();
      props.onSwitch(tab.id);
      return;
    }
    if (opening()) return;
    const wanted = picked();
    setOpening(true);
    setError(undefined);
    props
      .settled(chat)
      .then(() => tabWith(chat))
      .finally(() => setOpening(false))
      .then(
        (has) => {
          if (!wanted()) return;
          if (has !== null && props.tabs.some((t) => t.id === has)) {
            props.onSwitch(has);
            return;
          }
          const free = { ...chat, openIn: null };
          add([free]);
          open(free);
        },
        (failure: unknown) =>
          setError(`Could not open the chat: ${String(failure)}`),
      );
  };

  const accountName = (id: number | null) =>
    id === null
      ? "Default account"
      : (props.profiles.accounts.find((a) => a.id === id)?.name ??
        "Removed account");
  const open = (chat: FoundChat | undefined, folder?: string) => {
    if (!chat || opening()) return;
    if (chat.cli === "agy" && folder === undefined) {
      setGone(undefined);
      setInto(0);
      setAsking(chat);
      queueMicrotask(() =>
        sheet?.querySelector<HTMLElement>(".find-ask .primary")?.focus(),
      );
      return;
    }
    setAsking(undefined);
    if (!chat.folderExists && chat.openIn === null && folder === undefined) {
      setGone(chat);
      return;
    }
    const wanted = picked();
    setOpening(true);
    setError(undefined);
    props
      .onOpen(chat, folder, wanted)
      .then(
        () => {
          if (wanted()) props.onClose();
        },
        (failure: unknown) =>
          setError(`Could not open the chat: ${String(failure)}`),
      )
      .finally(() => setOpening(false));
  };
  const choose = (chat: FoundChat) => {
    const wanted = picked();
    pickFolder(untrack(() => chat.folder) ?? undefined).then(
      (folder) => {
        if (folder !== null && wanted()) open(chat, folder);
      },
      (failure: unknown) =>
        setError(`Could not open the picker: ${String(failure)}`),
    );
  };

  const status = () => {
    if (!searchesChats(query())) return "Type two letters to search chats";
    const [found, searched] = [listed().length, done()];
    if (searched === undefined) {
      return found > 0 ? `${String(found)} chats so far…` : "Searching chats…";
    }
    if (found === 0) {
      if (agy() === undefined) return "Searching Antigravity chats…";
      return query().trim() === "" ? "No chats yet" : "No chats match";
    }
    if (shownChats().length === 0) return "Every chat found is open above";
    if (closeOnly()) return "No chat has every word";
    const all = searched + (agy()?.searched ?? 0);
    return `${String(shownChats().length)} of ${String(all)} chats`;
  };
  const agyNote = () => {
    const said = agy();
    if (said?.state === "failed")
      return "Antigravity chats couldn't be listed.";
    return said?.state === "listed"
      ? "Antigravity chats are found by title only."
      : undefined;
  };

  // Back to the box, since the button that was focused goes with its question.
  const stopAsking = () => {
    setAsking(undefined);
    sheet?.querySelector<HTMLInputElement>("input")?.focus();
  };

  let sheet: HTMLDivElement | undefined;
  let list: HTMLUListElement | undefined;
  const listId = createUniqueId();
  const rowId = (at: number) => `${listId}-${String(at)}`;
  const move = (by: number) => {
    const count = rowCount();
    if (count === 0) return;
    setChosen(rowKeys()[Math.max(0, Math.min(count - 1, current() + by))]);
    queueMicrotask(() => {
      list
        ?.querySelector<HTMLElement>('[aria-selected="true"]')
        ?.scrollIntoView({ block: "nearest" });
    });
  };
  onMount(() => {
    const opener = document.activeElement;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        if (gone()) setGone(undefined);
        else if (asking()) stopAsking();
        else props.onClose();
      } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        // The list of projects moves by itself while it has the focus.
        if (event.target instanceof HTMLSelectElement) return;
        event.preventDefault();
        const by = event.key === "ArrowDown" ? 1 : -1;
        if (!asking()) move(by);
        else
          setInto((at) =>
            Math.max(0, Math.min(props.projects.length - 1, at + by)),
          );
      } else if (
        event.key === "Enter" &&
        !gone() &&
        !asking() &&
        !event.isComposing &&
        // A focused button, such as Close, does what it says instead.
        !(event.target instanceof HTMLButtonElement)
      ) {
        event.preventDefault();
        pick(current());
      } else if (event.key === "Tab" && sheet && keepInside(sheet, event)) {
        event.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey, true);
    search("");
    onCleanup(() => {
      window.removeEventListener("keydown", onKey, true);
      clearTimeout(typing);
      // One that still waits for its turn is not asked for any more.
      searches += 1;
      void closeFind();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    });
    sheet?.querySelector<HTMLInputElement>("input")?.focus();
  });

  return (
    <div
      class="sheet-backdrop"
      {...backdropDismiss(() => {
        props.onClose();
      })}
    >
      <div
        class="sheet find-chat"
        role="dialog"
        aria-modal="true"
        aria-label="Search tabs and chats"
        tabIndex={-1}
        ref={(el) => {
          sheet = el;
        }}
      >
        <div class="find-head">
          <label class="search find-box">
            <SearchIcon />
            <input
              type="search"
              placeholder="Tab name, words from a chat, or a chat id"
              aria-label="Search tabs and chats"
              aria-controls={listId}
              aria-activedescendant={
                current() >= 0 && current() < rowCount()
                  ? rowId(current())
                  : undefined
              }
              value={query()}
              onInput={(event) => {
                const text = event.currentTarget.value;
                setQuery(text);
                setChosen(undefined);
                setGone(undefined);
                setAsking(undefined);
                clearTimeout(typing);
                typing = setTimeout(() => {
                  search(text);
                }, TYPING_MS);
              }}
            />
          </label>
          <IconButton
            flush
            label="Close"
            onClick={() => {
              props.onClose();
            }}
          >
            <CloseIcon />
          </IconButton>
        </div>
        <Show when={gone()}>
          {(chat) => (
            <Ask role="alert" class="find-gone">
              <p title={chat().folder ?? undefined}>
                Its folder, {folderName(chat().folder ?? "") || "unknown"}, is
                gone. Choose a folder to resume it in.
              </p>
              <Actions end>
                <Button
                  size="small"
                  onClick={() => {
                    setGone(undefined);
                  }}
                >
                  Back
                </Button>
                <Button
                  kind="primary"
                  size="small"
                  disabled={opening()}
                  onClick={() => {
                    choose(chat());
                  }}
                >
                  Choose a folder…
                </Button>
              </Actions>
            </Ask>
          )}
        </Show>
        <Show when={asking()}>
          {(chat) => (
            <Ask role="group" label="Where to open the chat" class="find-ask">
              <p>
                {props.projects.length > 0
                  ? "Open it in which project? "
                  : "Open it in which folder? "}
                Antigravity doesn't say which folder a chat belongs to. The chat
                keeps working in its own, and can use the one you pick too.
              </p>
              <Show when={props.projects.length > 0}>
                <Select
                  aria-label="Project"
                  title={props.projects[into()]?.folder}
                  onChange={(event) =>
                    setInto(event.currentTarget.selectedIndex)
                  }
                >
                  <For each={props.projects}>
                    {(project, at) => (
                      <option selected={at() === into()}>{project.name}</option>
                    )}
                  </For>
                </Select>
              </Show>
              <Actions end>
                <Button size="small" onClick={stopAsking}>
                  Back
                </Button>
                <Button
                  kind={props.projects.length > 0 ? "secondary" : "primary"}
                  size="small"
                  disabled={opening()}
                  onClick={() => {
                    choose(chat());
                  }}
                >
                  Choose a folder…
                </Button>
                <Show when={props.projects[into()]}>
                  {(project) => (
                    <Button
                      kind="primary"
                      size="small"
                      disabled={opening()}
                      onClick={() => {
                        open(chat(), project().folder);
                      }}
                    >
                      Open
                    </Button>
                  )}
                </Show>
              </Actions>
            </Ask>
          )}
        </Show>
        <ul
          class="find-list"
          id={listId}
          role="listbox"
          aria-label="Tabs and chats"
          ref={(el) => {
            list = el;
          }}
        >
          <Show when={shownTabs().length > 0}>
            <li class="find-group" role="presentation">
              Open tabs
            </li>
          </Show>
          <For each={shownTabs()}>
            {(hit, at) => (
              <li
                id={rowId(at())}
                role="option"
                aria-selected={at() === current()}
                class="find-row find-tab"
                classList={{ selected: at() === current() }}
                title={hit.tab.folder ?? undefined}
                onPointerMove={() => {
                  setChosen(tabKey(hit.tab.id));
                }}
                onClick={() => {
                  goTo(hit);
                }}
              >
                <div class="find-line">
                  <ProgramIcon program={hit.tab.program} size={13} />
                  <span class="find-title">
                    <Marked text={hit.tab.title} marks={hit.marks} />
                  </span>
                </div>
                <div class="find-line find-meta">
                  <span>{hit.tab.project}</span>
                  <Show when={hit.tab.account}>
                    {(name) => (
                      <>
                        <AccountTag
                          id={hit.tab.accountId ?? 0}
                          color={savedColor(
                            props.profiles,
                            hit.tab.accountId ?? 0,
                          )}
                        />
                        <span>{name()}</span>
                      </>
                    )}
                  </Show>
                  <Show when={hit.tab.folder}>
                    {(folder) => (
                      <span class="find-folder">{folderName(folder())}</span>
                    )}
                  </Show>
                </div>
              </li>
            )}
          </For>
          <Show when={searchesChats(query())}>
            <li class="find-group" role="presentation">
              {closeOnly() ? "Close matches" : "Chats"}
            </li>
          </Show>
          <For each={shownChats()}>
            {(chat, index) => (
              <li
                id={rowId(shownTabs().length + index())}
                role="option"
                aria-selected={shownTabs().length + index() === current()}
                class="find-row"
                classList={{
                  selected: shownTabs().length + index() === current(),
                }}
                title={chat.folder ?? undefined}
                onPointerMove={() => {
                  setChosen(chatKey(chat));
                }}
                onClick={() => {
                  open(chat);
                }}
              >
                <div class="find-line">
                  <span class="find-title">
                    <Marked
                      text={chat.title}
                      marks={chat.place === "title" ? chat.marks : []}
                    />
                  </span>
                  <Show when={chat.place !== "text" && query().trim() !== ""}>
                    <span class="find-where">{chat.place}</span>
                  </Show>
                  <span class="find-when">{whenText(chat.last)}</span>
                </div>
                <div class="find-line find-meta">
                  <Show
                    when={chat.cli === "claude"}
                    fallback={
                      <>
                        <ProgramIcon program="agy" size={11} />
                        <span>Antigravity CLI</span>
                      </>
                    }
                  >
                    <Show when={chat.account !== null}>
                      <AccountTag
                        id={chat.account ?? 0}
                        color={savedColor(props.profiles, chat.account ?? 0)}
                      />
                    </Show>
                    <span>{accountName(chat.account)}</span>
                    <span
                      class="find-folder"
                      classList={{ gone: !chat.folderExists }}
                    >
                      <Show when={chat.folder} fallback="No folder">
                        {(folder) => (
                          <Marked
                            text={folderName(folder())}
                            marks={chat.place === "folder" ? chat.marks : []}
                          />
                        )}
                      </Show>
                      {chat.folderExists ? "" : " (gone)"}
                    </span>
                  </Show>
                </div>
                <Show when={chat.place === "text" && chat.snippet}>
                  {(snippet) => (
                    <p class="find-snippet">
                      <Marked text={snippet()} marks={chat.marks} />
                    </p>
                  )}
                </Show>
              </li>
            )}
          </For>
          <Show when={agySearchIn()}>
            {(project) => (
              <>
                <li class="find-group" role="presentation">
                  What was said in Antigravity
                </li>
                <li
                  id={rowId(agySearchAt())}
                  role="option"
                  aria-selected={agySearchAt() === current()}
                  class="find-row"
                  classList={{ selected: agySearchAt() === current() }}
                  title={project().folder}
                  onPointerMove={() => {
                    setChosen(AGY_SEARCH);
                  }}
                  onClick={searchAgy}
                >
                  <div class="find-line">
                    <span class="find-title">Search in Antigravity</span>
                  </div>
                  <div class="find-line find-meta">
                    <ProgramIcon program="agy" size={11} />
                    <span>
                      Opens Antigravity's own search in a new tab in{" "}
                      {project().name}
                    </span>
                  </div>
                </li>
              </>
            )}
          </Show>
        </ul>
        <p class="find-status" aria-live="polite">
          {status()}
          <Show when={agyNote()}>{(note) => <span>{note()}</span>}</Show>
        </p>
        <Show when={error()}>
          {(message) => (
            <p class="error" role="alert">
              {message()}
            </p>
          )}
        </Show>
      </div>
    </div>
  );
}
