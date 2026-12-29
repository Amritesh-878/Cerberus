import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, test } from "vitest";

import { emptyTypedText } from "./typedText";

let term: Terminal;
let host: HTMLElement;
let sent: string[];
let stop: () => void;

beforeEach(() => {
  host = document.createElement("div");
  document.body.append(host);
  term = new Terminal();
  term.open(host);
  sent = [];
  term.onData((data) => sent.push(data));
  stop = emptyTypedText(term);
});
afterEach(() => {
  stop();
  term.dispose();
  host.remove();
});

const TAKEN = 229;
const field = () => {
  const found = host.querySelector("textarea");
  if (!found) throw new Error("no field");
  return found;
};
const later = () => new Promise((resolve) => setTimeout(resolve, 5));
const taken = () => sent.splice(0).join("");

function press(type: string, key: string, keyCode: number) {
  const event = new KeyboardEvent(type, {
    key,
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperties(event, {
    keyCode: { get: () => keyCode },
    which: { get: () => keyCode },
    charCode: { get: () => (type === "keypress" ? keyCode : 0) },
  });
  field().dispatchEvent(event);
  return event;
}
function input(value: string, data: string, inputType = "insertText") {
  field().value = value;
  field().dispatchEvent(
    new InputEvent("input", { data, inputType, bubbles: true, composed: true }),
  );
}
/** Keys as a browser does them: one that nothing cancelled goes into the field. */
function type(text: string) {
  for (const key of text) {
    const down = press("keydown", key, key.toUpperCase().charCodeAt(0));
    if (
      !down.defaultPrevented &&
      !press("keypress", key, key.charCodeAt(0)).defaultPrevented
    )
      input(field().value + key, key);
    press("keyup", key, key.toUpperCase().charCodeAt(0));
  }
}
const compose = (what: string) =>
  field().dispatchEvent(new CompositionEvent(what, { bubbles: true }));

test("capitals aren't sent again once the system changes the field", async () => {
  type("FIX THE BUG");
  expect(taken()).toBe("FIX THE BUG");
  press("keydown", "Process", TAKEN);
  input(`${field().value.slice(0, -1)}É`, "É");
  await later();
  expect(taken()).toBe("É");
});

test("the spaces between small words aren't sent again", async () => {
  type("one two three four five");
  expect(taken()).toBe("one two three four five");
  // WebKit keeps a last space as U+00A0, and makes it a plain one with the next character.
  field().value = field().value.replace(/ $/, "\u00a0");
  press("keydown", "Process", TAKEN);
  input(`${field().value.replace("\u00a0", " ")}x`, "x");
  await later();
  expect(taken()).toBe("x");
});

test("a composition that ends without a start sends nothing again", async () => {
  type("HELLO THERE");
  await later();
  expect(taken()).toBe("HELLO THERE");
  compose("compositionend");
  await later();
  // Also in the moment a capital is still in the field.
  type("A");
  compose("compositionend");
  await later();
  expect(taken()).toBe("A");
});

test("text put in without a composition is sent once, also after a longer one", async () => {
  compose("compositionstart");
  input("か", "か", "insertCompositionText");
  compose("compositionend");
  compose("compositionstart");
  input("かき", "き", "insertCompositionText");
  compose("compositionend");
  await later();
  expect(taken()).toBe("かき");

  for (const data of ["à", "à"]) {
    press("keydown", "Unidentified", TAKEN);
    const before = new InputEvent("beforeinput", {
      data,
      inputType: "insertFromComposition",
      bubbles: true,
      cancelable: true,
    });
    field().dispatchEvent(before);
    if (!before.defaultPrevented) {
      input(field().value + data, data, "insertFromComposition");
      compose("compositionend");
    }
    await later();
    expect(taken()).toBe("à");
  }
});

test("composed text stays until it is sent, also when keys come at once", async () => {
  type("A");
  press("keydown", "k", TAKEN);
  compose("compositionstart");
  input(`${field().value}k`, "k", "insertCompositionText");
  press("keydown", "a", TAKEN);
  await later();
  const composed = field().value.replace("k", "か");
  input(composed, "か", "insertCompositionText");
  compose("compositionend");
  // Before xterm has read it, as when a Korean syllable ends and the next one starts.
  press("keydown", "Shift", 16);
  compose("compositionstart");
  input(`${composed}き`, "き", "insertCompositionText");
  compose("compositionend");
  await later();
  expect(taken()).toBe("Aかき");
  expect(field().value).toBe("");
  type("b");
  expect(taken()).toBe("b");
});

test("keys an input method takes are sent once, also as the next key comes at once", async () => {
  // Chromium's order: the key, then its text.
  press("keydown", "1", TAKEN);
  press("keydown", "Shift", 16);
  input("1", "1");
  await later();
  expect(taken()).toBe("1");
  press("keyup", "Shift", 16);

  // WebKit's order: the text, then its key.
  input("j", "j");
  press("keydown", "j", TAKEN);
  input(`${field().value}k`, "k");
  press("keydown", "k", TAKEN);
  await later();
  expect(taken()).toBe("jk");
  expect(field().value).toBe("");
});
