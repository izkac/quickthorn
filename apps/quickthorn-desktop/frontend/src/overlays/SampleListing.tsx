/**
 * Bounded six-row sample in Appearance. Reuses listing row classes and
 * Phosphor type marks so density/icon-size tokens show on this surface
 * without mounting a workspace or enumerating a directory. Pictured columns:
 * full filename under Name (sorted ascending), then Size and Modified.
 */
import { For } from "solid-js";

import type { AccentRoles } from "../generated/api";
import { PHOSPHOR_VIEWBOX, phosphorPaths } from "../icons/phosphor";
import { lookup } from "../panel/fileTypeIconCatalog";
import { SAMPLE_ENTRIES, SAMPLE_LABEL, type SampleEntry } from "./sampleListing";
import { formatDateTime } from "../dateTimeFormat";

/** `accent` draws the sample with a color that is not saved; panes keep theirs. */
export function SampleListing(props: { accent?: AccentRoles | null }) {
  const accentProperties = () => {
    const roles = props.accent;
    return roles
      ? {
          "--accent": roles.accent,
          "--accent-hover": roles.accent_hover,
          "--accent-ink": roles.accent_ink,
          "--accent-edge": roles.accent_edge,
          "--cursor-outline": roles.cursor_outline,
          "--cursor-bg": roles.cursor_bg,
          "--cursor-fill": roles.accent,
        }
      : {};
  };
  return (
    <div
      style={accentProperties()}
      class="appearance-sample"
      data-testid="appearance-sample"
      role="group"
      aria-label={SAMPLE_LABEL}
      data-active="true"
    >
      <p class="appearance-sample__label">{SAMPLE_LABEL}</p>
      <div class="appearance-sample__frame">
        <div class="appearance-sample__head panel__sort">
          <span class="appearance-sample__head-name">
            Name
            <svg
              class="appearance-sample__sort-icon"
              viewBox={PHOSPHOR_VIEWBOX}
              fill="currentColor"
              aria-hidden="true"
            >
              <path d={phosphorPaths.caretUp} />
            </svg>
          </span>
          <span>Size</span>
          <span>Modified</span>
        </div>
        <For each={SAMPLE_ENTRIES}>
          {(entry, index) => <SampleRow entry={entry} index={index()} />}
        </For>
      </div>
      <p class="appearance-sample__caption">Preview changes here before returning to your files.</p>
    </div>
  );
}

function SampleRow(props: { entry: SampleEntry; index: number }) {
  const glyph =
    props.entry.kind === "dir"
      ? phosphorPaths.dir
      : (lookup(props.entry.ext) ?? phosphorPaths.file);
  return (
    <div
      class="row"
      classList={{
        "row--dir": props.entry.kind === "dir",
        "row--file": props.entry.kind === "file",
        "row--selected": props.entry.selected,
        "row--cursor": props.entry.cursor,
        "row--hover-preview": Boolean(props.entry.hovered),
      }}
      style={{ height: "var(--row-height)" }}
      data-stripe={props.index % 2 === 0 ? "" : undefined}
      data-testid={`appearance-sample-row-${props.index}`}
    >
      <span class="row__name-cell">
        <svg class="row__icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
          <path d={glyph} />
        </svg>
        <span class="row__name">{props.entry.name}</span>
      </span>
      <span class="row__size">{props.entry.size}</span>
      <span class="row__modified">{formatDateTime(props.entry.modified)}</span>
    </div>
  );
}

