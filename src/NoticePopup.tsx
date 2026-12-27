import { Button } from "./ui/Button";
import { Dialog, DialogActions } from "./ui/Dialog";

/** A message that must be read, such as why a chat could not move; OK, Enter or Escape closes it. */
export function NoticePopup(props: {
  title: string;
  message: string;
  onClose: () => void;
}) {
  let ok: HTMLButtonElement | undefined;
  return (
    <Dialog
      alert
      titleId="notice-title"
      title={props.title}
      class="notice-popup"
      onDismiss={() => {
        props.onClose();
      }}
      focus={() => ok}
      onGone={(opener) => {
        // The button that opened it may be gone with the move; the terminal then takes the keys.
        if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        else
          document
            .querySelector<HTMLElement>(
              ".tab-view.shown .xterm-helper-textarea",
            )
            ?.focus();
      }}
    >
      <p>{props.message}</p>
      <DialogActions>
        <Button
          kind="primary"
          ref={(el) => {
            ok = el;
          }}
          onClick={() => {
            props.onClose();
          }}
        >
          Close
        </Button>
      </DialogActions>
    </Dialog>
  );
}
