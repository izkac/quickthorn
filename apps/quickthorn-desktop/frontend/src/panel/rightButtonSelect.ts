/**
 * Marking files with the right mouse button, as in Total Commander
 * (`ui.right_click_selects`).
 *
 * A click toggles one row's mark. A drag gives every row it passes the mark the
 * first row got, so a drag from a marked row unmarks. Holding still opens the
 * menu instead. Nothing is marked until the gesture is known, so a hold never
 * flashes a mark it has to take back.
 */

/** How long the button must stay down on one row before the menu opens:
 *  Total Commander's own default (`PopupDelay=500`). */
export const RIGHT_HOLD_MS = 500;

export interface RightButtonSelectHost {
  /** Toggle one row's mark and move the cursor there. */
  toggle: (index: number) => Promise<unknown>;
  /** Mark or unmark the rows from the cursor to `index` and move the cursor there. */
  range: (index: number, deselect: boolean) => Promise<unknown>;
  /** Move the cursor to a row that cannot be marked (`..`). */
  moveCursor: (index: number) => Promise<unknown>;
}

export interface RightPressRow {
  index: number;
  selected: boolean;
  parent: boolean;
}

export interface RightButtonSelect {
  /** The button went down on a row; `hold` runs if it stays there. */
  press: (row: RightPressRow, hold: () => void) => void;
  /** The pointer reached a row; `buttons` is the event's pressed-button mask. */
  enter: (index: number, buttons: number) => void;
  /** The button came up anywhere. */
  release: () => void;
  /** Forget the press without marking anything. */
  cancel: () => void;
}

const RIGHT_BUTTON_MASK = 2;

export function createRightButtonSelect(host: RightButtonSelectHost): RightButtonSelect {
  let press: { row: RightPressRow; last: number; dragging: boolean; timer: ReturnType<typeof setTimeout> } | null = null;
  // One command at a time: each range starts at the cursor the previous one left.
  let queue: Promise<unknown> = Promise.resolve();
  const send = (run: () => Promise<unknown>) => {
    queue = queue.then(run).catch(() => undefined);
  };
  const start = (row: RightPressRow) =>
    send(() => (row.parent ? host.moveCursor(row.index) : host.toggle(row.index)));

  function cancel() {
    if (press != null) clearTimeout(press.timer);
    press = null;
  }

  return {
    press(row, hold) {
      cancel();
      const timer = setTimeout(() => {
        press = null;
        hold();
      }, RIGHT_HOLD_MS);
      press = { row, last: row.index, dragging: false, timer };
    },
    enter(index, buttons) {
      if (press == null) return;
      // Released outside the window: the release never reached the page.
      if ((buttons & RIGHT_BUTTON_MASK) === 0) return cancel();
      if (index === press.last) return;
      const { row } = press;
      if (!press.dragging) {
        press.dragging = true;
        clearTimeout(press.timer);
        start(row);
      }
      press.last = index;
      send(() => host.range(index, row.selected));
    },
    release() {
      if (press == null) return;
      if (!press.dragging) start(press.row);
      cancel();
    },
    cancel,
  };
}
