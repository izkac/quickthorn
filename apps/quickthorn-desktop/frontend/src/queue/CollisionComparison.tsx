import { displayPath } from "../nativePath";
import { For, Show } from "solid-js";
import type { JobConflict } from "../generated/api";
import { formatBytes } from "../panel/format";
import { conflictFolder } from "./conflict";
import { formatDateTime } from "../dateTimeFormat";

type SideKey = "incoming" | "existing";

/** Which side has the strictly greater value, if both are known and differ. */
function greaterSide(incoming: number | null | undefined, existing: number | null | undefined): SideKey | undefined {
  if (incoming == null || existing == null || incoming === existing) return undefined;
  return incoming > existing ? "incoming" : "existing";
}

/**
 * Captured question data only. No provider lookup or current-job refresh.
 *
 * `compact` (the conflict card) names each side's folder instead of its full
 * path — the card's body already names the item once (UX-25). The newer and
 * the larger side are marked so the choice reads at a glance.
 */
export function CollisionComparison(props: { collision: JobConflict; compact?: boolean }) {
  const sides = () => [
    { key: "incoming" as const, label: "Incoming item", path: props.collision.source, facts: props.collision.incoming },
    { key: "existing" as const, label: "Existing destination", path: props.collision.target, facts: props.collision.existing },
  ];
  const newer = () => greaterSide(props.collision.incoming?.modified, props.collision.existing?.modified);
  const larger = () => greaterSide(props.collision.incoming?.size, props.collision.existing?.size);
  return <div class="collision-comparison">
    <For each={sides()}>{(side) => {
      const modified = () => {
        const seconds = side.facts?.modified;
        if (seconds == null) return undefined;
        const date = new Date(seconds * 1000);
        return Number.isNaN(date.getTime()) ? undefined : date;
      };
      const where = () => side.path == null ? "No source path"
        : props.compact ? `${side.key === "incoming" ? "From" : "In"} ${displayPath(conflictFolder(side.path))}` : displayPath(side.path);
      return <section aria-label={side.label}>
        <h3>{side.label}</h3>
        <p class="collision-comparison__path">{where()}</p>
        <Show when={side.key === "incoming" && side.facts?.kind === "Symlink"}>
          <p>Source symlink metadata; target payload size unavailable.</p>
        </Show>
        <dl>
          <dt>Kind</dt><dd>{side.facts?.kind ?? "Unavailable"}</dd>
          <dt>{side.facts?.kind === "File" ? "File size" : "Size"}</dt>
          <dd classList={{ "collision-comparison__value--marked": larger() === side.key }}>
            {side.facts?.size == null ? "Unavailable" : formatBytes(side.facts.size)}
            <Show when={larger() === side.key}>
              {" "}<span class="collision-comparison__mark" data-mark="larger">Larger</span>
            </Show>
          </dd>
          <dt>Modified</dt><dd classList={{ "collision-comparison__value--marked": newer() === side.key }}><Show when={modified()} fallback="Unavailable">{(date) =>
            <time dateTime={date().toISOString()}>{formatDateTime(date(), { seconds: true })}</time>
          }</Show>
            <Show when={newer() === side.key}>
              {" "}<span class="collision-comparison__mark" data-mark="newer">Newer</span>
            </Show>
          </dd>
        </dl>
      </section>;
    }}</For>
  </div>;
}
