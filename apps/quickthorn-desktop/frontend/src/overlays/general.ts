/**
 * Pure logic for the General section of the Config UI (task 6.2): how the
 * panel lists a directory (`[panel]`) and how careful a destructive command
 * is (`[safety]`).
 *
 * Both go through `./setting-controls.ts`'s dispatch → re-query write path
 * and its control state machines — see that file's header for the rule they
 * enforce.
 *
 * # The one place the wire spellings differ in each direction
 *
 * `Query::Settings` answers `panel.sort_key` / `panel.sort_direction` as the
 * typed wire enums `SortKey` / `SortDirection`, whose serde form is the
 * *variant name* (`"Name"`, `"Asc"`). `Command::UpdateSettings` deliberately
 * carries the same two fields as plain `String`s (ADR-0048: an out-of-set
 * value must survive deserialization and earn a typed
 * `SettingsInvalidChoice` refusal instead of failing at the transport), and
 * the vocabulary it is parsed against is the *settings file's* lowercase one
 * — `quickthorn_core::settings::parse_sort_key` accepts `name | ext | size |
 * mtime`, not `Name`.
 *
 * So a control that echoed back the value it read would send `"Name"` and be
 * refused. {@link sortKeyWire} / {@link sortDirectionWire} are that
 * translation, in one place, with `general.test.ts` asserting the two
 * spellings genuinely differ rather than assuming they match.
 *
 * `viewer.default_mode`, `ui.theme` and `keymap.preset` have no such
 * divergence — their wire enums already use the settings file's own
 * lowercase spelling.
 */
import type { ContextMenuMode, MouseBackButton, SettingsSnapshot, SortDirection, SortKey } from "../generated/api";
import { writeSuggestionSettings } from "./suggestionSettings";
import {
  SettingChoiceController,
  SettingToggleController,
  loadSettingsSnapshot,
  updateSettings,
  type SettingChoiceCallbacks,
  type SettingChoiceOption,
  type SettingToggleCallbacks,
} from "./setting-controls";

/**
 * Read-side `SortKey` → the settings file's own lowercase spelling, plus the
 * picker's label. `Record<SortKey, …>` so the compiler catches a key added to
 * the wire enum without a spelling here — the same derive-don't-retype rule
 * `THEME_OPTIONS` follows.
 */
const SORT_KEYS: Record<SortKey, { wire: string; label: string }> = {
  Name: { wire: "name", label: "Name" },
  Ext: { wire: "ext", label: "Extension" },
  Size: { wire: "size", label: "Size" },
  Mtime: { wire: "mtime", label: "Modified" },
};

const SORT_DIRECTIONS: Record<SortDirection, { wire: string; label: string }> = {
  Asc: { wire: "asc", label: "Ascending" },
  Desc: { wire: "desc", label: "Descending" },
};

/** The sort-key picker's rows, derived from {@link SORT_KEYS}. */
export const SORT_KEY_OPTIONS: readonly SettingChoiceOption<SortKey>[] = (
  Object.keys(SORT_KEYS) as SortKey[]
).map((id) => ({ id, label: SORT_KEYS[id].label }));

/** The sort-direction picker's rows. */
export const SORT_DIRECTION_OPTIONS: readonly SettingChoiceOption<SortDirection>[] = (
  Object.keys(SORT_DIRECTIONS) as SortDirection[]
).map((id) => ({ id, label: SORT_DIRECTIONS[id].label }));

/** `panel.sort_key`'s settings-file spelling — see this file's header. */
export function sortKeyWire(key: SortKey): string {
  return SORT_KEYS[key].wire;
}

/** `panel.sort_direction`'s settings-file spelling — see this file's header. */
export function sortDirectionWire(direction: SortDirection): string {
  return SORT_DIRECTIONS[direction].wire;
}

const CONTEXT_MENU_MODES: Record<ContextMenuMode, { label: string }> = {
  quickthorn: { label: "Quickthorn" },
  system: { label: "Windows Explorer" },
};

/** The right-click menu picker's rows (`ui.context_menu`). */
export const CONTEXT_MENU_MODE_OPTIONS: readonly SettingChoiceOption<ContextMenuMode>[] = (
  Object.keys(CONTEXT_MENU_MODES) as ContextMenuMode[]
).map((id) => ({ id, label: CONTEXT_MENU_MODES[id].label }));

/** The mouse back button picker's rows (`ui.mouse_back_button`). */
export const MOUSE_BACK_BUTTON_OPTIONS: readonly SettingChoiceOption<MouseBackButton>[] = [
  { id: "previous", label: "Previous folder" },
  { id: "parent", label: "Parent folder" },
];

/** The General section's settings, as the store holds them. */
export interface GeneralSettings {
  showHidden: boolean;
  sortKey: SortKey;
  sortDirection: SortDirection;
  confirmPermanentDelete: boolean;
  /** `safety.confirm_trash` — governed independently of
   *  `confirmPermanentDelete` (`SafetySettingsSnapshot`'s own doc). */
  confirmTrash: boolean;
  fnBarHidden: boolean;
  contextMenuMode: ContextMenuMode;
  mouseBackButton: MouseBackButton;
  recordRecentFolders: boolean;
}

/** Project the General fields out of a settings snapshot. */
export function generalSettingsFrom(snapshot: SettingsSnapshot): GeneralSettings {
  return {
    showHidden: snapshot.panel.show_hidden,
    sortKey: snapshot.panel.sort_key,
    sortDirection: snapshot.panel.sort_direction,
    confirmPermanentDelete: snapshot.safety.confirm_permanent_delete,
    confirmTrash: snapshot.safety.confirm_trash,
    fnBarHidden: snapshot.ui.fn_bar_hidden ?? false,
    contextMenuMode: snapshot.ui.context_menu ?? "quickthorn",
    mouseBackButton: snapshot.ui.mouse_back_button ?? "previous",
    recordRecentFolders: snapshot.navigation?.record_recent_folders ?? true,
  };
}

