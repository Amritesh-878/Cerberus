import { expect, test } from "vitest";

import { resetText } from "./board";
import type { Segment } from "./live";
import { readingsNote, usageRow, usageRowTitle, weekReset } from "./usageRows";

const NOW = 1_000_000;
const HOUR = 3600;
const DAY = 86_400;

function segment(set: Partial<Segment>): Segment {
  return {
    account: 1,
    used: null,
    resetsAt: null,
    asOf: null,
    lastReading: null,
    silent: false,
    ...set,
  };
}

test("each percent turns amber at the warning line and red at 100", () => {
  const at = (used: number) =>
    usageRow(
      segment({ used, resetsAt: NOW + HOUR }),
      segment({ used: 10, resetsAt: NOW + 3 * DAY }),
      NOW,
      85,
    );
  const level = (used: number) => {
    const row = at(used);
    return row.kind === "read" ? row.fiveHour?.level : undefined;
  };
  expect(level(84.4)).toBe("ok");
  expect(level(85)).toBe("warn");
  expect(level(99.6)).toBe("warn");
  expect(level(100)).toBe("full");
  expect(at(84.4)).toMatchObject({
    kind: "read",
    fiveHour: { text: "84%" },
    weekly: { text: "10%", level: "ok" },
  });
});

test("the Resets column is the 5-hour reset alone, even when the weekly one comes sooner", () => {
  // A weekly reset beside "Weekly 27%" read as that window's time, so the column never shows it.
  const row = usageRow(
    segment({ used: 20, resetsAt: NOW + 2 * HOUR }),
    segment({ used: 30, resetsAt: NOW + HOUR }),
    NOW,
    85,
  );
  expect(row).toMatchObject({
    kind: "read",
    resets: resetText(NOW + 2 * HOUR),
    readAt: null,
    stale: false,
  });

  // With no 5-hour reading there is no 5-hour reset to show.
  const weekly = usageRow(
    segment({}),
    segment({ used: 30, resetsAt: NOW + 3 * DAY }),
    NOW,
    85,
  );
  expect(weekly).toMatchObject({ kind: "read", fiveHour: null, resets: "" });
  expect(weekReset(NOW + 3 * DAY, "en-US")).toBe(
    `${new Date((NOW + 3 * DAY) * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${resetText(NOW + 3 * DAY, "en-US")}`,
  );
});

test("a silent plan, no reading yet, no reading since and a reading's age each read plainly", () => {
  expect(usageRow(segment({ silent: true }), segment({}), NOW, 85)).toEqual({
    kind: "silent",
  });
  expect(usageRow(segment({}), segment({}), NOW, 85)).toEqual({
    kind: "unread",
    text: "no reading yet",
  });
  expect(usageRow(undefined, undefined, NOW, 85)).toEqual({
    kind: "unread",
    text: "no reading yet",
  });
  const lastReading = (NOW - HOUR) * 1000;
  // A reading past its reset is no reading.
  const past = segment({ used: 70, resetsAt: NOW - 60, lastReading });
  expect(usageRow(past, segment({ lastReading }), NOW, 85)).toEqual({
    kind: "unread",
    text: `no reading since ${resetText(NOW - HOUR)}`,
  });
  const read = (at: number, kept = false) =>
    usageRow(
      segment({
        used: 5,
        resetsAt: NOW + HOUR,
        lastReading: at * 1000,
        asOf: kept ? at * 1000 : null,
      }),
      segment({}),
      NOW,
      85,
    );
  // Every row says when its reading came; one older than 15 minutes dims, kept from before a restart or not.
  expect(read(NOW - 60)).toMatchObject({
    readAt: resetText(NOW - 60),
    stale: false,
  });
  expect(read(NOW - 600, true)).toMatchObject({
    readAt: resetText(NOW - 600),
    stale: false,
  });
  expect(read(NOW - 15 * 60)).toMatchObject({ stale: false });
  expect(read(NOW - 15 * 60 - 1)).toMatchObject({
    readAt: resetText(NOW - 15 * 60 - 1),
    stale: true,
  });
});

test("a row's time is its newer window's, since one status line carries both", () => {
  const row = usageRow(
    segment({
      used: 5,
      resetsAt: NOW + HOUR,
      lastReading: (NOW - HOUR) * 1000,
    }),
    segment({ used: 9, resetsAt: NOW + DAY, lastReading: (NOW - 60) * 1000 }),
    NOW,
    85,
  );
  expect(row).toMatchObject({ readAt: resetText(NOW - 60), stale: false });
});

test("the row's title gives each window in full", () => {
  const five = segment({ used: 24, resetsAt: NOW + 2 * HOUR + 600 });
  expect(usageRowTitle("work", five, segment({}), NOW)).toBe(
    `work\n5-hour: 24% · resets ${resetText(NOW + 2 * HOUR + 600)}, in 2h 10m\nWeekly: no reading`,
  );
  // The weekly reset goes in the title with its date, since the row has no room for it.
  const week = segment({ used: 27, resetsAt: NOW + 3 * DAY });
  expect(usageRowTitle("work", five, week, NOW)).toBe(
    `work\n5-hour: 24% · resets ${resetText(NOW + 2 * HOUR + 600)}, in 2h 10m\nWeekly: 27% · resets ${weekReset(NOW + 3 * DAY)}, in 3d 0h`,
  );
  expect(usageRowTitle("keys", segment({ silent: true }), undefined, NOW)).toBe(
    "keys: this plan doesn't report usage",
  );
  expect(usageRowTitle("new", segment({}), segment({}), NOW)).toBe(
    "new: no reading yet",
  );
  const at = (s: number) =>
    segment({ used: 24, resetsAt: NOW + HOUR, lastReading: s * 1000 });
  expect(usageRowTitle("work", at(NOW - 60), undefined, NOW)).toMatch(
    new RegExp(`\nas of ${resetText(NOW - 60)}$`),
  );
  expect(usageRowTitle("work", at(NOW - HOUR), undefined, NOW)).toMatch(
    new RegExp(`\nlast reading ${resetText(NOW - HOUR)}$`),
  );
});

test("the line under the rows gives every row's time and how old the dimmed ones are", () => {
  const read = (account: number, at: number) =>
    segment({ account, used: 5, resetsAt: NOW + HOUR, lastReading: at * 1000 });
  const pool = (fiveHour: Segment[]) => ({ fiveHour, sevenDay: [] });
  const accounts = [{ id: 1 }, { id: 2 }, { id: 3 }];
  const fresh = NOW - 60;
  const later = NOW - 30;
  const old = NOW - HOUR;
  expect(readingsNote(accounts, pool([]), NOW)).toBeUndefined();
  expect(readingsNote(accounts, pool([read(1, fresh)]), NOW)).toBe(
    `As of ${resetText(fresh)}`,
  );
  expect(
    readingsNote(accounts, pool([read(2, later), read(1, fresh)]), NOW),
  ).toBe(`As of ${resetText(fresh)} to ${resetText(later)}`);
  expect(
    readingsNote(accounts, pool([read(1, fresh), read(2, old)]), NOW),
  ).toBe(`As of ${resetText(fresh)} · dimmed: last reading ${resetText(old)}`);
  expect(readingsNote(accounts, pool([read(2, old)]), NOW)).toBe(
    `Dimmed rows: last reading ${resetText(old)}`,
  );
  expect(
    readingsNote(
      accounts,
      pool([read(1, old), read(2, old - HOUR), read(3, fresh)]),
      NOW,
    ),
  ).toBe(`As of ${resetText(fresh)} · dimmed: over 15 min old`);
});
