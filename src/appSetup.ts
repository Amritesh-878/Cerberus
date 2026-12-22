import { createResource, createSignal, untrack } from "solid-js";

import {
  isNewer,
  loadProfiles,
  type Profiles,
  resetProfiles,
  type Unread,
  unread,
} from "./accounts";
import { createAlertsSetting } from "./alerting";
import { createPanelState } from "./panelPrefs";
import { listPrograms } from "./pty";
import { createStatuses } from "./statuses";
import type { Step } from "./steps";

export type Page = "walkthrough" | "accounts";

/** The saved profiles, the installed programs and which page covers the stage. */
export function createAppSetup() {
  const [page, setPage] = createSignal<Page>();
  // The step the walkthrough opens at, set when the start page sends the user to what is missing.
  const [setupFrom, setSetupFrom] = createSignal<Step>("install");
  // A setup tab opened from a page shows over it, so the page keeps its place underneath.
  const [overPage, setOverPage] = createSignal(false);
  // Setup is left only by its own Finish or Skip, so no click, key or request elsewhere ends it by mistake.
  const inSetup = () => page() === "walkthrough";
  const showPage = (next: Page | undefined) => {
    if (untrack(inSetup) && next !== "walkthrough") return;
    setPage(next);
    setOverPage(false);
  };
  const endSetup = () => {
    setPage(undefined);
    setOverPage(false);
  };
  // Signals, not a resource: an errored resource keeps throwing after a fresh value is set.
  const [profiles, setProfiles] = createSignal<Profiles>();
  const [loadError, setLoadError] = createSignal<Unread>();
  const loaded = (fresh: Profiles) => {
    if (fresh.setup !== null) {
      setSetupFrom(fresh.setup);
      showPage("walkthrough");
    }
    setLoadError(undefined);
    setProfiles(fresh);
  };
  const changed = (fresh: Profiles) => {
    if (isNewer(fresh, untrack(profiles))) setProfiles(fresh);
  };
  const fail = (error: unknown) => {
    setLoadError(unread(error));
  };
  const readProfiles = () => {
    loadProfiles().then(loaded, fail);
  };
  readProfiles();
  const alertsSetting = createAlertsSetting(profiles, changed);
  const panel = createPanelState(profiles, changed);
  const [programs, { refetch }] = createResource(listPrograms);
  // Solid types a resource error as `any`.
  const programsError = (): unknown => programs.error;
  // An errored resource throws on `latest`, which would blank the page that should show the error.
  const programList = () =>
    programs.state === "errored" ? undefined : programs.latest;

  return {
    page,
    showPage,
    endSetup,
    inSetup,
    setupFrom,
    setSetupFrom,
    overPage,
    setOverPage,
    profiles,
    loadError,
    changed,
    readProfiles,
    startFresh: () => {
      resetProfiles().then(loaded, fail);
    },
    alertsSetting,
    panel,
    programsFailed: () => programs.state === "errored",
    programsError,
    programList,
    recheckPrograms: () => void refetch(),
    statuses: createStatuses(),
  };
}

export type AppSetup = ReturnType<typeof createAppSetup>;
