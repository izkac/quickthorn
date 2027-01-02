import { createSignal, For, Show, type JSX } from "solid-js";
import type { VcsBadgePosition, VcsQuickActionsSettings } from "../generated/api";
import { Glyph } from "./Glyph";

/** `GitSettings` / `SvnSettings` query result. */
export interface VcsToggle {
  installed: boolean;
  enabled: boolean;
}

export interface VcsSectionProps {
  git?: VcsToggle & { dim_ignored?: boolean; badge_position?: VcsBadgePosition };
  onGitChange?: (enabled: boolean) => Promise<void>;
  onGitDimIgnoredChange?: (enabled: boolean) => Promise<void>;
  onVcsBadgePositionChange?: (position: VcsBadgePosition) => Promise<void>;
  /** SVN joins through this slot (vcs-svn-changes); absent = not offered. */
  svn?: VcsToggle;
  onSvnChange?: (enabled: boolean) => Promise<void>;
  /** Quick VCS external GUI client actions (`[vcs] quick_actions`). */
  quickActions?: VcsQuickActionsSettings;
  onQuickActionsChange?: (enabled: boolean) => Promise<void>;
  /** Routes each write through the footer's save tracker. */
  trackWrite?: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
}

interface Provider {
  key: "git" | "svn";
  name: string;
  label: string;
  help: string;
  install: string;
  view: string;
}

/** Git first, SVN second; one card each, same anatomy. */
const PROVIDERS: readonly Provider[] = [
  {
    key: "git",
    name: "Git",
    label: "Git integration",
    help: "Adds Git Changes to the Tools menu for local worktrees. Quickthorn runs Git only while this is on.",
    install: "Install Git, then restart Quickthorn.",
    view: "Git Changes",
  },
  {
    key: "svn",
    name: "SVN",
    label: "SVN integration",
    help: "Adds SVN Changes to the Tools menu for local working copies. Quickthorn contacts the server only when you ask, and never stores SVN credentials.",
    install:
      "Install the SVN command-line tools (with TortoiseSVN, rerun its installer and add the command line client tools), then restart Quickthorn.",
    view: "SVN Changes",
  },
];

const missing = (p: Provider) => `${p.name} was not found on this computer. ${p.install}`;

/** Core's "… is unavailable" refusal gets the install fix; anything else keeps core's reason. */
export function vcsWriteError(provider: Pick<Provider, "label" | "install">, reason: string): string {
  return /unavailable/i.test(reason)
    ? `${reason.replace(/\.?$/, ".")} ${provider.install}`
    : `Couldn't save ${provider.label}. ${reason}`;
}

/**
 * Settings → Version control (ADR-0162: one `[vcs]` switch per provider).
 *
 * Each provider is a bounded card: label + help, then its switch, or a
 * "Not installed" chip when the executable was not on PATH at startup (no
 * switch then, per the vcs-git-changes spec). While on, the card names where
 * the integration's view lives. Cards carry `data-setting-id` and forward
 * focus to the switch, so search lands on the control when there is one and
 * on the install hint when there is not.
 */
export function VcsSection(props: VcsSectionProps) {
  const state = (key: Provider["key"]) => props[key];
  const offered = () => PROVIDERS.filter((p) => p.key === "git" || props.svn);
  const noneInstalled = () => offered().every((p) => state(p.key) && !state(p.key)!.installed);

  return (
    <>
      <h3 class="settings-overlay__panel-title">Version control</h3>
      <p class="settings-overlay__panel-copy">
        {noneInstalled()
          ? "No version control tools were found on this computer. Install one below, then restart Quickthorn."
          : "Show changed files using the version control tools already on this computer. Each integration is off until you turn it on."}
      </p>
      <div class="vcs-cards">
        <For each={offered()}>
          {(provider) => (
            <ProviderCard
              provider={provider}
              toggle={state(provider.key)}
              onChange={provider.key === "git" ? props.onGitChange : props.onSvnChange}
              trackWrite={props.trackWrite}
            >
              <Show when={provider.key === "git"}>
                <GitDimIgnored
                  enabled={props.git?.installed === true && props.git.enabled}
                  dimmed={props.git?.dim_ignored ?? false}
                  onChange={props.onGitDimIgnoredChange}
                  trackWrite={props.trackWrite}
                />
              </Show>
            </ProviderCard>
          )}
        </For>
        <VcsBadgePositionCard
          position={props.git?.badge_position ?? "right"}
          onChange={props.onVcsBadgePositionChange}
          trackWrite={props.trackWrite}
        />
        <VcsQuickActionsCard
          settings={props.quickActions}
          onChange={props.onQuickActionsChange}
          trackWrite={props.trackWrite}
        />
      </div>
    </>
  );
}

