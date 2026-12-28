import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  Show,
  untrack,
} from "solid-js";

import {
  changeChecklist,
  type CheckChange,
  checkCount,
  type CheckItem,
  checkNudge,
} from "./checklist";
import { DiscardAsk } from "./DiscardAsk";
import { CloseIcon, EditIcon, GripIcon } from "./icons";
import { moveStep } from "./keys";
import { type TabDragEvents, tabDrag } from "./tabDrag";
import type { TabId } from "./tree";
import { Actions } from "./ui/Ask";
import { Button, IconButton } from "./ui/Button";
import { Dialog } from "./ui/Dialog";
import { Input, Note, TextArea } from "./ui/Form";

type Mark = "before" | "after";

/** A row's own button, so the focus can go back to it when the row is redrawn or gone. */
type Control = "move" | "edit" | "remove" | "tick";

/** One item: the grip that moves it, its tick and words, and its buttons. */
function ItemRow(props: {
  item: CheckItem;
  mark: Mark | undefined;
  dragging: boolean;
  drag: TabDragEvents;
  onTick: (done: boolean) => Promise<boolean>;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const drag = tabDrag();
  return (
    <li
      class="check-item"
      data-item={props.item.id}
      classList={{
        done: props.item.done,
        dragging: props.dragging,
        "drop-before": props.mark === "before",
        "drop-after": props.mark === "after",
      }}
    >
      <IconButton
        size="small"
        class="check-grip"
        data-control="move"
        label={`Move ${props.item.text}`}
        title="Drag to move, or press Alt+Up or Alt+Down"
        onPointerDown={drag.onPointerDown}
        onPointerMove={(event) => {
          drag.onPointerMove(event, props.drag);
        }}
        onPointerUp={(event) => {
          drag.onPointerUp(event, props.drag);
        }}
        onPointerCancel={(event) => {
          drag.onPointerCancel(event, props.drag);
        }}
      >
        <GripIcon />
      </IconButton>
      <label class="check-label">
        <input
          type="checkbox"
          data-control="tick"
          checked={props.item.done}
          onChange={(event) => {
            const box = event.currentTarget;
            void props.onTick(box.checked).then((saved) => {
              // The box flips by itself, so one that wasn't saved flips back.
              if (!saved) box.checked = props.item.done;
            });
          }}
        />
        <span class="check-text">{props.item.text}</span>
      </label>
      <IconButton
        size="small"
        data-control="edit"
        label={`Edit ${props.item.text}`}
        title="Edit"
        onClick={() => {
          props.onEdit();
        }}
      >
        <EditIcon />
      </IconButton>
      <IconButton
        flush
        size="small"
        data-control="remove"
        label={`Remove ${props.item.text}`}
        title="Remove"
        onClick={() => {
          props.onRemove();
        }}
      >
        <CloseIcon />
      </IconButton>
    </li>
  );
}

/** The item being edited in its row's place; it stays while Claude changes or removes the item. */
function ItemEditor(props: {
  draft: string;
  note: string | undefined;
  onDraft: (text: string) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  return (
    <li class="check-item editing">
      <TextArea
        rows={2}
        aria-label="Item"
        autocomplete="off"
        value={props.draft}
        ref={(el) => {
          queueMicrotask(() => {
            el.focus();
            el.select();
          });
        }}
        onInput={(event) => {
          props.onDraft(event.currentTarget.value);
        }}
        onKeyDown={(event) => {
          if (event.isComposing) return;
          if (event.key === "Enter") {
            event.preventDefault();
            props.onSave();
          } else if (event.key === "Escape") {
            // Ends the edit, not the whole popup.
            event.stopPropagation();
            props.onCancel();
          }
        }}
      />
      <Show when={props.note}>
        {(note) => <Note role="status">{note()}</Note>}
      </Show>
      <Actions end>
        <Button
          size="small"
          onClick={() => {
            props.onCancel();
          }}
        >
          Cancel
        </Button>
        <Button
          kind="primary"
          size="small"
          onClick={() => {
            props.onSave();
          }}
        >
          Save
        </Button>
      </Actions>
    </li>
  );
}

/** The checklist of a tab's chat, where the user changes it while Claude may be doing the same. */
export function ChecklistDialog(props: {
  tab: TabId;
  /** Which list the tab shows; another number means another chat's. */
  list: number;
  items: readonly CheckItem[];
  /** An old file was set aside. */
  notice: string | null;
  /** Why checklists are off this run. */
  off: string | null;
  onClose: () => void;
}) {
  const [adding, setAdding] = createSignal("");
  const [editing, setEditing] = createSignal<{
    item: CheckItem;
    was: string;
  }>();
  const [draft, setDraft] = createSignal("");
  const [error, setError] = createSignal<string>();
  const [discarding, setDiscarding] = createSignal(false);
  const [drag, setDrag] = createSignal<{ id: number; before: number | null }>();
  let saving = false;
  let list: HTMLUListElement | undefined;
  let addField: HTMLInputElement | undefined;

  const change = (what: CheckChange, fromAdding = false): Promise<boolean> => {
    const about = props.list;
    // An answer about the old chat's list says nothing about the one shown now, except that a new item's text is still here.
    const tell = (failure?: string) => {
      if (fromAdding || untrack(() => props.list) === about) setError(failure);
    };
    return changeChecklist(props.tab, about, what).then(
      () => {
        tell();
        return true;
      },
      (failure: unknown) => {
        tell(String(failure));
        return false;
      },
    );
  };

  const has = (id: number) => props.items.some((item) => item.id === id);
  // Keeps the edited item's row where it was if Claude removes it, so the field and what is typed in it stay.
  let place = 0;
  let after: number[] = [];
  const rows = createMemo(() => {
    const items = [...props.items];
    const edited = editing()?.item;
    if (!edited) return items;
    const at = items.findIndex((item) => item.id === edited.id);
    if (at === -1) {
      const next = items.findIndex((item) => after.includes(item.id));
      place = next === -1 ? items.length : next;
      items.splice(place, 0, edited);
    } else {
      place = at;
      after = items.slice(at + 1).map((item) => item.id);
    }
    return items;
  });
  const editNote = () => {
    const now = editing();
    if (!now) return undefined;
    if (!has(now.item.id))
      return "This item was removed meanwhile. Save adds it again.";
    return now.item.text === now.was
      ? undefined
      : "This item was changed meanwhile. Save keeps your words.";
  };

  // The control last used and the row's place, for when a redraw drops the focus.
  let last: { id: number; at: number; control: Control } | undefined;
  const control = (row: Element | undefined, name: Control) =>
    row?.querySelector<HTMLElement>(`[data-control="${name}"]`);
  const refocus = () => {
    if (document.activeElement !== document.body) return;
    const field = list?.querySelector("textarea");
    if (field) {
      field.focus();
      return;
    }
    if (!last) return;
    const all = [...(list?.querySelectorAll("[data-item]") ?? [])];
    const { id, at, control: name } = last;
    const own = all.find((row) => row.getAttribute("data-item") === String(id));
    const next = own ?? all[Math.min(at, all.length - 1)];
    (control(next, name) ?? addField)?.focus();
  };
  createEffect(
    on(
      () => rows().map((item) => item.id),
      () => {
        queueMicrotask(refocus);
      },
      { defer: true },
    ),
  );

  // The tab's chat changed under the popup: an edit or a drag was about the old chat's item, a new item's text is anyone's.
  createEffect(
    on(
      () => props.list,
      () => {
        setEditing(undefined);
        setDrag(undefined);
        setError(undefined);
        if (adding().trim() === "") setDiscarding(false);
        last = undefined;
        queueMicrotask(() => {
          if (document.activeElement === document.body) addField?.focus();
        });
      },
      { defer: true },
    ),
  );

  const add = () => {
    if (saving || adding().trim() === "") return;
    saving = true;
    const text = adding();
    void change({ kind: "add", text }, true).then((saved) => {
      saving = false;
      // Only what was sent goes, never what was typed since.
      if (saved && adding() === text) setAdding("");
      list?.lastElementChild?.scrollIntoView({ block: "nearest" });
    });
  };
  const endEdit = () => {
    const id = editing()?.item.id;
    setEditing(undefined);
    if (id === undefined) return;
    last = { id, at: place, control: "edit" };
    queueMicrotask(refocus);
  };
  const saveEdit = () => {
    const now = editing();
    if (!now || saving) return;
    const text = draft();
    const { id } = now.item;
    if (has(id) && text === now.item.text) {
      endEdit();
      return;
    }
    saving = true;
    void change(
      has(id) ? { kind: "edit", id, text } : { kind: "add", text },
    ).then((saved) => {
      saving = false;
      if (!saved || untrack(editing) !== now) return;
      if (untrack(draft) === text) endEdit();
      // Typed on while it was saved, so the field stays with what is newer.
      else setEditing({ ...now, was: text });
    });
  };

  const dirty = () => {
    const now = editing();
    return adding().trim() !== "" || (now && draft() !== now.was) === true;
  };
  // Escape and the backdrop are easy to hit by accident, so typed text asks first.
  const leave = () => {
    if (discarding()) setDiscarding(false);
    else if (dirty()) setDiscarding(true);
    else props.onClose();
  };

  /** In front of the item whose upper half is below `y`; `null` is the end. */
  const spotAt = (y: number): number | null => {
    const all = [...(list?.querySelectorAll<HTMLElement>("[data-item]") ?? [])];
    const found = all.find((row) => {
      const box = row.getBoundingClientRect();
      return y < box.top + box.height / 2;
    });
    return found ? Number(found.dataset.item) : null;
  };
  /** Whether dropping there changes the order. */
  const moves = (id: number, before: number | null) => {
    const at = props.items.findIndex((item) => item.id === id);
    return before !== id && before !== (props.items[at + 1]?.id ?? null);
  };
  const dragOf = (id: number): TabDragEvents => ({
    move: (_, y) => setDrag({ id, before: spotAt(y) }),
    drop: (_, y) => {
      setDrag(undefined);
      const before = spotAt(y);
      if (moves(id, before)) void change({ kind: "move", id, before });
    },
    cancel: () => {
      setDrag(undefined);
    },
  });
  const markOf = (id: number): Mark | undefined => {
    const now = drag();
    if (!now || !moves(now.id, now.before)) return undefined;
    if (now.before === id) return "before";
    return now.before === null && props.items.at(-1)?.id === id
      ? "after"
      : undefined;
  };

  const ticked = () => props.items.filter((item) => item.done);
  return (
    <Dialog
      titleId="checklist-title"
      title="Checklist"
      class="env-dialog checklist"
      onDismiss={leave}
      onClose={() => {
        props.onClose();
      }}
      focus={(sheet) => sheet.querySelector<HTMLElement>(".check-add input")}
    >
      <Show when={props.off ?? props.notice}>
        {(text) => <Note>{text()}</Note>}
      </Show>
      <Show when={props.off === null}>
        <Show
          when={rows().length > 0}
          fallback={
            <Note>Nothing here yet. Add something, or ask Claude to.</Note>
          }
        >
          <ul
            class="check-list"
            ref={(el) => {
              list = el;
            }}
            onFocusIn={({ target }) => {
              if (!(target instanceof HTMLElement)) return;
              const name = target.dataset.control as Control | undefined;
              const row = target.closest<HTMLElement>("[data-item]");
              if (!name || !row) return;
              const id = Number(row.dataset.item);
              const at = rows().findIndex((item) => item.id === id);
              last = { id, at, control: name };
            }}
            onKeyDown={(event) => {
              const step = moveStep(event);
              const row = event.target.closest<HTMLElement>("[data-item]");
              if (step === undefined || !row) return;
              event.preventDefault();
              const id = Number(row.dataset.item);
              const before = checkNudge(props.items, id, step);
              if (before !== undefined)
                void change({ kind: "move", id, before });
            }}
          >
            <For each={rows()}>
              {(item) => (
                <Show
                  when={editing()?.item.id === item.id}
                  fallback={
                    <ItemRow
                      item={item}
                      mark={markOf(item.id)}
                      dragging={drag()?.id === item.id}
                      drag={dragOf(item.id)}
                      onTick={(done) =>
                        change({ kind: "tick", id: item.id, done })
                      }
                      onEdit={() => {
                        // One field at a time; an unsaved edit is never dropped for another.
                        const now = untrack(editing);
                        if (now && draft() !== now.was) {
                          setError("Save or cancel the item you're editing.");
                          return;
                        }
                        setDraft(item.text);
                        setEditing({ item, was: item.text });
                      }}
                      onRemove={() =>
                        void change({ kind: "remove", id: item.id })
                      }
                    />
                  }
                >
                  <ItemEditor
                    draft={draft()}
                    note={editNote()}
                    onDraft={setDraft}
                    onSave={saveEdit}
                    onCancel={endEdit}
                  />
                </Show>
              )}
            </For>
          </ul>
        </Show>
        <form
          class="check-add"
          onSubmit={(event) => {
            event.preventDefault();
            add();
          }}
        >
          <Input
            aria-label="New item"
            placeholder="Add an item"
            autocomplete="off"
            value={adding()}
            ref={(el) => {
              addField = el;
            }}
            onInput={(event) => setAdding(event.currentTarget.value)}
          />
          <Button type="submit">Add</Button>
        </form>
        <Show when={error()}>
          {(message) => (
            <p class="error" role="alert">
              {message()}
            </p>
          )}
        </Show>
        <Show when={discarding()}>
          <DiscardAsk
            onDiscard={() => {
              props.onClose();
            }}
            onKeep={() => setDiscarding(false)}
          />
        </Show>
        <div class="check-foot">
          <Note role="status">
            {props.items.length === 0
              ? "Claude can see and change this list."
              : `${checkCount(props.items)} ticked. Claude can see and change this list.`}
          </Note>
          <Show when={ticked().length > 0}>
            <Button
              flush
              size="small"
              kind="quiet"
              onClick={() => {
                const ids = ticked().map((item) => item.id);
                void change({ kind: "clear", ids });
              }}
            >
              Clear ticked
            </Button>
          </Show>
        </div>
      </Show>
    </Dialog>
  );
}
