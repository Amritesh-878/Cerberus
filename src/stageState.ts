import { batch, createEffect, createMemo, createSignal, on } from "solid-js";

import type { AppSetup } from "./appSetup";
import {
  createServicesFeed,
  type ServiceId,
  type ServiceRow,
} from "./services";
import type { SidebarState } from "./sidebarState";
import { dropSide, type Side as Half } from "./split";
import type { StageDrag } from "./tabDrag";
import type { Tabs } from "./tabsState";
import type { TabId } from "./tree";

/** What shares the stage with the shown tab: a service's output, a file the chat wrote, a tab dragged in. */
export function createStageState(
  setup: AppSetup,
  sidebar: SidebarState,
  tabs: Tabs,
) {
  const { shown, split } = tabs;
  // A service's output shown beside the tab on screen, in place of a split of two tabs.
  const services = createServicesFeed();
  const [viewing, setViewing] = createSignal<ServiceId>();
  const [serviceForm, setServiceForm] = createSignal<{
    editing?: ServiceRow;
  }>();
  const viewed = () => {
    const id = viewing();
    return services.view().services.find((s) => s.id === id);
  };
  // A file the shown chat wrote, in the same place as a service's output; one of the two at a time.
  const [fileOpen, setFileOpen] = createSignal<{ tab: TabId; path: string }>();
  const fileShown = () => {
    const file = fileOpen();
    return file && file.tab === shown() ? file : undefined;
  };
  const beside = () =>
    (viewed() !== undefined || fileShown() !== undefined) &&
    shown() !== undefined;
  // A string, since the first service's id is 0 and a keyed Show treats 0 as nothing to show.
  const viewedKey = createMemo(() => {
    const service = viewed();
    return service === undefined ? undefined : String(service.id);
  });
  createEffect(
    on(split.showing, (pair) => {
      if (pair) {
        setViewing(undefined);
        setFileOpen(undefined);
      }
    }),
  );
  // A page such as Settings takes the whole stage, so the output would cover it.
  createEffect(
    on(setup.page, (open) => {
      if (open !== undefined) {
        setViewing(undefined);
        setFileOpen(undefined);
      }
    }),
  );
  createEffect(
    on(viewing, (id) => {
      if (id !== undefined) setFileOpen(undefined);
    }),
  );
  // The pane shows one chat's file, so moving to another tab closes it.
  createEffect(
    on(shown, (id) => {
      if (fileOpen()?.tab !== id) setFileOpen(undefined);
    }),
  );

  let stage: HTMLDivElement | undefined;
  // Set while a tab is dragged out of the sidebar; `side` is the half it would land on if released now.
  const [dropping, setDropping] = createSignal<{ side: Half | undefined }>();
  const overStage = (x: number, y: number) => {
    const area = stage?.getBoundingClientRect();
    return area === undefined ? undefined : dropSide(x, y, area);
  };
  // Read on every move and on the drop, so it follows the tab shown right now.
  const dropInto = (id: TabId) => {
    const into = shown();
    return setup.inSetup() || into === id ? undefined : into;
  };
  // The dragged tab's row, drawn under the pointer while it moves.
  const [ghost, setGhost] = createSignal<{ id: TabId; x: number; y: number }>();
  const endDrag = () => {
    batch(() => {
      setGhost(undefined);
      setDropping(undefined);
    });
  };
  const dragTab = (id: TabId): StageDrag => ({
    move: (x, y, overSidebar) => {
      setGhost({ id, x, y });
      setDropping(
        overSidebar || dropInto(id) === undefined
          ? undefined
          : { side: overStage(x, y) },
      );
    },
    drop: (x, y) => {
      endDrag();
      const side = overStage(x, y);
      if (dropInto(id) !== undefined && side) split.place(id, side);
    },
    cancel: endDrag,
  });

  return {
    services,
    viewing,
    setViewing,
    viewed,
    viewedKey,
    serviceForm,
    setServiceForm,
    fileShown,
    setFileOpen,
    beside,
    openFile: (tab: TabId, path: string) => {
      split.close();
      setViewing(undefined);
      setFileOpen({ tab, path });
      // Over a narrow chat the panel would cover the pane it just opened.
      if (sidebar.panelOver()) setup.panel.toggle();
    },
    onServiceError: (error: unknown) => {
      const id = shown();
      if (id !== undefined) tabs.setAlert(id, String(error));
      else console.error("service:", error);
    },
    setStage: (el: HTMLDivElement) => {
      stage = el;
    },
    stageArea: () => stage?.getBoundingClientRect(),
    dropping,
    ghost,
    dragTab,
  };
}

export type StageState = ReturnType<typeof createStageState>;