/** Read all four General settings fresh from core. */
export async function loadGeneralSettings(): Promise<GeneralSettings> {
  return generalSettingsFrom(await loadSettingsSnapshot());
}

/** Turning recent folders off also turns suggestions off effectively; the write goes
 *  through the suggestion path so its deletion outcome reaches the suggestion group. */
export async function writeRecordRecentFolders(enabled: boolean): Promise<boolean> {
  const written = await writeSuggestionSettings({ record_recent_folders: enabled });
  return written.settings.recentFolders;
}

export function createRecordRecentFoldersController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeRecordRecentFolders, callbacks);
}

/** Persist `panel.show_hidden`; answers what the store holds afterwards. */
export async function writeShowHidden(showHidden: boolean): Promise<boolean> {
  const snapshot = await updateSettings({ show_hidden: showHidden });
  return snapshot.panel.show_hidden;
}

/** Absent `navigation.project_places` stays enabled. */
export function projectPlacesFrom(snapshot: SettingsSnapshot): boolean {
  return snapshot.navigation?.project_places ?? true;
}

/** Persist `navigation.project_places`; answers what the store holds afterwards. */
export async function writeProjectPlaces(enabled: boolean): Promise<boolean> {
  const snapshot = await updateSettings({ project_places: enabled });
  return projectPlacesFrom(snapshot);
}

export function createProjectPlacesController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeProjectPlaces, callbacks);
}

/** Persist `panel.sort_key`; answers what the store holds afterwards. */
export async function writeSortKey(key: SortKey): Promise<SortKey> {
  const snapshot = await updateSettings({ sort_key: sortKeyWire(key) });
  return snapshot.panel.sort_key;
}

/** Persist `panel.sort_direction`; answers what the store holds afterwards. */
export async function writeSortDirection(direction: SortDirection): Promise<SortDirection> {
  const snapshot = await updateSettings({ sort_direction: sortDirectionWire(direction) });
  return snapshot.panel.sort_direction;
}

/**
 * Persist `safety.confirm_permanent_delete`; answers what the store holds.
 *
 * This section owns the *setting*; the prompt it governs is group 7's
 * (`ConfirmationRequired` rendered by the shell, policy staying in core).
 */
export async function writeConfirmPermanentDelete(confirm: boolean): Promise<boolean> {
  const snapshot = await updateSettings({ confirm_permanent_delete: confirm });
  return snapshot.safety.confirm_permanent_delete;
}

/**
 * Persist `safety.confirm_trash`; answers what the store holds.
 *
 * Governed independently of `confirm_permanent_delete` — this section owns
 * the *setting*; the prompt it governs is the same `ConfirmationRequired`
 * gate the permanent delete uses (`keys/confirmDelete.ts`), keyed on command
 * id (`confirmableDeleteCommand`).
 */
export async function writeConfirmTrash(confirm: boolean): Promise<boolean> {
  const snapshot = await updateSettings({ confirm_trash: confirm });
  return snapshot.safety.confirm_trash;
}

/** Persist `ui.fn_bar_hidden`; answers what the store holds afterwards. */
export async function writeFnBarHidden(hidden: boolean): Promise<boolean> {
  const snapshot = await updateSettings({ fn_bar_hidden: hidden });
  return snapshot.ui.fn_bar_hidden ?? false;
}

/** `GeneralSection.tsx`'s runtime callers — one controller per control. */
export function createShowHiddenController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeShowHidden, callbacks);
}

export function createFnBarHiddenController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeFnBarHidden, callbacks);
}

export function createSortKeyController(
  callbacks: SettingChoiceCallbacks<SortKey>,
): SettingChoiceController<SortKey> {
  return new SettingChoiceController(SORT_KEY_OPTIONS, writeSortKey, callbacks);
}

export function createSortDirectionController(
  callbacks: SettingChoiceCallbacks<SortDirection>,
): SettingChoiceController<SortDirection> {
  return new SettingChoiceController(SORT_DIRECTION_OPTIONS, writeSortDirection, callbacks);
}

export function createConfirmDeleteController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeConfirmPermanentDelete, callbacks);
}

/** Persist `ui.context_menu`; answers what the store holds afterwards. */
export async function writeContextMenuMode(mode: ContextMenuMode): Promise<ContextMenuMode> {
  const snapshot = await updateSettings({ context_menu: mode });
  return snapshot.ui.context_menu ?? "quickthorn";
}

export function createContextMenuModeController(
  callbacks: SettingChoiceCallbacks<ContextMenuMode>,
): SettingChoiceController<ContextMenuMode> {
  return new SettingChoiceController(CONTEXT_MENU_MODE_OPTIONS, writeContextMenuMode, callbacks);
}

/** Persist `ui.mouse_back_button`; answers what the store holds afterwards. */
export async function writeMouseBackButton(choice: MouseBackButton): Promise<MouseBackButton> {
  const snapshot = await updateSettings({ mouse_back_button: choice });
  return snapshot.ui.mouse_back_button ?? "previous";
}

export function createMouseBackButtonController(
  callbacks: SettingChoiceCallbacks<MouseBackButton>,
): SettingChoiceController<MouseBackButton> {
  return new SettingChoiceController(MOUSE_BACK_BUTTON_OPTIONS, writeMouseBackButton, callbacks);
}

export function createConfirmTrashController(
  callbacks: SettingToggleCallbacks,
): SettingToggleController {
  return new SettingToggleController(writeConfirmTrash, callbacks);
}
