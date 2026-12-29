import { createEffect, createSignal, onCleanup, onMount } from "solid-js";

import {
  setSidebarCollapsed,
  setSidebarWidth,
  setSplitShare,
} from "./accounts";
import type { AppSetup } from "./appSetup";
import type { ProjectId } from "./tree";
import { createSavedWidth } from "./savedWidth";
import {
  panelOverlays,
  RAIL_BELOW,
  RAIL_WIDTH,
  sidebarMode,
} from "./sidebarLayout";
import { SIDEBAR_DEFAULT, SPLIT_DEFAULT } from "./widths";

/** The window's layout: the sidebar open, folded to a rail or a drawer, its width, the split's share. */
export function createSidebarState(setup: AppSetup) {
  const { profiles, changed, panel } = setup;
  const sidebarWidth = createSavedWidth({
    saved: () => profiles()?.sidebarWidth,
    fallback: SIDEBAR_DEFAULT,
    send: setSidebarWidth,
    changed,
  });
  const splitShare = createSavedWidth({
    saved: () => profiles()?.splitShare,
    fallback: SPLIT_DEFAULT,
    send: setSplitShare,
    changed,
  });
  const [drawer, setDrawer] = createSignal(false);
  const [windowWidth, setWindowWidth] = createSignal(innerWidth);
  onMount(() => {
    const onResize = () => setWindowWidth(innerWidth);
    addEventListener("resize", onResize);
    onCleanup(() => {
      removeEventListener("resize", onResize);
    });
  });
  // The click's choice, ahead of the saved profiles while its save is on the way.
  const [collapsedNow, setCollapsedNow] = createSignal<boolean>();
  const collapsed = () =>
    collapsedNow() ?? profiles()?.sidebarCollapsed ?? false;
  // Opened by hand in a window too narrow for the sidebar; never saved.
  const [narrowOpen, setNarrowOpen] = createSignal(false);
  createEffect(() => {
    if (windowWidth() >= RAIL_BELOW) setNarrowOpen(false);
  });
  const mode = () => sidebarMode(windowWidth(), collapsed(), narrowOpen());
  let collapseSaves = 0;
  const setCollapsed = (next: boolean) => {
    if (windowWidth() < RAIL_BELOW) {
      setNarrowOpen(!next);
      return;
    }
    setCollapsedNow(next);
    collapseSaves += 1;
    const mine = collapseSaves;
    setSidebarCollapsed(next)
      .then(changed, (error: unknown) => {
        console.error("sidebar state not saved:", error);
      })
      .finally(() => {
        // Only the latest click lets go, so an earlier save settling cannot flick the sidebar back.
        if (mine === collapseSaves) setCollapsedNow(undefined);
      });
  };
  const toggleSidebar = () => {
    if (mode() === "drawer") setDrawer((open) => !open);
    else setCollapsed(mode() === "open");
  };
  // Kept here, as the numbers of the tabs leave out what a folded project hides.
  const [folded, setFolded] = createSignal<ReadonlySet<ProjectId>>(new Set());
  // Raised on each rail click, so a second click on the same project reveals it again.
  const [revealed, setRevealed] = createSignal<{
    project: ProjectId;
    n: number;
  }>();
  const openProject = (project: ProjectId) => {
    setCollapsed(false);
    setRevealed((now) => ({ project, n: (now?.n ?? 0) + 1 }));
  };
  const sidebarPx = () => {
    const now = mode();
    if (now === "drawer") return 0;
    if (now === "rail") return RAIL_WIDTH;
    return Math.min(sidebarWidth.value(), windowWidth() / 2);
  };
  const panelOver = () =>
    panel.open() &&
    panelOverlays(
      windowWidth(),
      sidebarPx(),
      Math.max(240, Math.min(panel.width(), (windowWidth() * 2) / 5)),
    );
  const railShown = () => mode() === "rail" && !setup.inSetup();

  return {
    sidebarWidth,
    splitShare,
    drawer,
    setDrawer,
    setCollapsed,
    toggleSidebar,
    revealed,
    folded,
    setFolded,
    openProject,
    panelOver,
    railShown,
  };
}

export type SidebarState = ReturnType<typeof createSidebarState>;
