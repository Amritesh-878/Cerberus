# Shared components

New UI uses these. A screen's own rules in `src/index.css` only place them; sizes, spacing and colours are the variables at the top of `ui.css`.

| Need | Use |
|---|---|
| A button with words | `Button`: `primary` for the one main action, `secondary` (the default), `quiet` with no box, `danger` for removing something. `small` in cards, bars and rows. `aria-pressed` makes it a choice |
| A button with only an icon | `IconButton`, `boxed` for a row's own buttons |
| A quiet button or an X that ends a line | `flush`, so its words or its X end where the buttons above and below do |
| A word or two to press inside a row | `Chip`: `quiet` for a choice of a few with `aria-pressed`, `part` for the same as one joined switch inside `chip-parts`, `pill` for a filter that a second press takes off, `key` for a shortcut's keys |
| A menu over the window, or under a row of the panel | `Menu`, `RowMenu`: the place, the focus, Tab, Escape and the arrows are done |
| A line of a menu, the line between groups | `MenuItem`, `MenuLine` |
| Another box beside what opened it | `Popover`, which `Menu` is made of |
| A modal and its answers | `Dialog`, `DialogActions`: the title, Escape, Tab and the focus are done |
| A question inside a list, card or form | `Ask`, with `Actions` for its buttons |
| A line across the top of a pane | `NoteBar` |
| Words that show or hide what is under them | `Fold` |
| A field and its name | `Field` with an `Input`, `Select` or `TextArea`. `Field`, `Input` and `Select` take `page` on a page such as Settings |
| A small explaining line, one on a page | `Note`, `Hint` |
| A name that may be too long | the class `cut` on its own element: one line that ends in dots |
| What a chat or task is doing | `StatusMark` |
| A card in the right panel and its lines | `Card` and `Row`, in `src/Cards.tsx` |

Sizes come from the variables: spaces in steps of 4px with halves up to 12, heights of 22, 26, 30 and 34, corners of 4, 6 and 10 or round.

In a dialog, card, menu or Settings block, the title, the words and the first icons start at one edge, and the buttons and last icons end at one, within 1px. Icons are drawn about 2px inside their own square, so measure what is drawn, not the box.

Make a new component when the same thing is needed a third time.

Read `props.children` once: each read makes the elements again, so `<Show when={props.children}>` draws them twice.
