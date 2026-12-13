import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test, vi } from "vitest";

import { outputBytes, PtySession, settledResize, type Size } from "./pty";

const SPEC = { program: "cmd.exe", args: [], cwd: null, account: 2 };
const SIZE = { cols: 80, rows: 24 };
const HANDLERS = { output: () => undefined, exit: () => undefined };

interface Call {
  cmd: string;
  args: unknown;
}

/** Mocks the core so `pty_spawn` resolves only when `start` is called; `pty_write` can hang. */
function mockCore(options: { writesHang?: boolean } = {}): {
  calls: Call[];
  start: (result: number | Error) => void;
} {
  const calls: Call[] = [];
  let settle: (result: number | Error) => void = () => undefined;
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd === "pty_write" && options.writesHang)
      return new Promise(() => undefined);
    if (cmd !== "pty_spawn") return null;
    return new Promise((resolve, reject) => {
      settle = (result) => {
        if (result instanceof Error) reject(result);
        else resolve({ id: result, resume: "new" });
      };
    });
  });
  return {
    calls,
    start: (result) => {
      settle(result);
    },
  };
}

async function settled(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

afterEach(() => {
  clearMocks();
});

test("input typed before the program starts reaches it afterwards, in order", async () => {
  const core = mockCore();
  const session = new PtySession(SPEC, SIZE, HANDLERS);

  session.write("a");
  session.resize({ cols: 100, rows: 30 });
  session.write("b");
  await settled();
  expect(core.calls.map((c) => c.cmd)).toEqual(["pty_spawn"]);

  core.start(7);
  await settled();

  expect(core.calls.slice(1)).toEqual([
    { cmd: "pty_write", args: { id: 7, data: "a" } },
    { cmd: "pty_resize", args: { id: 7, cols: 100, rows: 30 } },
    { cmd: "pty_write", args: { id: 7, data: "b" } },
  ]);
});

test("spawn sends the program, its size and its account apart", async () => {
  const core = mockCore();
  new PtySession(SPEC, SIZE, HANDLERS);
  await settled();

  expect(core.calls[0]?.args).toMatchObject({
    request: { program: "cmd.exe", args: [], cwd: null, ...SIZE },
    account: 2,
  });
  expect(core.calls[0]?.args).not.toHaveProperty("request.account");
});

test("a tab closed while starting still kills its program", async () => {
  const core = mockCore();
  const session = new PtySession(SPEC, SIZE, HANDLERS);

  session.kill();
  session.write("late");
  core.start(3);
  await settled();

  expect(core.calls.slice(1)).toEqual([{ cmd: "pty_kill", args: { id: 3 } }]);
});

test("nothing is sent after the program failed to start", async () => {
  const core = mockCore();
  const session = new PtySession(SPEC, SIZE, HANDLERS);
  const failure = session.started.catch((error: unknown) => error);

  core.start(new Error("program not found: cmd.exe"));
  expect(await failure).toBeInstanceOf(Error);
  session.write("x");
  session.kill();
  await settled();

  expect(core.calls.map((c) => c.cmd)).toEqual(["pty_spawn"]);
});

test("a state report after the exit is dropped, so an ended tab stays done", async () => {
  const core = mockCore();
  const states: unknown[] = [];
  new PtySession(SPEC, SIZE, {
    ...HANDLERS,
    state: (state) => states.push(state),
  });
  core.start(8);
  await settled();
  const channel = core.calls[0]?.args as { events: { id: number } };
  // The mocked core delivers channel messages through the callback the channel registered.
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void };
    }
  ).__TAURI_INTERNALS__;

  internals.runCallback(channel.events.id, {
    index: 0,
    message: { state: "working" },
  });
  internals.runCallback(channel.events.id, {
    index: 1,
    message: { exitCode: 0 },
  });
  internals.runCallback(channel.events.id, {
    index: 2,
    message: { state: "idle" },
  });

  expect(states).toEqual([{ state: "working" }]);
});

function channelOf(core: { calls: Call[] }): (message: unknown) => void {
  const channel = core.calls[0]?.args as { events: { id: number } };
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void };
    }
  ).__TAURI_INTERNALS__;
  let index = 0;
  return (message) => {
    internals.runCallback(channel.events.id, { index: index++, message });
  };
}

test("output as a plain array or a typed array is output, never an exit", async () => {
  const core = mockCore();
  const output: number[][] = [];
  const exits: unknown[] = [];
  const session = new PtySession(SPEC, SIZE, {
    output: (bytes) => output.push([...bytes]),
    exit: (code) => exits.push(code),
  });
  core.start(5);
  await settled();
  const send = channelOf(core);

  send([104, 105]);
  send(new Uint8Array([33]));
  send({ unknown: true });
  await settled();

  expect(output).toEqual([[104, 105], [33]]);
  expect(exits).toEqual([]);
  // Still running, so closing the tab still ends it.
  session.kill();
  await settled();
  expect(core.calls.filter((c) => c.cmd === "pty_kill")).toEqual([
    { cmd: "pty_kill", args: { id: 5 } },
  ]);
});

