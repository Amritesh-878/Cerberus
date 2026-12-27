import { createSignal, For, Show } from "solid-js";

import {
  type Account,
  type AccountId,
  addAccount,
  type Candidate,
  type Profiles,
  sameLoginAccount,
  setAccountFolder,
} from "./accounts";
import { Button } from "./ui/Button";
import { Hint } from "./ui/Form";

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
      <Button onClick={take}>
        Use this folder for {props.offer.account.name}
      </Button>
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

// From the folder's own file only: no program runs in a folder that is not an account yet.
function FoundLogin(props: { candidate: Candidate }) {
  return (
    <span
      class="account-status"
      classList={{ out: props.candidate.login === null }}
    >
      {props.candidate.login ?? "not signed in"}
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
      <Hint>
        Already use Claude Code? Import its folder to keep its chats and
        settings.
      </Hint>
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
                <Button
                  onClick={() => {
                    importFolder(candidate);
                  }}
                >
                  Import
                </Button>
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
