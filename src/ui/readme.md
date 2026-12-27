# Shared components

New UI uses these. A screen's own rules in `src/index.css` only place them; sizes, spacing and colours are the variables at the top of `ui.css`.

| Need | Use |
|---|---|
| A button with words | `Button`: `primary` for the one main action, `secondary` (the default), `quiet` with no box, `danger` for removing something. `small` in cards, bars and rows. `aria-pressed` makes it a choice |
| A button with only an icon | `IconButton`, `boxed` for a row's own buttons |
| A line of a menu, the line between groups | `MenuItem`, `MenuLine` |
| A modal and its answers | `Dialog`, `DialogActions`: the title, Escape, Tab and the focus are done |
| A question inside a list, card or form | `Ask`, with `Actions` for its buttons |
| A line across the top of a pane | `NoteBar` |
| Words that show or hide what is under them | `Fold` |
| A dialog's field, a small explaining line | `Field`, `Note` |
| What a chat or task is doing | `StatusMark` |
| A card in the right panel and its lines | `Card` and `Row`, in `src/Cards.tsx` |

Make a new component when the same thing is needed a third time.

Read `props.children` once: each read makes the elements again, so `<Show when={props.children}>` draws them twice.
