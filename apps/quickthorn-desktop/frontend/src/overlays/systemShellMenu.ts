import { Channel, invoke } from "@tauri-apps/api/core";

export type DesktopShellMenuTargetKind = "items" | "folder_background";

export type QuickthornDelegatedVerb = "cut" | "copy" | "paste" | "delete" | "rename";

export interface QuickthornMenuEntry {
  id: string;
  label: string;
}

export interface DesktopShellMenuRequest {
  target_kind: DesktopShellMenuTargetKind;
  paths: string[];
  client_x: number;
  client_y: number;
  exclude_rect?: [number, number, number, number];
  extended_verbs: boolean;
  dark_mode: boolean;
  keyboard: boolean;
  /** The right button that opened the menu is still down. */
  right_button_held?: boolean;
  quickthorn_items?: QuickthornMenuEntry[];
}

export type DesktopShellMenuOutcome =
  | { kind: "cancelled" }
  | { kind: "invoked"; verb?: string }
  | { kind: "delegate_to_quickthorn"; verb: QuickthornDelegatedVerb }
  | { kind: "quickthorn_action"; id: string };

export interface ShellMenuCommandError {
  kind: "refused" | "unavailable" | "cancelled" | "timed_out" | "worker_crashed";
  after_invoke: boolean;
  message: string;
}

export async function isSystemShellMenuAvailable(): Promise<boolean> {
  try {
    return await invoke<boolean>("shell_menu_available");
  } catch {
    return false;
  }
}

export async function warmSystemShellMenu(): Promise<void> {
  try {
    await invoke("warm_system_shell_menu");
  } catch {
    // Best-effort warm-up; ignore when no Tauri bridge or unsupported OS.
  }
}

/** Resolves when the menu closes; `onShown` runs when it is about to appear. */
export function showSystemShellMenu(
  request: DesktopShellMenuRequest,
  onShown: () => void,
): Promise<DesktopShellMenuOutcome> {
  const shown = new Channel<null>();
  shown.onmessage = onShown;
  return invoke<DesktopShellMenuOutcome>("show_system_shell_menu", { request, onShown: shown });
}

export async function cancelSystemShellMenu(): Promise<void> {
  try {
    await invoke("cancel_system_shell_menu");
  } catch {
    // Ignore when no Tauri bridge or no active request exists.
  }
}
