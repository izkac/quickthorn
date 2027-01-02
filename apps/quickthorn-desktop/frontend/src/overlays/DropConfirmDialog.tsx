import { onMount } from "solid-js";

export interface DropQuestion {
  move: boolean;
  /** How many files were dropped; absent for a drag between Quickthorn's panes. */
  count?: number;
  /** The folder they would go to; absent when it is the pane's own folder. */
  folder?: string;
  answer: (accepted: boolean) => void;
}

/** `ui.confirm_drop`: ask before a drag and drop copies or moves anything. */
export function DropConfirmDialog(props: { question: DropQuestion }) {
  let dialog!: HTMLDialogElement;
  let accept!: HTMLButtonElement;
  let answered = false;
  const verb = () => (props.question.move ? "Move" : "Copy");
  const what = () => {
    const count = props.question.count;
    return count == null ? "the dragged items" : count === 1 ? "1 item" : `${count} items`;
  };

  function settle(accepted: boolean) {
    if (answered) return;
    answered = true;
    if (dialog.open) dialog.close();
    props.question.answer(accepted);
  }

  onMount(() => {
    if (typeof dialog.showModal === "function") dialog.showModal();
    else dialog.setAttribute("open", "");
    accept.focus();
  });

  return (
    <dialog
      ref={dialog}
      class="shell-overlay"
      aria-modal="true"
      aria-label={`${verb()} dropped files`}
      data-testid="drop-confirm-dialog"
      onCancel={(event) => {
        event.preventDefault();
        settle(false);
      }}
      onClose={() => settle(false)}
    >
      <div class="shell-overlay__panel">
        <div class="shell-overlay__head">
          <h2 class="shell-overlay__title">{verb()} {what()}?</h2>
        </div>
        <div class="shell-overlay__body">
          <p class="appearance-choice__help">
            To: {props.question.folder ?? "the folder shown in the other pane"}
          </p>
          <div class="settings-user-commands__bar">
            <button
              ref={accept}
              type="button"
              class="shell-overlay__btn shell-overlay__btn--primary"
              data-testid="drop-confirm-accept"
              onClick={() => settle(true)}
            >
              {verb()}
            </button>
            <button
              type="button"
              class="shell-overlay__btn"
              data-testid="drop-confirm-cancel"
              onClick={() => settle(false)}
            >
              Cancel
            </button>
          </div>
        </div>
      </div>
    </dialog>
  );
}
