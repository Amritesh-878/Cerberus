import { batch, createEffect, createMemo, createSignal, on } from "solid-js";

import type { Account, AccountId } from "./accounts";
import { sameFolder } from "./folders";
import type { AppSetup } from "./appSetup";
import { cleared, type LiveState } from "./board";
import { continueOnAccount, tabHasChat } from "./carry";
import { newChat } from "./chatFile";
import {
  createLiveFeed,
  dismissWarning,
  type LiveWarning,
  warningText,
} from "./live";
import { AFTER_LIMIT, type LimitHit, limitOffers, LimitQueue } from "./limits";
import { sendWarning } from "./notify";
import type { Prefills } from "./startTask";
import type { Tabs } from "./tabsState";
import { shellAccount } from "./tab";
import { moveToAccount, type TabId } from "./tree";

/** The limit and low-limit popups, and moving a chat to another account from them or from a menu. */
export function createLimitMoves(
  setup: AppSetup,
  tabs: Tabs,
  prefills: Prefills,
) {
  const { tree, setTree, tabById, runOf, setRun, select, shown } = tabs;
  // Low-limit warnings whose popup waits for its tab to be shown; the core warns once per account per window.
  const [warnWaiting, setWarnWaiting] = createSignal<readonly LiveWarning[]>(
    [],
  );
  const waitWarning = (warning: LiveWarning) => {
    setWarnWaiting((all) => [
      ...all.filter((w) => w.account !== warning.account),
      warning,
    ]);
  };
  const warnDone = (account: AccountId) => {
    setWarnWaiting((all) => all.filter((w) => w.account !== account));
  };
  const { view: live, rows: liveRows } = createLiveFeed(
    (warning) => {
      waitWarning(warning);
      // The popup is over that tab already, unless the window is behind another.
      const seen = shown() === warning.tab && tabs.windowFocused();
      if (!setup.alertsSetting.on() || seen) return;
      const name =
        setup.profiles()?.accounts.find((a) => a.id === warning.account)
          ?.name ?? "An account";
      sendWarning(
        { title: "Usage limit", body: warningText(name, warning) },
        warning.tab,
      );
    },
    (warning) => {
      // Antigravity has one login, so there is nowhere to move: the bar and this say it, and no popup asks.
      const seen = shown() === warning.tab && tabs.windowFocused();
      if (!setup.alertsSetting.on() || seen) return;
      sendWarning(
        { title: "Usage limit", body: warningText("Antigravity", warning) },
        warning.tab,
      );
    },
  );

  // The account each moving tab's chat is going to, shown on its row and pane until it restarts.
  const [moving, setMoving] = createSignal<ReadonlyMap<TabId, string>>(
    new Map(),
  );
  const setMovingTab = (id: TabId, to: string | undefined) => {
    setMoving((all) => {
      const next = new Map(all);
      if (to === undefined) next.delete(id);
      else next.set(id, to);
      return next;
    });
  };
  // Why a chat could not move, shown as a popup so it is never missed.
  const [moveFailed, setMoveFailed] = createSignal<{
    account: string;
    reason: string;
  }>();
  // A tab with no chat to carry just starts again on the account picked.
  const restartOn = (id: TabId, account: Account) => {
    batch(() => {
      tabs.hands.handBack(id);
      setTree(moveToAccount(tree(), id, account));
      setRun(id, runOf(id) + 1);
    });
  };
  // `afterLimit` types `continue` after the limit popup or banner, never sent, and `quiet` keeps one of a removal's moves from jumping or reporting.
  const continueOn = (
    id: TabId,
    account: Account,
    afterLimit = false,
    quiet = false,
  ): Promise<boolean> => {
    if (moving().has(id) || tabs.comingBack().has(id))
      return Promise.resolve(false);
    setMovingTab(id, account.name);
    const initialRun = runOf(id);
    // The pane stays, paused, so the chat resumes in the same terminal with its scroll kept.
    batch(() => {
      tabs.setBoard((b) => cleared(b, id));
      tabs.setAlert(id, undefined);
      if (!quiet) select(id);
    });
    const restart = () => {
      batch(() => {
        setMovingTab(id, undefined);
        setRun(id, initialRun + 1);
      });
    };
    return continueOnAccount(id, account.id).then(
      () => {
        tabs.hands.handBack(id);
        setTree(moveToAccount(tree(), id, account));
        tabs.markEnded(id, false);
        if (afterLimit) prefills.set(id, AFTER_LIMIT);
        restart();
        return true;
      },
      async (error: unknown) => {
        tabs.hands.handBack(id);
        // Asked only now, as the move has stopped the tab and its last message is saved.
        const leaving = quiet || tabs.onRemoved(id);
        if (leaving && !(await tabHasChat(id).catch(() => true))) {
          // Clears an ended mark kept without a chat, which would start the shell instead.
          await newChat(id).catch(() => undefined);
          batch(() => {
            tabs.markEnded(id, false);
            setMovingTab(id, undefined);
            restartOn(id, account);
          });
          return true;
        }
        if (!quiet)
          setMoveFailed({ account: account.name, reason: String(error) });
        restart();
        return false;
      },
    );
  };
  // Every tab on `from` goes to `to` before `from` is removed: one folder re-points, a chat moves, a tab with no chat starts there.
  const moveTabsOff = async (from: AccountId, to: Account) => {
    const source = setup.profiles()?.accounts.find((a) => a.id === from);
    const ids = tree()
      .tabs.filter((t) => shellAccount(t.launch)?.id === from)
      .map((t) => t.id);
    const stayed: string[] = [];
    for (const id of ids) {
      // A tab already moving finishes its own move.
      if (!tabById(id) || moving().has(id)) continue;
      if (source && sameFolder(source.configDir, to.configDir)) {
        setTree(moveToAccount(tree(), id, to));
        continue;
      }
      // The move stops a chat typed in the tab, so one with nothing to resume gives way to the tab's own.
      tabs.hands.handBack(id);
      const tab = tabById(id);
      if (!tab) continue;
      if (tab.launch.program === "agy" && !tabs.ended().has(id)) {
        // Its chat has no account and runs on; only the shell after it moves.
        setTree(moveToAccount(tree(), id, to));
        tabs.hands.shellMoved(id);
      } else if (tab.launch.program !== "claude") {
        restartOn(id, to);
      } else if (!(await continueOn(id, to, false, true))) {
        stayed.push(tab.title);
      }
    }
    // A chat that couldn't move stays saved on its tab, which offers the move again once its account is gone.
    if (stayed.length > 0) {
      setMoveFailed({
        account: to.name,
        reason: `${stayed.join(", ")} couldn't move`,
      });
    }
  };

  // Each chat's limit popup, once per limit window, one shown at a time.
  const limits = new LimitQueue();
  const [limitShown, setLimitShown] = createSignal<LimitHit>();
  const queueLimit = (hit: LimitHit) => {
    // A full meter still names the tab that reported it, though its chat has moved to another account since.
    if (tabById(hit.tab)?.launch.account?.id !== hit.account) return;
    if (limits.hit(hit)) setLimitShown(limits.first());
  };
  // Each chat's latest state report, so an offers answer that arrives after a newer one is dropped.
  const limitAsks = new Map<TabId, number>();
  tabs.whenClosed((id) => {
    limits.forget(id);
    limitAsks.delete(id);
    setLimitShown(limits.first());
  });
  // The limit clock's record, for a chat that hit its limit before any meter said so.
  const limitReported = (id: TabId, state: LiveState) => {
    const ask = (limitAsks.get(id) ?? 0) + 1;
    limitAsks.set(id, ask);
    if (state.state !== "limited") {
      limits.cleared(id);
      setLimitShown(limits.first());
      return;
    }
    const account = tabById(id)?.launch.account?.id;
    if (account === undefined) return;
    const asOf = Date.now();
    limitOffers(account).then(
      (offers) => {
        const current =
          limitAsks.get(id) === ask &&
          tabById(id)?.launch.account?.id === account;
        if (!current) return;
        queueLimit({
          tab: id,
          account,
          resetsAt: state.resetsAt,
          offers,
          source: "clock",
          asOf,
        });
      },
      (error: unknown) => {
        console.error("could not read where the chat can go:", error);
      },
    );
  };
  // A meter's 5-hour window at 100% is a hit too; its warning already names the tab and the offers.
  createEffect(
    on(
      () => live().warnings,
      (warnings) => {
        for (const w of warnings.filter((w) => w.used >= 100)) {
          queueLimit({
            tab: w.tab,
            account: w.account,
            resetsAt: w.resetsAt,
            offers: w.offers,
            source: "meter",
            asOf: w.asOf,
          });
        }
      },
    ),
  );
  // A newer reading below the line, a reset or a dismissal ends a warning in the core, and its popup with it.
  createEffect(
    on(
      () => live().warnings,
      (now, before: readonly LiveWarning[] = []) => {
        for (const { account } of before)
          if (!now.some((w) => w.account === account)) warnDone(account);
      },
    ),
  );
  // The low-limit popup over the shown tab, with the core's latest numbers; a full window has the limit popup instead.
  const warnShown = createMemo(() => {
    const id = shown();
    // Behind another window it would open unseen, so it waits for the focus too.
    if (id === undefined || limitShown() !== undefined || !tabs.windowFocused())
      return undefined;
    if (moving().has(id)) return undefined;
    // A warning names an account; a tab moved off it since has nothing to move away from.
    const account = tabById(id)?.launch.account?.id;
    const waiting = warnWaiting().find((w) => w.account === account);
    if (!waiting) return undefined;
    // The core hands the warning to another tab on the account when its own moves or closes.
    const now =
      live().warnings.find((w) => w.account === waiting.account) ?? waiting;
    if (now.tab !== id) return undefined;
    return now.used < 100 && now.resetsAt > Date.now() / 1000 ? now : undefined;
  });

  return {
    live,
    liveRows,
    waitWarning,
    warnDone,
    warnShown,
    // Dismissed for the rest of its window: its popup and its bar both go.
    endWarning: (account: AccountId) => {
      warnDone(account);
      dismissWarning(account).catch((error: unknown) => {
        console.error("could not dismiss the warning:", error);
      });
    },
    moving,
    moveFailed,
    setMoveFailed,
    continueOn,
    // A removed account's tab: its chat moves, or a shell starts again on the account picked.
    moveRemoved: (id: TabId, to: Account) => {
      if (tabById(id)?.launch.program === "claude") void continueOn(id, to);
      else restartOn(id, to);
    },
    moveTabsOff,
    limitShown,
    limitDone: () => {
      limits.done();
      setLimitShown(limits.first());
    },
    limitReported,
  };
}

export type LimitMoves = ReturnType<typeof createLimitMoves>;
