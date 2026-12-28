import { createEffect, createSignal, on, onCleanup, Show } from "solid-js";

import { Note } from "./ui/Form";

/** A word under a text box when it holds more than it shows. */
export function LongText(props: {
  box: HTMLTextAreaElement | undefined;
  text: string;
  /** Sizes the box to its text first. */
  fit?: (box: HTMLTextAreaElement) => void;
}) {
  const [more, setMore] = createSignal(false);
  const look = () => {
    if (!props.box) return;
    props.fit?.(props.box);
    setMore(props.box.scrollHeight > props.box.clientHeight + 1);
  };
  createEffect(
    on(
      () => [props.box, props.text],
      () => {
        // Measured once it is on the page.
        queueMicrotask(look);
      },
    ),
  );
  createEffect(() => {
    if (!props.box) return;
    // Also when the window changes or the user drags its corner.
    const sizes = new ResizeObserver(look);
    sizes.observe(props.box);
    onCleanup(() => {
      sizes.disconnect();
    });
  });
  return (
    <Show when={more()}>
      <Note>It's longer than this box. Scroll in it to read the rest.</Note>
    </Show>
  );
}