function ProviderCard(props: {
  provider: Provider;
  toggle?: VcsToggle;
  onChange?: (enabled: boolean) => Promise<void>;
  trackWrite?: VcsSectionProps["trackWrite"];
  children?: JSX.Element;
}) {
  const id = `vcs-${props.provider.key}`;
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  let input: HTMLInputElement | undefined;

  async function write(target: HTMLInputElement) {
    const wanted = target.checked;
    setBusy(true);
    setError(null);
    try {
      const send = props.onChange ?? (async () => {});
      await (props.trackWrite ? props.trackWrite(send) : send)(wanted);
    } catch (err) {
      target.checked = props.toggle?.enabled ?? false;
      setError(vcsWriteError(props.provider, err instanceof Error ? err.message : String(err)));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      class="vcs-card"
      classList={{
        "vcs-card--on": !!props.toggle?.installed && props.toggle.enabled,
        "vcs-card--missing": props.toggle?.installed === false,
      }}
      data-testid={`${id}-card`}
      data-setting-id={`vcs.${props.provider.key}`}
      aria-labelledby={`${id}-label`}
      aria-busy={busy() ? "true" : undefined}
      tabIndex={-1}
      onFocus={(event) => {
        if (event.target === event.currentTarget) input?.focus();
      }}
    >
      <div class="vcs-card__head">
        <div class="appearance-choice__copy">
          <label class="appearance-choice__label" id={`${id}-label`} for={id}>
            {props.provider.label}
          </label>
          <p class="appearance-choice__help" id={`${id}-help`}>
            <Show when={props.toggle} fallback={`Checking for ${props.provider.name}…`}>
              {(toggle) => (toggle().installed ? props.provider.help : missing(props.provider))}
            </Show>
          </p>
        </div>
        <Show when={props.toggle}>
          {(toggle) => (
            <Show
              when={toggle().installed}
              fallback={<span class="settings-chip" data-testid={`${id}-missing`}>Not installed</span>}
            >
              <input
                ref={input}
                id={id}
                class="settings-switch"
                type="checkbox"
                data-testid={id}
                aria-describedby={`${id}-help`}
                // aria-disabled, not disabled: a disabled control drops focus mid-write.
                aria-disabled={busy() ? "true" : undefined}
                checked={toggle().enabled}
                onClick={(event) => {
                  if (busy()) event.preventDefault();
                }}
                onChange={(event) => void write(event.currentTarget)}
              />
            </Show>
          )}
        </Show>
      </div>
      <Show when={props.toggle?.installed && props.toggle.enabled}>
        <p class="vcs-card__where" data-testid={`${id}-where`}>
          <Glyph name="gitBranch" class="vcs-card__where-icon" />
          <span>
            Open it from <strong>Tools › Version control › {props.provider.view}</strong>
          </span>
        </p>
      </Show>
      {props.children}
      <Show when={error()}>
        {(text) => (
          <p class="vcs-card__error" role="alert" data-testid={`${id}-error`}>
            <Glyph name="warning" class="vcs-card__error-icon" />
            <span>{text()}</span>
          </p>
        )}
      </Show>
    </section>
  );
}

function GitDimIgnored(props: {
  enabled: boolean;
  dimmed: boolean;
  onChange?: VcsSectionProps["onGitDimIgnoredChange"];
  trackWrite?: VcsSectionProps["trackWrite"];
}) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();
  const id = "vcs-git-dim-ignored";
  let input: HTMLInputElement | undefined;

  async function write(target: HTMLInputElement) {
    const send = props.onChange;
    if (!send) return;
    setBusy(true);
    setError(undefined);
    try {
      await (props.trackWrite ? props.trackWrite(send) : send)(target.checked);
    } catch (reason) {
      target.checked = props.dimmed;
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      class="vcs-card__setting"
      data-setting-id="vcs.git-dim-ignored"
      role="group"
      aria-labelledby={`${id}-label`}
      aria-describedby={`${id}-help`}
      tabIndex={-1}
      onFocus={(event) => {
        if (event.target === event.currentTarget && !input?.disabled) input?.focus();
      }}
    >
      <div class="vcs-card__setting-head">
        <div class="appearance-choice__copy">
          <label class="appearance-choice__label" id={`${id}-label`} for={id}>Dim ignored files</label>
          <p class="appearance-choice__help" id={`${id}-help`}>
            {props.enabled
              ? "Show files Git ignores in a softer text colour."
              : "Needs Git integration."}
          </p>
        </div>
        <input
          ref={input}
          id={id}
          class="settings-switch"
          type="checkbox"
          aria-describedby={`${id}-help`}
          disabled={!props.enabled || !props.onChange}
          aria-disabled={busy() ? "true" : undefined}
          checked={props.dimmed}
          onClick={(event) => {
            if (busy()) event.preventDefault();
          }}
          onChange={(event) => void write(event.currentTarget)}
        />
      </div>
      <ul class="vcs-card__preview" aria-label="Dim ignored files preview">
        <li><span>README.md</span><span class="vcs-card__preview-status">Tracked</span></li>
        <li><span class="vcs-card__preview-name--ignored">build.log</span><span class="vcs-card__preview-status">Ignored</span></li>
      </ul>
      <Show when={error()}>
        {(text) => <p class="vcs-card__setting-error" role="alert">{text()}</p>}
      </Show>
    </div>
  );
}

const BADGE_POSITION_CHOICES: readonly { value: VcsBadgePosition; label: string }[] = [
  { value: "right", label: "Right column (after Modified)" },
  { value: "left", label: "Left of name (before icon)" },
];

function VcsBadgePositionCard(props: {
  position: VcsBadgePosition;
  onChange?: VcsSectionProps["onVcsBadgePositionChange"];
  trackWrite?: VcsSectionProps["trackWrite"];
}) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();
  const id = "vcs-badge-position";
  let activeRadio: HTMLInputElement | undefined;

  async function save(next: VcsBadgePosition) {
    const send = props.onChange;
    if (!send || busy() || next === props.position) return;
    setBusy(true);
    setError(undefined);
    try {
      await (props.trackWrite ? props.trackWrite(send) : send)(next);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      class="vcs-card"
      data-testid="vcs-badge-position-card"
      data-setting-id="vcs.badge-position"
      aria-labelledby={`${id}-label`}
      aria-describedby={`${id}-help`}
      aria-busy={busy() ? "true" : undefined}
      tabIndex={-1}
      onFocus={(event) => {
        if (event.target === event.currentTarget) activeRadio?.focus();
      }}
    >
      <div class="vcs-card__setting">
        <div class="appearance-choice__copy">
          <span class="appearance-choice__label" id={`${id}-label`}>Status badge position</span>
          <p class="appearance-choice__help" id={`${id}-help`}>
            Choose where Git and SVN status badges appear in file panes. Applies immediately.
          </p>
        </div>
        <div
          class="vcs-badge-position__choices"
          role="radiogroup"
          aria-labelledby={`${id}-label`}
          aria-describedby={`${id}-help`}
        >
          <For each={BADGE_POSITION_CHOICES}>
            {(choice) => (
              <label class="vcs-badge-position__choice">
                <input
                  ref={(el) => {
                    if (props.position === choice.value) activeRadio = el;
                  }}
                  type="radio"
                  name={id}
                  value={choice.value}
                  checked={props.position === choice.value}
                  disabled={!props.onChange}
                  aria-disabled={busy() ? "true" : undefined}
                  onClick={(event) => {
                    if (busy()) event.preventDefault();
                  }}
                  onChange={() => void save(choice.value)}
                />
                <span>{choice.label}</span>
              </label>
            )}
          </For>
          <button
            type="button"
            class="shell-overlay__btn settings-reset-btn"
            aria-label="Reset Status badge position to default"
            disabled={busy() || !props.onChange || props.position === "right"}
            onClick={() => void save("right")}
          >
            Reset to default
          </button>
        </div>
        <ul class="vcs-card__preview" aria-label="Status badge position preview">
          <li class="vcs-badge-position__preview-row">
            <Show when={props.position === "left"}>
              <span class="vcs-badge-position__preview-badge">M</span>
            </Show>
            <span class="vcs-badge-position__preview-name">Cargo.toml</span>
            <span class="vcs-badge-position__preview-meta">06 Dec 2026</span>
            <Show when={props.position === "right"}>
              <span class="vcs-badge-position__preview-badge">M</span>
            </Show>
          </li>
        </ul>
        <Show when={error()}>
          {(text) => <p class="vcs-card__setting-error" role="alert">{text()}</p>}
        </Show>
      </div>
    </section>
  );
}

function VcsQuickActionsCard(props: {
  settings?: VcsQuickActionsSettings;
  onChange?: VcsSectionProps["onQuickActionsChange"];
  trackWrite?: VcsSectionProps["trackWrite"];
}) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();
  const id = "vcs-quick-actions";
  let input: HTMLInputElement | undefined;

  const enabled = () => props.settings?.enabled ?? true;
  const detectedSummary = () => {
    const s = props.settings;
    if (!s) return "Checking for external VCS GUI clients…";
    const found: string[] = [];
    if (s.git_client_installed) found.push("TortoiseGit");
    if (s.svn_client_installed) found.push("TortoiseSVN");
    if (found.length > 0) {
      return `Detected: ${found.join(", ")}. Works independently of Git/SVN CLI scanning.`;
    }
    return "No supported external VCS GUI client detected (Windows: install TortoiseGit or TortoiseSVN).";
  };

  async function save(next: boolean) {
    const send = props.onChange;
    if (!send || busy()) return;
    setBusy(true);
    setError(undefined);
    try {
      await (props.trackWrite ? props.trackWrite(send) : send)(next);
    } catch (reason) {
      if (input) input.checked = enabled();
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section
      class="vcs-card"
      classList={{ "vcs-card--on": enabled() }}
      data-testid="vcs-quick-actions-card"
      data-setting-id="vcs.quick-actions"
      aria-labelledby={`${id}-label`}
      aria-describedby={`${id}-help`}
      aria-busy={busy() ? "true" : undefined}
      tabIndex={-1}
      onFocus={(event) => {
        if (event.target === event.currentTarget) input?.focus();
      }}
    >
      <div class="vcs-card__head">
        <div class="appearance-choice__copy">
          <label class="appearance-choice__label" id={`${id}-label`} for={id}>
            Quick VCS actions
          </label>
          <p class="appearance-choice__help" id={`${id}-help`}>
            Show Git and SVN quick actions (Commit, Pull/Update, Push, Show Log, Diff) in context menus and the command palette using TortoiseGit or TortoiseSVN. Applies immediately.
          </p>
          <p class="appearance-choice__help" data-testid="vcs-quick-actions-status">
            {detectedSummary()}
          </p>
        </div>
        <div class="settings-row__control">
          <button
            type="button"
            class="shell-overlay__btn settings-reset-btn"
            aria-label="Reset Quick VCS actions to default"
            disabled={busy() || !props.onChange || enabled() === true}
            onClick={() => void save(true)}
          >
            Reset to default
          </button>
          <input
            ref={input}
            id={id}
            class="settings-switch"
            type="checkbox"
            data-testid={id}
            aria-describedby={`${id}-help`}
            disabled={!props.onChange}
            aria-disabled={busy() ? "true" : undefined}
            checked={enabled()}
            onClick={(event) => {
              if (busy()) event.preventDefault();
            }}
            onChange={(event) => void save(event.currentTarget.checked)}
          />
        </div>
      </div>
      <Show when={error()}>
        {(text) => <p class="vcs-card__setting-error" role="alert">{text()}</p>}
      </Show>
    </section>
  );
}
