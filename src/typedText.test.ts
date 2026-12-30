import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, expect, test } from "vitest";

import { sendTypedText } from "./typedText";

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
  stop = sendTypedText(term);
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
/** Text a browser puts in at the caret, unless the page stops it. */
function insert(data: string, inputType = "insertText") {
  const before = new InputEvent("beforeinput", {
    data,
    inputType,
    bubbles: true,
    cancelable: true,
  });
  field().dispatchEvent(before);
  if (before.defaultPrevented) return false;
  input(field().value + data, data, inputType);
  return true;
}
/** Keys as a browser does them: one that nothing cancelled goes into the field. */
function type(text: string) {
  for (const key of text) {
    const down = press("keydown", key, key.toUpperCase().charCodeAt(0));
    if (
      !down.defaultPrevented &&
      !press("keypress", key, key.charCodeAt(0)).defaultPrevented
    )
      insert(key);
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
    if (insert(data, "insertFromComposition")) compose("compositionend");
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

test("text put in while a composition is still being read keeps its place", async () => {
  compose("compositionstart");
  input("か", "か", "insertCompositionText");
  compose("compositionend");
  press("keydown", "2", TAKEN);
  insert("2");
  await later();
  expect(taken()).toBe("か2");
});

// How WebKit passes on a key that an input method takes: its text first, then the key.
const down = (key: string) => {
  insert(key);
  press("keydown", key, TAKEN);
};
const up = (key: string) => press("keyup", key, key.charCodeAt(0));

test("Caps Lock between capitals neither repeats what came before nor loses what comes next", async () => {
  type("HELLO THERE");
  // An input method opens here and leaves nothing.
  compose("compositionstart");
  compose("compositionend");
  await later();
  type("  HELLO T");
  // A Mac sends no keyup for Caps Lock, and switching the input source can end a composition that isn't there.
  press("keydown", "CapsLock", 20);
  compose("compositionend");
  await later();
  for (const key of "HE") {
    down(key);
    await later();
  }
  up("H");
  up("E");
  for (const key of "RE") {
    down(key);
    await later();
    up(key);
  }
  // xterm alone sends "HELLO THERE  HELLO T  HELLO TRE".
  expect(taken()).toBe("HELLO THERE  HELLO THERE");
});

test("overlapping keys are sent once each, whichever comes first, key or text", async () => {
  down("j");
  up("j");
  down("k");
  up("k");
  await later();
  expect(taken()).toBe("jk");
  for (const key of "jk") {
    press("keydown", key, TAKEN);
    insert(key);
  }
  await later();
  expect(taken()).toBe("jk");
  expect(field().value).toBe("");
});

test("once stopped it leaves the field alone, also what it was about to empty", async () => {
  input("after input", "t");
  stop();
  await later();
  expect(field().value).toBe("after input");

  stop = sendTypedText(term);
  field().value = "";
  press("keydown", "Process", TAKEN);
  field().value = "after a taken key";
  stop();
  await later();
  expect(field().value).toBe("after a taken key");
});
