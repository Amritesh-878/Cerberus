import { createMemo, For, Match, Switch } from "solid-js";

import { type Block, type Inline, parseNotes } from "./notesMarkdown";
import { openLink } from "./updates";

function NoteLink(props: { text: string; href: string }) {
  const open = () => {
    openLink(props.href).catch((error: unknown) => {
      console.error("release notes link not opened:", error);
    });
  };
  // No `href`, so nothing can take the window itself to the page.
  return (
    <a
      role="link"
      tabindex="0"
      title={props.href}
      onClick={open}
      onKeyDown={(event) => {
        if (event.key === "Enter" && !event.repeat) open();
      }}
    >
      {props.text}
    </a>
  );
}

function Inlines(props: { of: Inline[] }) {
  return (
    <For each={props.of}>
      {(inline) => {
        switch (inline.kind) {
          case "text":
            return inline.text;
          case "code":
            return <code>{inline.text}</code>;
          case "bold":
            return (
              <strong>
                <Inlines of={inline.inlines} />
              </strong>
            );
          case "link":
            return <NoteLink text={inline.text} href={inline.href} />;
        }
      }}
    </For>
  );
}

function List(props: { list: Extract<Block, { kind: "list" }> }) {
  const items = () => (
    <For each={props.list.items}>
      {(item) => (
        <li style={{ "margin-left": `${String(item.depth * 18)}px` }}>
          <Inlines of={item.inlines} />
        </li>
      )}
    </For>
  );
  return (
    <Switch fallback={<ul>{items()}</ul>}>
      <Match when={props.list.ordered}>
        <ol>{items()}</ol>
      </Match>
    </Switch>
  );
}

/** The notes as text elements; HTML in them is never read as HTML. */
export function ReleaseNotes(props: { markdown: string; label: string }) {
  const blocks = createMemo(() => parseNotes(props.markdown));
  return (
    <div
      class="update-notes"
      role="region"
      aria-label={props.label}
      tabindex="0"
    >
      <For each={blocks()}>
        {(block) => {
          switch (block.kind) {
            case "heading":
              return (
                <h4>
                  <Inlines of={block.inlines} />
                </h4>
              );
            case "paragraph":
              return (
                <p>
                  <Inlines of={block.inlines} />
                </p>
              );
            case "list":
              return <List list={block} />;
            case "code":
              return (
                <pre>
                  <code>{block.text}</code>
                </pre>
              );
          }
        }}
      </For>
    </div>
  );
}
