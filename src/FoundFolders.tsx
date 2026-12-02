import { createResource, createSignal, For, Show } from "solid-js";

import {
  type Account,
  type AccountId,
  addAccount,
  type Candidate,
  foundStatus,
  type Profiles,
  sameLoginAccount,
  setAccountFolder,
} from "./accounts";

/** A refused folder whose login an account already has, so that account can take the folder instead. */
export interface Offer {
  configDir: string;
  account: Account;
}

/** Which account has the refused folder's login; `undefined` when none does. */
export async function offerFor(
  configDir: string,
  profiles: Profiles,
): Promise<Offer | undefined> {
  const id = await sameLoginAccount(configDir);
  const account = profiles.accounts.find((a) => a.id === id);
  return account && { configDir, account };
}

export function SameLoginOffer(props: {
  offer: Offer;
  onProfiles: (profiles: Profiles) => void;
}) {
  const [error, setError] = createSignal<string>();
  const take = () => {
    setAccountFolder(props.offer.account.id, props.offer.configDir).then(
      props.onProfiles,
      (e: unknown) => {
        setError(String(e));
      },
    );
  };
  return (
    <span class="same-login-offer">
      <button type="button" onClick={take}>
        Use this folder for {props.offer.account.name}
      </button>
      <Show when={error()}>
        {(text) => (
          <span class="error" role="alert">
            {text()}
          </span>
        )}
      </Show>
    </span>
  );
}

// The file's email shows at once; Claude Code's own status then adds the plan, as on account rows.
function FoundLogin(props: { candidate: Candidate }) {
  const [status] = createResource(
    () => props.candidate.configDir,
    (dir) =>
      foundStatus(dir).catch((error: unknown) => {
        console.error("found folder status unknown:", error);
        return undefined;
      }),
  );
  const now = () => (status.loading ? undefined : status());
  // "not signed in" only once Claude Code says so; a check that failed is not a sign-out.
  const text = () => {
    const checked = now();
    if (checked?.state === "loggedIn") return checked.summary;
    if (checked?.state === "loggedOut") return "not signed in";
    if (props.candidate.login !== null) return props.candidate.login;
    return status.loading ? "checking…" : "status unknown";
  };
  return (
    <span
      class="account-status"
      classList={{ out: now()?.state === "loggedOut" }}
    >
      {text()}
    </span>
  );
}

interface Refusal {
  configDir: string;
  text: string;
  offer?: Offer;
}

export function FoundFolders(props: {
  found: Candidate[];
  profiles: Profiles;
  /** Called with the profiles after an import or a folder switch. */
  onProfiles: (profiles: Profiles) => void;
}) {
  const [refusal, setRefusal] = createSignal<Refusal>();
  const refusalFor = (candidate: Candidate) => {
    const now = refusal();
    return now?.configDir === candidate.configDir ? now : undefined;
  };
  const nameOf = (id: AccountId | null) =>
    props.profiles.accounts.find((a) => a.id === id)?.name;
  const refuse = (candidate: Candidate, text: string) => {
    setRefusal({ configDir: candidate.configDir, text });
    offerFor(candidate.configDir, props.profiles).then(
      (offer) => {
        // A later import's refusal replaces this one.
        if (offer && refusal()?.configDir === candidate.configDir)
          setRefusal({ configDir: candidate.configDir, text, offer });
      },
      (error: unknown) => {
        console.error("same login not checked:", error);
      },
    );
  };
  const importFolder = (candidate: Candidate) => {
    addAccount(candidate.name, candidate.configDir).then(
      (profiles) => {
        setRefusal(undefined);
        props.onProfiles(profiles);
      },
      (e: unknown) => {
        refuse(candidate, String(e));
      },
    );
  };
  const took = (profiles: Profiles) => {
    setRefusal(undefined);
    props.onProfiles(profiles);
  };

  return (
    <>
      <h3>Found on this computer</h3>
      <p class="hint">
        Already use Claude Code? Import its folder to keep its chats and
        settings.
      </p>
      <ul class="accounts found">
        <For each={props.found}>
          {(candidate) => (
            <li>
              <span class="account-text">
                <span class="account-line">
                  <strong>{candidate.name}</strong>
                  <FoundLogin candidate={candidate} />
                </span>
                <Show when={nameOf(candidate.sameAs)}>
                  {(name) => (
                    <span class="account-twin">Same login as {name()}</span>
                  )}
                </Show>
                <span class="program">{candidate.configDir}</span>
              </span>
              <span class="actions">
                <button
                  type="button"
                  onClick={() => {
                    importFolder(candidate);
                  }}
                >
                  Import
                </button>
              </span>
              <Show when={refusalFor(candidate)}>
                {(refused) => (
                  <p class="row-error error" role="alert">
                    {refused().text}{" "}
                    <Show when={refused().offer}>
                      {(offer) => (
                        <SameLoginOffer offer={offer()} onProfiles={took} />
                      )}
                    </Show>
                  </p>
                )}
              </Show>
            </li>
          )}
        </For>
      </ul>
    </>
  );
}