test("a lost connection is reported, and kill still ends the program", async () => {
  const core = mockCore();
  let lost = 0;
  const states: unknown[] = [];
  const session = new PtySession(SPEC, SIZE, {
    ...HANDLERS,
    lost: () => lost++,
    state: (state) => states.push(state),
  });
  core.start(6);
  await settled();

  const send = channelOf(core);
  send({ lost: true });
  send({ lost: true });
  send({ state: "working" });
  session.kill();
  session.kill();
  await settled();

  expect(lost).toBe(1);
  expect(states).toEqual([]);
  expect(core.calls.filter((c) => c.cmd === "pty_kill")).toHaveLength(1);
});

test("kill after the core reported the exit sends nothing", async () => {
  const core = mockCore();
  const session = new PtySession(SPEC, SIZE, HANDLERS);
  core.start(7);
  await settled();

  channelOf(core)({ exitCode: null });
  session.kill();
  await settled();

  expect(core.calls.map((c) => c.cmd)).toEqual(["pty_spawn"]);
});

test("outputBytes reads every form output arrives in, and nothing else", () => {
  expect(outputBytes(new Uint8Array([1, 2]).buffer)).toEqual(
    new Uint8Array([1, 2]),
  );
  expect(outputBytes(new Uint8Array([0, 3, 4]).subarray(1))).toEqual(
    new Uint8Array([3, 4]),
  );
  expect(outputBytes([5, 6])).toEqual(new Uint8Array([5, 6]));
  expect(outputBytes({ exitCode: 0 })).toBeUndefined();
  expect(outputBytes(["a"])).toBeUndefined();
});

test("drawn output is acked in batches", async () => {
  const core = mockCore();
  const session = new PtySession(SPEC, SIZE, HANDLERS);
  core.start(4);

  session.drawn(40 * 1024);
  await settled();
  expect(core.calls.filter((c) => c.cmd === "pty_ack")).toEqual([]);

  session.drawn(30 * 1024);
  await settled();
  expect(core.calls.filter((c) => c.cmd === "pty_ack")).toEqual([
    { cmd: "pty_ack", args: { id: 4, bytes: 70 * 1024 } },
  ]);
});

test("an ack is not held back by a write the program is not reading", async () => {
  const core = mockCore({ writesHang: true });
  const session = new PtySession(SPEC, SIZE, HANDLERS);
  core.start(5);

  session.write("stuck");
  await settled();
  session.drawn(64 * 1024);
  await settled();

  expect(core.calls.map((c) => c.cmd)).toEqual([
    "pty_spawn",
    "pty_write",
    "pty_ack",
  ]);
});

test("kill is not held back by a write the program is not reading", async () => {
  const core = mockCore({ writesHang: true });
  const session = new PtySession(SPEC, SIZE, HANDLERS);
  core.start(6);

  session.write("stuck");
  await settled();
  session.kill();
  await settled();

  expect(core.calls.map((c) => c.cmd)).toEqual([
    "pty_spawn",
    "pty_write",
    "pty_kill",
  ]);
});

test("a run of resizes reaches the program once, at the settled size", () => {
  vi.useFakeTimers();
  try {
    const sent: Size[] = [];
    const resizer = settledResize((size) => sent.push(size), 120);
    resizer.started(SIZE);

    for (let cols = 79; cols >= 60; cols -= 1) {
      resizer.call({ cols, rows: 24 });
      vi.advanceTimersByTime(30);
    }
    expect(sent).toEqual([]);
    vi.advanceTimersByTime(120);
    expect(sent).toEqual([{ cols: 60, rows: 24 }]);

    // Dragged away and back: the program already has this size, so it is not told again.
    resizer.call({ cols: 70, rows: 24 });
    resizer.call({ cols: 60, rows: 24 });
    vi.advanceTimersByTime(120);
    expect(sent).toHaveLength(1);

    resizer.call({ cols: 100, rows: 30 });
    resizer.cancel();
    vi.advanceTimersByTime(120);
    expect(sent).toHaveLength(1);
  } finally {
    vi.useRealTimers();
  }
});

test("a restarted program's own start size is not sent again", () => {
  vi.useFakeTimers();
  try {
    const sent: Size[] = [];
    const resizer = settledResize((size) => sent.push(size), 120);
    resizer.started(SIZE);

    resizer.call({ cols: 100, rows: 30 });
    resizer.started({ cols: 100, rows: 30 });
    vi.advanceTimersByTime(120);

    expect(sent).toEqual([]);
  } finally {
    vi.useRealTimers();
  }
});
