//! Modern themes extend API v2 / crate 0.2.0. The settings file and commands
//! still accept `soft`. Snapshots now emit `modern` for that style. Deploy the
//! paired core, CLI, terminal and regenerated desktop types together because
//! older clients cannot decode the new variant. Standard stays the default.
//!
//! Quickthorn frontend API types (commands, queries, events) — v2.
//! SyncWindow adds a defaulted display filter and returns counts for all
//! filters. Old wire requests still read all results. Rust constructors and
//! generated clients using the new fields need the matching v2 bindings.
//! Copy and move options, transfer settings, and bounded verification and
//! throttle observations extend API v2. Strict enum decoders need the new
//! command, query, result, refusal and file outcome variants.
//!
//! Versioned Command / Query / Event contract for all frontends.
//!
//! Folder tree windows, command arguments and view invalidations extend API v2
//! / crate 0.2.0. Clients handling the new variants need paired core and
//! regenerated desktop bindings. The protocol version stays at v2.
//!
//! Phase 5 adds OverwriteOlder policy/decision values and optional collision
//! availability and pane source identity. Existing values/journals remain
//! readable; queues using the new enum value require matching updated clients.
//! This extends API v2 / crate 0.2.0 without a new negotiation constant.
//!
//! Archive unlock, encrypted pack and mounted index observations extend API v2
//! / crate 0.2.0. Legacy pack inputs still work. New variants require the paired
//! core and generated desktop bindings. Archive passwords are input-only.
//!
//! # Favorites interchange compatibility (favorites-import-export)
//!
//! Bounded import preview, apply, cancellation and export extend API v2 /
//! crate 0.2.0. New variants require the paired core, CLI, TUI and regenerated
//! desktop types. Existing favorites, targets and default bindings retain their
//! meanings. The portable file version is independent of the store version;
//! there is no new protocol constant or negotiation.
//! Windows UNC import candidates carry `unc_routing_unavailable`; this does
//! not add native UNC navigation or change the saved SMB connection model.
//! Read-only preview limits distinguish `connections_bytes` and `store_bytes`
//! from source-file bounds. Malformed revision/digest bindings use the safe
//! `expected_revision` / `expected_digest` option fields, without reflecting input.
//! Interchange candidates expose ambiguity counts; complete IDs use a separate
//! bounded `FavoritesImportConnectionMatches` query. This corrects the unreleased
//! interchange contract and requires paired core, CLI, TUI and desktop types;
//! API v2 / crate 0.2.0 and the store format remain unchanged.
//! Preview command metadata includes five source availability observations,
//! so platform-specific Explorer refusal does not disable other file sources.
//!
//! # Project places compatibility (project-places)
//!
//! Pane-addressed project observations, invalidations, Project search source and
//! typed refusals extend API v2 / crate 0.2.0. Optional project provenance,
//! stable activation identity and captured search context default absent and
//! remain omitted for older payloads. Favorites, recents, suggestions, pairs,
//! alias/dynamic observations, view presets, bindings and transfer destinations
//! keep their existing meanings. New variants require the updated paired core
//! and regenerated desktop types. The personal favorites store does not migrate;
//! `.quickthorn/places.toml` is a separate read-only version-1 document.
//! [`Query::ProjectPlaces`] returns that pane's cached observation: status, root
//! and file when known, revision, at most 100 entries and at most 16 diagnostics,
//! with no raw file body. [`Event::ProjectPlacesChanged`] names the pane and
//! revision only. There is no protocol version constant.
//! Payloads are bounded by design — listings always carry an explicit window
//! `len`; `Query::Workspace`/`Query::Commands` are bounded by tab count and
//! registry size respectively, never by directory size (ADR-0002).
//!
//! `quickthorn-api` depends on nothing internal (founding principle P2): every
//! type here is plain serializable data, safe to send across a socket with
//! no process-local references (ADR-0004) — see the
//! `public_api_surface_round_trips_through_json` test.
//!
//! # Dynamic favorite targets compatibility (favorite-dynamic-targets)
//!
//! Explicit template targets, cache-only template/class observations, typed
//! resolution, expected-destination guards, group progress and missing-folder
//! creation extend API v2 / crate 0.2.0. New optional observations default absent
//! and stay omitted for literal records. Native-input policy defaults to Convert;
//! omitted/default Add/Edit policy preserves the previous payload bytes. Literal
//! paths keep their meaning, including braces, percent, dollar and at signs.
//! New query/result/error/target variants require the matching updated core and
//! CLI/desktop/TUI consumers. Existing boxed envelopes and outer enum tags stay
//! unchanged. The favorite-store v4 format is separate; there is no new protocol
//! version constant or negotiation. Resolved native identity belongs only to an
//! explicit resolution/activation result, never to a cached dynamic observation.
//!
//! # Favorite alias paths compatibility (favorite-alias-paths)
//!
//! Alias observations and preview expectations extend API v2 / crate 0.2.0.
//! Optional fields default to none and are omitted when absent; added vectors
//! default empty. Non-alias requests and existing result/error meanings remain
//! unchanged. New classification and error variants, and alias entry itself,
//! require the matching updated core and consumers. An older consumer must never
//! receive raw alias text disguised as a typed destination. Display strings are
//! presentation only; execution uses typed targets and rechecked expectations.
//! `ValidateTransfer.alias_expectation` optionally carries a picker preview's
//! exact native identity; omitted ordinary requests keep their original wire.
//! `ResolvedAliasPath.existing_tabs` optionally carries bounded cached typed tab
//! matches for SwitchTab; missing or empty matches retain the original wire.
//! Completed native children and stale current outcomes carry their own matches.
//! No protocol negotiation or persisted favorite-store schema change is added.
//!
//! # Favorites as transfer destinations
//!
//! Destination-mode folder search, destination resolution, recorded transfer
//! sources and dropped-folder Add extend the existing v2 contract. Older search
//! requests still default to Browse and generation zero. Existing transfer
//! requests keep their scoped source checks; recorded requests explicitly retain
//! their source set until confirmation. Neither preparation nor destination
//! observation submits an operation.
//!
//! New responses include typed availability and the actual source origin.
//! Older readers can ignore these added fields. A newly generated reader requires
//! the updated paired core: [`TransferDraft::origin`] is required, because a
//! legacy response without attribution cannot identify which pane supplied it.
//! New query variants likewise require the updated core; no legacy request
//! variant is removed or renamed. Schema snapshots, generated desktop types and
//! CLI/TUI consumers are updated together within this v2 surface.
//! Hotlist entries additionally carry optional cache-only destination data for
//! bounded drop menus. Legacy rows decode with no destination; the new shell
//! refuses those rows with a matching-core message. Older readers may ignore
//! the field. The persisted favorite record/store schema is unchanged.
//!
//! # Favorites Quick Access compatibility
//!
//! Quick-menu observations, saved-folder annotations, argument-aware binding
//! details and conflict previews add to frontend API v2 / crate 0.2.0. Old
//! RebindKey requests with omitted or null args retain parameter-free behavior;
//! old Execute requests omit binding_chord. New response observations default
//! to empty or none, and saved_folder is omitted when none. Existing bindings
//! retain every chord. Missing binding_details never implies a picker shortcut.
//! New query variants require the updated paired core. FavoriteRecord and the
//! persisted version-2 favorite store remain unchanged.
//!
//! Wire additions do not promise keymap downgrade compatibility: older parsers
//! reject Meta chords, older catalogs lack hotlist.quick_menu, and older desktop
//! resolvers cannot dispatch targeted favorite shortcuts. Remove those overrides
//! with this build before downgrading; an older CLI cannot reset an unparseable
//! Meta chord. After downgrading, recover by removing the affected overrides
//! from the user keymap file while the application is closed.
//!
//! # Folder outline compatibility (favorites-only-picker)
//!
//! `FolderSearchArgs::outline` asks folder search for one ordered list of
//! headings, folders and pairs. It defaults to off and is omitted when off;
//! such a request, and its reply, keep their earlier bytes and meaning. With
//! it on, `offset` and `len` count outline positions, `rows` and `pairs` hold
//! only what this page's positions point at, and `more` is about positions.
//! `total` and `pairs_total` still count matching folders and pairs. Folding a
//! group changes the revision of an outline reply only.
//!
//! The quick menu lists favorites and project folders only:
//! `FolderQuickMenuSection::Recent` and `::Suggested` were removed, and
//! `sections` holds at most 13 entries. Older clients that expect those two
//! kinds simply receive none; a newer client cannot read an older core's menu
//! that still has them, so core and its paired frontends move together.
//!
//! # Favorite places compatibility (favorite-places)
//!
//! Pairs, per-target view presets, group tabs and Undo open extend frontend
//! API v2 / crate 0.2.0 additively. A folder record has no `kind` and keeps
//! its earlier JSON and TOML bytes; a pair is `kind = "pair"` with `left` and
//! `right` [`FavoritePlaceTarget`]s, each with an optional
//! [`FavoriteViewPreset`]. Old `hotlist.go`, `folders.resolve`, destination
//! and Add requests without the new fields keep their meaning. What an
//! existing caller should know:
//!
//! - **New variants require the updated paired core.** [`QueryResult::PairOpen`],
//!   [`QueryResult::GroupOpen`], [`QueryResult::UndoOpen`], the
//!   `hotlist.open_group` and `hotlist.undo_open` commands, and the distinct
//!   refusals [`ApiErrorKind::PairSideInvalid`],
//!   [`ApiErrorKind::PairSideRequired`], [`ApiErrorKind::GroupExceedsTabLimit`],
//!   [`ApiErrorKind::GroupEmpty`], [`ApiErrorKind::GroupNothingOpened`] and
//!   [`ApiErrorKind::NothingToUndoOpen`] are new; a stale capture stays
//!   [`ApiErrorKind::FolderTargetStale`]. An older client that receives one
//!   fails to decode that answer rather than misreading it; an older core
//!   refuses the new commands as unknown. No variant was removed or renamed.
//! - **Observations add defaulted fields.** [`HotlistEntry`] gains `kind`,
//!   `view` and `pair`; [`FolderSearchWindow`] gains `pairs`, `pairs_total`
//!   and `groups` (each group's eligible count). For a pair, `HotlistEntry`
//!   `target`/`path` repeat the left side only so earlier decoders still
//!   parse; a reader built for folders only would show a pair as its left
//!   folder, so every in-tree consumer reads `kind` and `pair`. Folder search
//!   rows never carry pairs.
//! - **Outcomes are bounded and typed.** Pair sides and at most
//!   [`PLACE_GROUP_TAB_LIMIT`] group entries report [`PlaceOpenOutcome`]s
//!   with their tab IDs; remaining eligible entries are a `not_attempted`
//!   count. Connection acceptance is `pending_connection`, never `opened`.
//!   `undo_available` states whether an Undo-open receipt exists.
//! - **Place writes carry the revision.** `hotlist.add` with a pair or preset
//!   `record` requires `expected_revision` (`FavoriteValidation { field:
//!   "expected_revision" }` otherwise); `hotlist.edit` already requires it. A
//!   stale revision is `FavoriteConflict`, and presets meet the store's
//!   bounds (a 1-256 byte filter without control characters) at the
//!   boundary. A legacy folder Add without a preset still needs no revision.
//! - **Add both panes is a capture form.** `hotlist.add { both_panes }` takes
//!   the two panes' captured active tabs and saves a pair (left pane's folder
//!   on the left); it needs `expected_revision` like any pair Add. A pane with
//!   no durable folder target refuses with `FavoriteValidation { field:
//!   "left" | "right" }`, a moved tab is `FolderTargetStale`.
//! - **Availability is a query.** [`Query::PlaceAvailability`] answers
//!   [`QueryResult::PlaceAvailability`]: for Add both panes, Open group as
//!   tabs (the named `group_id`) and Undo open, `available` or the typed
//!   [`PlaceUnavailable`] reasons (each non-durable pane, an empty or unknown
//!   group, no receipt). Cache-only; an older core refuses the query as
//!   unknown.
//! - **No credentials.** A remote side is a typed saved-connection ID plus
//!   relative path; its display path is a URI, never a mount path.
//!
//! The persisted store writes version 3 only while a pair or preset exists,
//! after backing up the version-2 file. `FavoriteRecord { target, .. }` is a
//! Rust API break (the target moved into [`FavoritePlace`]); schema
//! snapshots, generated desktop types and in-tree consumers move together.
//!
//! # Route union compatibility (workspace-network-browser)
//!
//! A pane tab used to be a directory path. It is now a [`PaneRoute`] union —
//! `file` (the previous meaning, plus optional authoritative `remote`
//! identity), `network` (a catalogue view) and `server` (one SMB host). What
//! that means for an existing caller:
//!
//! - **Existing File commands and queries keep their meanings.** Nothing that
//!   worked on a directory changed shape or behaviour on a `file` route.
//! - **File-only queries refuse the new routes with a typed error** rather
//!   than answering an empty or invented listing:
//!   [`ApiErrorKind::NotFileRoute`] from `ListWindow`, `PaneChrome`,
//!   `SelectionSummary`, `ExportFiles`, `PropertiesRoute` and the file
//!   commands. A caller that used to assume "every tab lists files" must
//!   branch on the tab's `route` (or handle that error), and
//!   [`TabSnapshot::path`] is `null` on a catalogue route.
//! - **Additive on the wire.** `Query::NetworkCatalogue` /
//!   `Query::DiscoveryStatus`, `Command::NavigateRoute` /
//!   `Command::SetCatalogueCursor`, and the `locations.*` catalogue commands
//!   are new variants; no existing variant was removed or renamed, so an
//!   older frontend keeps working against a newer core for everything it
//!   already asked for. The reverse is not true: a newer frontend asking for
//!   a catalogue is refused by an older core as an unknown variant.
//! - **Events are unchanged and stay invalidation-shaped.**
//!   `Event::LocationsChanged` carries a generation, not a payload; the
//!   snapshot queries above are authoritative on re-read.
//!
//! Schema snapshot (`src/snapshots/`), the generated TypeScript bindings and
//! every exhaustive desktop/CLI/TUI match move together with this union —
//! that is the P2 regression contract, not an inconvenience.
//!
//! # Recovery/restore state and controls (workspace-network-recovery)
//!
//! [`PaneRoute::Unavailable`] (workspace-network-recovery, group 2) already
//! put the typed route on the wire; this slice adds the shared read/control
//! surface around it plus the **changed startup/restore behavior** it
//! depends on. What that means for an existing caller:
//!
//! - **The Unavailable route and its typed refusal are unchanged here.** A
//!   pane on [`PaneRoute::Unavailable`] still refuses legacy file-only
//!   commands with [`ApiErrorKind::UnavailableRoute`] — this slice adds
//!   nothing to that contract, only ways to observe and act on *why*.
//! - **Additive on the wire.** [`Query::RecoverySnapshot`],
//!   [`Query::RestoreSnapshot`], [`Command::StopRecoveryAttempt`] and
//!   [`Event::RecoveryChanged`] are new variants; [`Observation::waiting`]
//!   (group 3.5) and the recovery-window constants
//!   ([`CONNECTION_ATTEMPT_DEFAULT_WINDOW`]/[`CONNECTION_ATTEMPT_MAX_WINDOW`],
//!   reused rather than duplicated) are likewise additive. No existing
//!   variant, field or refusal was removed, renamed or narrowed, so an older
//!   frontend keeps working against a newer core for everything it already
//!   asked for. The reverse is not true: a newer frontend asking for a
//!   recovery snapshot or Stop is refused by an older core as an unknown
//!   variant.
//! - **What an older client (built before this slice) now observes at
//!   startup — this is the one real behavior change, not merely an
//!   addition:**
//!   - Restore no longer waits for saved remote connects to settle before
//!     returning. An older client that assumed "the synchronous restore
//!     return already reflects every reconnect outcome" now sees a
//!     `WorkspaceRestoreReport.auto_reconnect` that is a **best-effort
//!     snapshot, almost always empty for an attempt still in flight** — it
//!     must poll afterward (now possible on the wire via
//!     [`Query::RestoreSnapshot`]; in-process callers already had
//!     `Workspace::poll_auto_reconnect`) to see the settled outcome. Local
//!     and catalogue tabs are usable immediately either way — that part
//!     only got faster, never slower.
//!   - A known-remote tab that cannot open at restore time now becomes
//!     [`PaneRoute::Unavailable`] (retaining its destination/endpoint
//!     intent) instead of silently falling back to a local safe root. An
//!     older client that assumed "a restored tab is always a `file` route"
//!     must handle the Unavailable route the same way it already must for
//!     a live connection loss — this is not a new *kind* of route to
//!     handle, only a new *moment* it can appear.
//! - **Events stay invalidation-shaped.** [`Event::RecoveryChanged`] carries
//!   only a generation, exactly like [`Event::LocationsChanged`] /
//!   [`Event::ConnectionAttemptsChanged`]; [`Query::RecoverySnapshot`] /
//!   [`Query::RestoreSnapshot`] are authoritative on re-read, and a read
//!   that finds nothing new never republishes (the same discipline
//!   `Query::ConnectionAttempts` already documents).
//!
//! Schema snapshot, generated TypeScript bindings and every exhaustive
//!
//! # Trash route and inventory window (trash-browse-and-restore)
//!
//! [`PaneRoute`] gains the additive `trash` variant (`PaneRoute::Trash`), which
//! is session-scoped and never persisted to `session.toml`. What this means for
//! existing callers:
//!
//! - **Existing File, Network, Server and Unavailable routes are unchanged.**
//!   Callers that never open Trash see no behaviour or payload change.
//! - **File-only queries and commands refuse a Trash tab with
//!   [`ApiErrorKind::NotFileRoute`]** (same contract as catalogue routes). On a
//!   Trash tab, `file.trash` (`F8` / `Delete`) refuses with
//!   [`ApiErrorKind::AlreadyInTrash`] naming `Shift+Delete`.
//! - **Additive on the wire.** [`Query::TrashWindow`],
//!   [`QueryResult::TrashWindow`], [`Event::TrashUpdated`], the Trash cursor /
//!   selection / filter / sort / refresh / OS-trash-open commands,
//!   [`JobInfo::recreated_parents`], the typed `Trash*` [`ApiErrorKind`]
//!   variants, and the 4 trash [`ItemFailureKind`] variants are all additive.
//! - **Bounded and opaque.** Rows carry opaque platform-minted keys and lossy
//!   display fields; native filename byte arrays and payload paths never cross
//!   the API. Commands carry a bounded [`TrashCapture`], never item-key arrays.
//!   [`Event::TrashUpdated`] carries only `(pane, tab, generation)`.
//! - **Exhaustive consumers** in `quickthorn-core`, `quickthorn-cli`, `quickthorn-desktop`
//!   (including regenerated TypeScript bindings), and `quickthorn-tui` are updated in
//!   the same change alongside the schema snapshot.
//!
//! # Find close-results and walk outcome (workspace-find-redesign)
//!
//! Additive on the wire: no variant, field or refusal was removed, renamed or
//! narrowed, so an older frontend keeps working against a newer core. What an
//! existing caller should know:
//!
//! - **`find.close_results` is a new registry command** (`Command::Execute`,
//!   optional `{"tab": <TabId>}`; omitted = the active tab). It returns that
//!   tab from its find-results overlay to its own folder listing without
//!   navigating, activating the tab or cancelling the search. The catalog has
//!   no generic availability field, so availability is stated in the
//!   command's description and **enforced by the handler**: a tab that does
//!   not show find results (already closed, or a catalogue/unavailable
//!   route) is a successful no-op, while a missing tab id is refused with
//!   [`ApiErrorKind::UnknownTab`] and never retargeted. An older core refuses
//!   the id as an unknown command.
//! - **[`FindResult::outcome`] and [`FindResult::query`] are new, defaulted
//!   fields.** A payload without them (an older core) deserializes as
//!   [`FindOutcome::Unknown`] / `None`; `Unknown` means "not reported", never
//!   "the walk was exhausted".
//! - **A stop keeps its legacy reading.** `find.stop` still settles the window
//!   as `complete: true` with phase `Complete` ("a poller may stop"), exactly
//!   as before; only [`FindResult::outcome`] / [`FindStatus::outcome`]
//!   (`stopped` vs `exhausted` vs `failed`) tells a partial stop from an
//!   exhausted walk. See [`FindOutcome`] for the full mapping.
//! - **[`Query::FindStatus`] is a new, row-free observation** answering
//!   [`QueryResult::FindStatus`] (session identity, counts, phase, outcome,
//!   failure, submitted [`FindQueryInfo`]) for a background status control;
//!   it never allocates a hit window. An older core refuses it as an unknown
//!   variant.
//! - **Two refusals.** Naming a replaced session in `Query::FindStatus` is
//!   refused with the new [`ApiErrorKind::StaleFindSession`]
//!   (`expected`/`actual` session ids); with no find session at all it is
//!   refused with the existing [`ApiErrorKind::NoFindSession`], like
//!   [`Query::Find`].
//!
//! # System name index compatibility (indexed-name-search)
//!
//! Indexed Find extends API v2 / crate 0.2.0. Omitted criteria use the
//! workspace setting at submission. An older settings snapshot or submitted
//! query reads as off, and older per-root status reads as walk.
//! [`FindOutcome::CompleteFromIndex`] distinguishes a finished index search
//! from folder exhaustion. The new status query, outcome and refusal require
//! a matching updated core and frontend.
//!
//! # Find criteria and coverage (workspace-find-redesign)
//!
//! Relative to the contract above, `find.start` takes one typed criteria
//! model and find reports what it covered. Every new field is optional on
//! the way in and defaulted on the way out, so an older frontend keeps
//! working; an older core ignores the new `find.start` fields (a newer
//! frontend must not send them to one) and refuses the new queries as
//! unknown variants. What an existing caller should know:
//!
//! - **Criteria.** Beside the original arguments `find.start` takes `scope`
//!   ([`FindScope`]: current pane, both panes, the active pane's selected
//!   folders, or custom `roots` — [`FindRoot`], at most [`FIND_MAX_ROOTS`]),
//!   `name_mode` ([`FindNameMode`]), `name_target` ([`FindNameTarget`]),
//!   `name_match_case`, `content_mode` ([`FindContentMode`]: contains, not
//!   contains, regex), `content_match_case`, `content_whole_word`,
//!   `extension_groups` (ids of the versioned table
//!   [`Query::FindExtensionGroups`] returns), `modified` ([`FindModified`]:
//!   within / older than an age, or a calendar range in this machine's local
//!   zone), `hidden` ([`FindHidden`]), `exclude_files` and `exclude_folders`
//!   (basename wildcards; an excluded folder is pruned before it is listed;
//!   nothing is excluded by default — [`FIND_COMMON_PROJECT_EXCLUDED_FOLDERS`]
//!   is an opt-in preset). Every criterion is applied; none is ignored.
//! - **Legacy arguments keep their meaning** when the new fields are omitted:
//!   `root` = `scope: custom` with that root, `match_case` = both case flags,
//!   `regex` = `name_mode: regex`, `whole_words` = `content_whole_word`,
//!   `modified_within_days: n` = `within n days`. A legacy flag set together
//!   with a new field that disagrees is refused naming the field.
//! - **New refusal kind** [`ApiErrorKind::InvalidFindCriteria`]
//!   `{ field, problem }` ([`FindCriteriaProblem`]): malformed values
//!   (including a custom root with `.` / `..` segments, and a range zone other
//!   than `local` or this machine's zone id), limits, contradictions, regexes
//!   that do not compile (`name` or `content`). **Changed:** a name regex that
//!   does not compile was `InvalidArguments`; unknown `find.start` argument
//!   keys, ignored before, are refused, so a misspelled criterion cannot read
//!   as no criterion.
//! - **Submitted criteria.** [`FindQueryInfo`] grows the same fields; the
//!   legacy fields keep being filled. `roots` are the folders the scope
//!   resolved to at submission (path + remote identity); a calendar range
//!   records this machine's zone identifier verbatim (or `local` when the
//!   identifier would not fit [`FIND_TIMEZONE_MAX_BYTES`]), so resubmitting
//!   the recorded criteria reopens the same search.
//! - **Roots.** Scopes and relative ages resolve once, at submission. Each
//!   folder is listed once: a repeated root is `duplicate`, and a root inside
//!   another is searched as its own root, never also from the enclosing one.
//!   Root identity is the provider-qualified path compared name by name the
//!   way the provider resolves names — ignoring case where it does (the local
//!   provider on Windows), exactly elsewhere (POSIX local, SFTP). Aliases that
//!   names cannot reveal (symlinks, junctions, bind mounts) are not resolved:
//!   two such spellings of one folder are searched as two roots. One root
//!   failing does not fail the others.
//! - **Coverage.** [`FindResult`] and [`FindStatus`] carry [`FindCoverage`]:
//!   one [`FindRootStatus`] per submitted root; intentional exclusions
//!   (`excluded_folders`, `excluded_files`); skips by reason
//!   (`skipped_unknown_metadata`, `skipped_unreadable`,
//!   `skipped_invalid_encoding`, `skipped_binary`, `skipped_over_limit`,
//!   `skipped_listing_failures`); `content_reads`; and `complete`. The
//!   [`FindOutcome`] contract is unchanged: a search with a failed or partial
//!   root still ends `exhausted`, and [`FindStatus::failure`] is set only
//!   when the search itself failed. `complete` is what says everything was
//!   searched; absent from an older core it reads `false` (unknown).
//! - **Content.** Content search covers UTF-8 text read in bounded chunks. A
//!   `not_contains` hit needs a complete read of valid text without a match;
//!   unreadable, invalid UTF-8, binary and over-limit files are skipped and
//!   counted in every content mode, never hits. **Changed:** at most
//!   [`FIND_CONTENT_SCAN_LIMIT_BYTES`] (1 GiB) of a file is inspected, so a
//!   `contains` match past it is no longer found.
//! - **New queries.** [`Query::FindExtensionGroups`] →
//!   [`QueryResult::FindExtensionGroups`] (needs no workspace), and
//!   [`Query::FindSkipped`] → [`QueryResult::FindSkipped`]: the session's
//!   skipped entries in walk order with a typed [`FindSkipReason`], at most
//!   [`FIND_SKIPPED_PAGE_MAX`] per page and [`FIND_SKIPPED_RETAINED_MAX`]
//!   retained (counts go on past that, flagged `more_not_retained`).
//! - **Saved searches (additions only).** Registry commands
//!   `find.saved.save` (`{name, criteria, overwrite?}` — `criteria` is a
//!   `find.start` argument object), `find.saved.rename` (`{name, new_name}`)
//!   and `find.saved.delete` (`{name}`), and queries
//!   [`Query::SavedSearches`] → [`QueryResult::SavedSearches`]
//!   ([`SavedSearchInfo`]) and [`Query::SavedSearch`] →
//!   [`QueryResult::SavedSearch`] ([`SavedSearchDraft`]: the name, a
//!   [`FindCriteriaDraft`] — complete criteria in canonical form that
//!   `find.start` accepts verbatim — and one [`SavedSearchRootState`] per
//!   custom root). None of them starts, stops or replaces a find session.
//!   At most [`SAVED_SEARCHES_MAX`] entries; names at most
//!   [`SAVED_SEARCH_NAME_MAX_BYTES`] UTF-8 bytes, trimmed, unique
//!   case-insensitively; a saved `name` / `content` text at most
//!   [`FIND_QUERY_TEXT_MAX_BYTES`] (refused, never cut). New refusal kinds:
//!   [`ApiErrorKind::SavedSearchNameInvalid`] ([`SavedSearchNameProblem`]),
//!   [`ApiErrorKind::SavedSearchNameTaken`],
//!   [`ApiErrorKind::UnknownSavedSearch`],
//!   [`ApiErrorKind::SavedSearchLimitReached`],
//!   [`ApiErrorKind::SavedSearchSyntax`],
//!   [`ApiErrorKind::SavedSearchUnsupportedVersion`] and
//!   [`ApiErrorKind::SavedSearchIo`]; invalid criteria are the existing
//!   [`ApiErrorKind::InvalidFindCriteria`] naming the `find.start` field.
//!   **Persisted schema:** `saved-searches.json` is versioned (v1, schema on
//!   `quickthorn_core`'s saved-search store). A file declaring another version is
//!   reported and never overwritten — an older core refuses every mutation of
//!   a newer file rather than downgrading it. An older core refuses the new
//!   queries as unknown variants and the new command ids as unknown commands.
//!   **List answer carries the criteria (additive, 7.3 follow-up):**
//!   [`SavedSearchInfo`] gains the optional `criteria` ([`FindCriteriaDraft`]),
//!   so the Saved page summarizes the whole list from one
//!   [`Query::SavedSearches`] instead of one [`Query::SavedSearch`] per entry
//!   (each of which re-reads and re-validates the file). A client must treat
//!   an absent `criteria` (an older core) as "load the entry to see it";
//!   [`Query::SavedSearch`] is still how a draft with its root states is
//!   loaded.
//! - **Recent criteria (additions only).** A typed setting
//!   `[find] record_recent_searches` (default `false`: criteria can hold
//!   private content text) — [`Command::UpdateSettings`] gains the optional
//!   `record_recent_searches` field and [`SettingsSnapshot`] the `find`
//!   section ([`FindSettingsSnapshot`], `#[serde(default)]`, so an older
//!   snapshot still parses). While it is on, every successful `find.start`
//!   records its criteria in canonical form ([`FindCriteriaDraft`]; a pane
//!   scope kept as the scope, `custom` roots with the remote identity they
//!   resolved to, never a credential) at the front of a history of at most
//!   [`RECENT_SEARCHES_MAX`], a resubmission moving to the front instead of
//!   repeating; refused or invalid starts are never recorded, and a failed
//!   recording never fails the search ([`RecentSearchList::record_error`]
//!   reports it). Setting it to `false` clears the history first. New:
//!   [`Query::RecentSearches`] → [`QueryResult::RecentSearches`]
//!   ([`RecentSearchList`]), [`Query::RecentSearch`] →
//!   [`QueryResult::RecentSearch`] ([`RecentSearchDraft`] — loading starts
//!   nothing), the registry command `find.recent.clear`, and the refusal
//!   [`ApiErrorKind::UnknownRecentSearch`]. Promoting a recent entry is
//!   `find.saved.save` with its draft, under the saved-search name rules.
//!   **Persisted schema:** the history is its own versioned file beside
//!   `saved-searches.json` (`saved-searches.recent.json`, v1), so the
//!   saved-searches schema stays v1 and recording never rewrites explicit
//!   saves; its read errors reuse the saved-search file kinds with the
//!   history file as the target, and a newer history file is preserved. An
//!   older core ignores the unknown settings key (and drops it on its next
//!   settings save, which leaves recording off), refuses the new queries as
//!   unknown variants and the new command id as an unknown command.
//! - **Hit identity and result refinement (additions only).** Every collected
//!   hit has a stable id within its session — its discovery number, the same
//!   number as its index in the legacy [`Query::Find`] window — and ids pair
//!   with the session identity ([`FindStatus::session`]). New:
//!   [`Query::FindResults`] → [`QueryResult::FindResults`]
//!   ([`FindResultsPage`]: bounded pages of the complete collected set,
//!   filtered and sorted in core — [`FindResultSort`], deterministic
//!   tie-break by hit id — with `filtered` and `collected` counts, a
//!   `view_generation` and the result cursor by hit id); registry commands
//!   `find.refine` (`{session?, filter?, sort?, descending?}` — replaces the
//!   whole view spec; the filter is case-insensitive text matched against
//!   each hit's name and full path, `;` alternatives and `*`/`?` wildcards
//!   as in `find.start`'s `text` name mode, at most
//!   [`FIND_QUERY_TEXT_MAX_BYTES`]) and `find.set_cursor`
//!   (`{session, hit}`); `find.jump` gains `hit` and `session`. None of
//!   them lists, stats or reads anything, and none starts a walk. New
//!   refusal kind [`ApiErrorKind::StaleFindView`] (a page pinned to a view
//!   generation that a refine or a live read has moved past). A named
//!   replaced session is [`ApiErrorKind::StaleFindSession`]; a hit id past
//!   the session's hits is [`ApiErrorKind::FindHitOutOfRange`] — never
//!   another hit.
//! - **Legacy index semantics are kept, not versioned away.** `find.jump`
//!   `{index}`, [`Query::Find`] and [`FindResult::find_cursor`] keep
//!   addressing the unfiltered session in discovery order, whatever the
//!   refined view shows (an index is therefore the hit id). `find.jump` with
//!   both `index` and `hit`, or `hit` without `session`, is refused with
//!   [`ApiErrorKind::InvalidArguments`]. The result cursor now lives in the
//!   find session (by hit id) instead of a workspace-wide index, so it goes
//!   with its session; a fed pane's cursor still moves it (a fed pane shows
//!   the collected session in discovery order, so its row number is the hit
//!   id). `find.feed_to_listbox` feeds the collected session, never the
//!   refined view. **Changed:** unknown `find.jump` keys, ignored before,
//!   are refused, so a misspelled hit id cannot read as "jump to the
//!   cursor". An older core refuses the new query as an unknown variant,
//!   the new command ids as unknown commands, and ignores `find.jump`'s new
//!   keys (a newer frontend must not send them to one).
//! - **Hit preview (additions only).** New: [`Query::FindPreview`]
//!   (`{session, hit}`, both required) → [`QueryResult::FindPreview`]
//!   ([`FindPreview`]): bounded text context for one hit, read lazily when
//!   asked through the viewer's text seam — at most
//!   [`FIND_PREVIEW_SCAN_MAX_BYTES`] scanned for the search's first content
//!   match (its own case / whole-word / regex rules), then
//!   [`FIND_PREVIEW_CONTEXT_LINES`] lines on each side (or the first
//!   [`FIND_PREVIEW_LEADING_LINES`] lines when there is no match to centre
//!   on), each line clipped to [`FIND_PREVIEW_LINE_MAX_BYTES`]. The answer
//!   echoes `session` and `hit`, flags a file whose size or modified time
//!   changed since the search (`changed` — the content is then the file as
//!   it is now), and says why a folder, binary file, image or document has
//!   no text ([`FindPreviewUnsupported`]) or why a read failed (the typed
//!   [`ApiError`]). It never lists anything or starts a walk; stale
//!   sessions and unknown ids reuse [`ApiErrorKind::StaleFindSession`] /
//!   [`ApiErrorKind::FindHitOutOfRange`]. An older core refuses the query as
//!   an unknown variant.
//! - **Every submitted root on a fed pane (additive field).**
//!   [`FindResultsInfo`] (the pane chrome's `find_results`) gains `roots`:
//!   every root the search was submitted with, in submitted order, next to
//!   the existing `root` (the first, for the badge). A pane names each hit
//!   relative to the root it was found under — the longest containing root
//!   when they nest — instead of showing an absolute folder for a hit under
//!   a later root. The field defaults to empty, so an older core's chrome
//!   still parses; a newer frontend then falls back to `[root]`. An older
//!   frontend ignores the field.
//!
//! # Folder suggestions (additive v2)
//!
//! [`Query::FolderSuggestions`], the `Suggested` folder source, the
//! suggestion command arguments and outcomes, and the suggestion error kinds
//! extend API v2 / crate 0.2.0. There is no protocol version constant.
//! `folders.forget_suggestion` answers [`QueryResult::ForgetSuggestion`] and
//! `folders.clear_suggestions` answers [`QueryResult::ClearSuggestions`].
//! Suggestion-control changes through `UpdateSettings` answer
//! [`QueryResult::SuggestionSettingsUpdated`] with a History outcome when both change.
//! History-only retention changes answer [`QueryResult::HistorySettingsUpdated`].
//! Until a suggestions store is attached, the observation is `not_attached`
//! and those commands answer [`ApiErrorKind::SuggestionsStoreInactive`].
//!
//! # Computed directory size (additive v2)
//!
//! [`Row::dir_size_computed`] marks a directory row whose `size` is a
//! recursive total computed by `select.toggle_size` or a `done` total of a
//! retained space-usage scan (ADR-0149). It defaults to `false`, so a row from
//! an older core reads as "directory size unknown" — the same thing a frontend
//! showed before the flag existed. [`Row::dir_size_pending`] (also defaulted to
//! `false`) marks a directory row while `select.toggle_size` is still computing
//! its first total.
//!
//! # Space usage (additive v2)
//!
//! [`WindowResult::usage`] (`Option<UsageWindow>`, defaulted and skipped when
//! `None`), [`UsageWindow`], [`UsageEntry`], [`UsageState`], [`UsageRunState`],
//! [`Event::SpaceUsageChanged`], and [`ApiErrorKind::SpaceUsageUnsupported`]
//! extend API v2 / crate 0.2.0 additively. Older payloads without `usage`
//! deserialize with `usage: None`, and when no scan covers a folder `usage` is
//! omitted from the wire. [`Event::SpaceUsageChanged`] is global and
//! invalidation-only (monotonic `generation` only, no paths or progress); a
//! missed event is recovered by re-querying [`Query::ListWindow`].

//! Recorded favorite health, current-target identity status and typed relocation
//! lookup/confirmation extend API v2 / crate 0.2.0 additively. Old rows omit the
//! optional observations; new producers emit meaningful identity status. Health
//! days are local YYYY-MM-DD strings, not UTC instants. Raw native identity stays
//! private. Relocation tokens are opaque, workspace-local rights; clients echo
//! them unchanged and use expires_at only for display. Updated results retain
//! both ordinary mutation/Undo and the nested connection/listing open outcome.

mod bindings;
mod cmdline;
pub use cmdline::*;
mod suggestions;
pub use bindings::{
    BindingHostWarning, BindingPreview, BindingPreviewComposition, BindingPreviewHost,
    BindingPreviewMap, BindingQuickKeyOverlap, CommandBindingDetail, DisplacedCommandBinding,
    FavoriteBindingTarget,
};
pub use suggestions::{
    ClearSuggestionsArgs, ClearSuggestionsOutcome, ExclusionPurgeOutcome,
    FolderSuggestionContracts, FolderSuggestionRecord, FolderSuggestionsStatus,
    FolderSuggestionsWindow, ForgetSuggestionArgs, ForgetSuggestionOutcome, SuggestionDecimal,
    SuggestionSettingsTransition,
};
mod catalogue;
mod diff;
mod favorite_health;
mod favorites;
mod file_colors;
mod git_file;
pub use file_colors::*;
mod sync;
pub use diff::*;
pub use git_file::*;
pub use sync::*;
mod trash;
pub use trash::*;
mod favorites_interchange;
mod favorites_interchange_query;
mod find_index;
pub use favorite_health::{
    FavoriteFailureCause, FavoriteHealthObservation, FavoriteHealthOutcome, FavoriteIdentityStatus,
    FavoriteIdentityUnsupportedReason,
};
pub use favorites_interchange::*;
pub use find_index::{
    FindIndexAvailability, FindIndexBackend, FindIndexCoverage, FindIndexCoverageReason,
    FindIndexFallbackReason, FindIndexFreshness, FindIndexMode, FindIndexProbe,
    FindIndexRootStatus, FindIndexSetting, FindIndexStatus, FindIndexUnavailableReason, FindSource,
};
mod project_places;
pub use project_places::*;
mod managed;
mod storage;
pub use managed::*;
pub use storage::*;
mod folder_tree;
mod routes;
mod viewer_preview;
pub use catalogue::{
    CatalogueCapabilities, CatalogueMount, CatalogueProtocol, CatalogueQuery, CatalogueResult,
    CatalogueRow, CatalogueWindow, DiscoveryCompletion, DiscoveryObservation, DiscoveryStatus,
    DiscoveryStatusSnapshot, ObservationState, CATALOGUE_DEFAULT_LEN, CATALOGUE_MAX_LEN,
};
pub use viewer_preview::{
    DocumentPreview, FormattedTextPreview, KeyValueFormat, KeyValueItem, KeyValueKind,
    KeyValuePreview, KeyValueSection, MarkdownAlignment, MarkdownKind, MarkdownNode,
    MarkdownPreview, PdfPageAction, PdfPageSnapshot, PdfPreviewFallback, PdfPreviewSnapshot,
    PreviewFallback, TableWindow, ViewPdfPageArgs, ViewerDocumentKind, ViewerDocumentPreview,
};
mod dynamic_targets;
pub use dynamic_targets::{
    CreatedMissingFolder, DynamicDraftWarning, DynamicPairExpectation, DynamicPairResolutions,
    DynamicPairSideError, DynamicResolutionFacts, DynamicResolutionOutcome,
    DynamicResolutionProgress, DynamicResolutionRef, DynamicResolutionStatus, DynamicResolveArgs,
    DynamicResolveSource, DynamicTargetClass, DynamicTargetError, DynamicTargetObservation,
    DynamicTargetResolution, HotlistCreateMissingFolderArgs, InvalidResolvedPathCause, KnownFolder,
    MissingFolderBlockedBy, MissingFolderCreationResult, MissingFolderCreationStatus,
    MissingFolderPlan, NativeVariablePolicy, NewestResolutionFact, TemplateProblem,
    UnsupportedLocationCause,
};

fn dynamic_pair_errors_empty(errors: &[DynamicPairSideError]) -> bool {
    errors.is_empty()
}

pub use favorites::{
    AliasCompletion, AliasCompletionWindow, AliasPathError, AliasPathExpectation,
    AliasPathInvalidReason, AliasPathOutcome, AliasSuggestion, AliasTokenObservation,
    AliasUnavailableCause, CapturedFolderPane, DroppedFavoriteDraft, FavoriteBindingArgs,
    FavoriteCommandContracts, FavoriteGroup, FavoriteMutation, FavoriteMutationArgs,
    FavoriteMutationResult, FavoritePathSegment, FavoriteQuickKey, FavoriteRecord,
    FavoriteRelocationChoice, FavoriteRelocationObservation, FavoriteStoreState, FavoriteTarget,
    FindAliasExpectation, FolderAvailability, FolderCancelArgs, FolderCompletionArgs,
    FolderCompletionRow, FolderCompletionWindow, FolderConnectionObservation,
    FolderDestinationArgs, FolderDestinationAvailability, FolderDestinationInput,
    FolderDestinationResolution, FolderEntryObservation, FolderExistingTab, FolderFavoriteDraft,
    FolderOpenArgs, FolderOpenContext, FolderOpenMode, FolderOpenResult, FolderOutline,
    FolderOutlineItem, FolderOutlineSection, FolderOutlineSectionKind, FolderPickerBindings,
    FolderQuickMenu, FolderQuickMenuRow, FolderQuickMenuSection, FolderRemoteDraft,
    FolderResolveArgs, FolderSearchArgs, FolderSearchMode, FolderSearchRow, FolderSearchSource,
    FolderSearchWindow, FolderTransferDestination, FolderWorkStatus, HotlistAddArgs,
    HotlistAddFields, HotlistGoArgs, HotlistGoCommandArgs, HotlistRelocateArgs,
    HotlistRelocateResult, HotlistWindow, RelocationStaleReason, ResolvedAliasPath,
    ResolvedFolderDestination,
};
pub use favorites::{
    FavoriteGroupSummary, FavoriteHiddenEntries, FavoriteLanding, FavoritePairKind,
    FavoritePairSideRow, FavoritePairSides, FavoritePlace, FavoritePlaceTarget, FavoriteRecordKind,
    FavoriteSortDirection, FavoriteSortKey, FavoriteViewPreset, FavoriteViewSort,
    FolderSearchPairRow, GroupEntryOutcome, GroupNothingOpened, GroupOpenResult, GroupOpenStatus,
    HotlistFoldGroupsArgs, HotlistOpenGroupArgs, PairOpenMode, PairOpenResult, PairSide,
    PairSideOutcome, PlaceAvailability, PlaceCommandState, PlaceOpenOutcome, PlaceSkipReason,
    PlaceUnavailable, UndoOpenResult, UndoOpenTab, UndoOpenTabOutcome, PLACE_GROUP_TAB_LIMIT,
};
pub use folder_tree::*;
pub use routes::{NetworkRouteView, PaneRoute, RemoteRouteIdentity, UnavailableCause};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Serializable virtual-path representation crossing the frontend API boundary.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct VPathRepr(String);

impl VPathRepr {
    /// Create a path representation from any string-like value.
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }

    /// Borrow the path as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for VPathRepr {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for VPathRepr {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl AsRef<str> for VPathRepr {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// Opaque, stable identity for one open tab, addressed across the frontend
/// boundary instead of a directory path.
///
/// Phase 2's fix for the ambiguity `quickthorn_core::dispatch`'s Phase-0 doc
/// comment named: two tabs open on the SAME directory could not previously
/// be told apart by a path-addressed query. Minted by
/// `quickthorn_core::workspace::Workspace`'s monotonic counter and never reused
/// for the lifetime of the workspace that issued it. A frontend treats this
/// as opaque: store it, echo it back on later `Query`/`Command` traffic,
/// never infer meaning from its numeric value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct TabId(u64);

impl TabId {
    /// Construct a `TabId` from its raw numeric value.
    ///
    /// `pub` so `quickthorn_core::workspace::Workspace` — which owns tab identity
    /// allocation — can mint one from its monotonic counter. `quickthorn-api` has
    /// no internal caller of its own: it depends on nothing internal
    /// (founding principle P2), so every real construction happens on the
    /// `quickthorn-core` side of the boundary.
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    /// The raw numeric value — for error messages and debug rendering only;
    /// not meant to be interpreted (see the type's doc comment).
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Opaque, stable identity for one queued file operation.
///
/// The same shape as [`TabId`], and for the same reason: a caller **names** a
/// job and never holds one. That is what lets the queue live in another
/// process — a handle could not cross a socket, and ADR-0004 keeps that
/// topology open.
///
/// Minted by `quickthorn_ops::Engine` from a monotonic counter and never reused
/// within one queue. Unlike a `TabId`, a `JobId` outlives the process that
/// created it: the queue is journaled, so an id read back after a restart
/// still names the same job.
///
/// Lives here rather than in `quickthorn-ops` so that the wire types carrying it —
/// job commands, queries and events — need no conversion, exactly as
/// `quickthorn-core` mints `TabId`s that `Query::ListWindow` carries unchanged.
/// `quickthorn-api` depends on nothing internal (P2), so every real construction
/// happens on the engine's side of the boundary.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct JobId(u64);

impl JobId {
    /// Construct a `JobId` from its raw numeric value.
    pub fn new(id: u64) -> Self {
        Self(id)
    }

    /// The raw numeric value — for error messages, journal records and debug
    /// rendering; not meant to be interpreted (see the type's doc comment).
    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "job {}", self.0)
    }
}

/// Which pane a pane-targeted value refers to.
///
/// Moved here from `quickthorn-core` (Phase 2, group 7): it already appeared
/// inside command argument payloads that cross the wire as JSON (e.g.
/// `nav.open_in_other_pane`'s pane argument), so its schema was always part
/// of the public surface even before `quickthorn-api` had a copy of its own.
/// `quickthorn-core` re-exports this one definition (`pub use quickthorn_api::PaneSide`)
/// instead of keeping a second, parallel type with a boundary conversion —
/// see the group-7 report for the reasoning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaneSide {
    /// The left pane.
    Left,
    /// The right pane.
    Right,
}

impl PaneSide {
    /// The other side — `Left.other() == Right` and vice versa.
    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Sort key for [`Command::SetSort`].
///
/// Wire-level mirror of `quickthorn_core::listing::SortKey` — kept as a distinct
/// enum (not shared) because quickthorn-api and quickthorn-core are separate
/// namespaces: quickthorn-api must not leak the engine's internal type across the
/// frontend boundary, and quickthorn-core must not take on a serde/schemars
/// dependency on the wire format just to be queried. `quickthorn_core::dispatch`
/// maps one onto the other at the boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SortKey {
    /// Natural, case-insensitive display name.
    Name,
    /// File extension.
    Ext,
    Size,
    Mtime,
}

/// Sort direction for [`Command::SetSort`].
///
/// Wire-level mirror of `quickthorn_core::listing::SortDirection` — see
/// [`SortKey`]'s doc comment for why this is a distinct type rather than a
/// shared one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SortDirection {
    Asc,
    Desc,
}

/// Palette/enumeration grouping for [`CommandInfo`].
///
/// Wire-level mirror of `quickthorn_core::command::Category` — see [`SortKey`]'s
/// doc comment for why this is a distinct type rather than a shared one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Category {
    Panel,
    Navigation,
    Tabs,
    History,
    Hotlist,
    Cursor,
    Selection,
    Palette,
    /// File operations that go through the operation queue.
    File,
    /// Shell-level presentation settings (`ui.*`).
    Ui,
}

/// Imperative frontend commands (fire-and-forget or await).
///
/// Unless a variant names its own target, it acts on the workspace's
/// currently active pane's active tab — the same "current context" a
/// keybinding acts on. A frontend that wants to act on a specific,
/// possibly-inactive tab first switches to it (`Execute` with a
/// tab/pane-switching command id), then dispatches.
// ponytail: `UpdateSettings` is the large variant (a flat list of optional
// fields). A command is built once per call and moved, never stored in bulk;
// boxing it would change every constructor for no measurable gain.
#[allow(clippy::large_enum_variant)]
#[derive(derive_more::Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Command {
    /// Review recorded failures, or the parked item at this generation.
    RetryElevated {
        job: JobId,
        items: Vec<u32>,
        generation: Option<u64>,
        dry_run: bool,
        expect_digest: Option<String>,
        offset: u32,
        len: u32,
    },
    /// Validate or save managed-folder settings through the same loader as the CLI.
    EditManagedSettings {
        edit: ManagedConfigEdit,
        #[serde(default)]
        dry_run: bool,
    },
    /// Install or remove Quickthorn's user-level daily managed-folders scheduled check.
    SetManagedSchedule {
        enabled: bool,
    },
    /// Save the folder tree layout and apply it to the open workspace.
    SetFolderTreeLayout {
        layout: FolderTreeLayout,
    },
    /// Refresh Git status for worktrees visible when the app regains focus.
    AppFocused,
    SetGitEnabled {
        enabled: bool,
    },
    SetGitDimIgnored {
        enabled: bool,
    },
    /// Choose where Git/SVN status badges appear in file panes.
    SetVcsBadgePosition {
        position: VcsBadgePosition,
    },
    /// Enable or disable external VCS quick actions (TortoiseGit / TortoiseSVN).
    SetVcsQuickActionsEnabled {
        enabled: bool,
    },
    /// Resolve or launch an external VCS quick action against a validated scope or explicit local paths.
    RunVcsQuickAction(Box<VcsQuickActionRequest>),
    /// Save the complete user-command list to `commands.toml` in the user config dir.
    SaveUserCommands {
        commands: Vec<UserCommandDefinition>,
    },
    /// Update `[ui] pinned_commands` directly in `settings.toml`.
    SetPinnedCommands {
        pinned_commands: Vec<String>,
    },
    /// Resolve or execute a saved user command by ID.
    RunUserCommand(Box<UserCommandRunRequest>),
    /// Check the revision and atomically replace the ordered file colour rules.
    SetFileColorRules {
        expected_revision: String,
        rules: Vec<FileColorRule>,
        #[serde(default)]
        dry_run: bool,
        #[serde(default)]
        replace_unloadable: bool,
    },
    OpenGitChanges {
        pane: PaneSide,
    },
    RefreshGitChanges,
    JumpGitChange {
        generation: u64,
        index: usize,
    },
    /// Compare the staged or unstaged version of a Git Changes row in the
    /// file comparison ([`Query::DiffWindow`]). Echo the page `generation`.
    DiffGitChange {
        generation: u64,
        index: usize,
        kind: GitDiffKind,
    },
    /// Quick View shows this Git diff for changed files
    /// ([`Query::QuickViewGitDiff`]); `None` restores the normal preview.
    SetQuickViewGitDiff {
        kind: Option<GitDiffKind>,
    },
    /// Load the first page of a file's commit history, following renames
    /// ([`Query::GitFileHistory`]). Omit `path` for the active cursor file.
    OpenGitFileHistory {
        #[serde(default)]
        path: Option<VPathRepr>,
    },
    /// Load the next page of the open file history.
    LoadMoreGitFileHistory,
    /// Open the viewer on the file as it was in a listed commit.
    ViewGitHistoryCommit {
        generation: u64,
        index: usize,
    },
    /// Compare a listed commit's version of the file with its first parent's
    /// ([`Query::DiffWindow`]).
    DiffGitHistoryCommit {
        generation: u64,
        index: usize,
    },
    /// Blame lines `start..=end` (one-based, at most 500) of the file on disk
    /// ([`Query::GitBlame`]). Omit `path` for the active cursor file. Blame
    /// never runs unless requested.
    BlameGitFile {
        #[serde(default)]
        path: Option<VPathRepr>,
        start: u32,
        end: u32,
    },
    /// Stop the running blame and forget its result.
    CancelGitBlame,
    /// Open a Git branch, tag, or commit as a read-only revision folder in the
    /// requested pane (or the opposite pane when `side` is omitted).
    OpenGitRevision {
        rev: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<PaneSide>,
    },
    /// Stage marked whole files (or explicit worktree-relative `paths`) via the
    /// installed Git executable. Returns [`QueryResult::GitIndexOutcome`].
    StageGitFiles {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paths: Option<Vec<String>>,
        #[serde(default)]
        confirmed: bool,
    },
    /// Confirm or decline a pending Git stage overwrite prompt.
    ConfirmGitStage {
        confirmed: bool,
    },
    /// Unstage marked whole files (or explicit worktree-relative `paths`) via
    /// the installed Git executable. Returns [`QueryResult::GitIndexOutcome`].
    UnstageGitFiles {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paths: Option<Vec<String>>,
    },
    /// Open a sibling Git worktree in `side` (default opposite pane) at the
    /// same relative folder, falling back visibly to its root when absent.
    OpenGitWorktree {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        side: Option<PaneSide>,
    },
    SetSvnEnabled {
        enabled: bool,
    },
    OpenSvnChanges {
        pane: PaneSide,
    },
    RefreshSvnChanges,
    CheckSvnServer,
    JumpSvnChange {
        generation: u64,
        index: usize,
    },
    /// Classify and submit the line in the addressed pane's active tab.
    CmdlineSubmit {
        pane: PaneSide,
        line: String,
        #[serde(default)]
        confirmed: bool,
    },
    /// Pass a shell line to the external terminal from the addressed pane.
    CmdlineRunInTerminal {
        pane: PaneSide,
        line: String,
        #[serde(default)]
        confirmed: bool,
    },
    /// Request stop. Observe completion through run updates.
    CmdlineStop {
        run: CmdlineRunId,
    },
    /// Remove the exact submitted text from the history store.
    CmdlineHistoryForget {
        line: String,
    },
    /// Clear the command history.
    CmdlineHistoryClear,
    /// Capture an addressed chosen set and start bounded, on-demand work.
    PrepareFileTool {
        source: FileSource,
        purpose: FileToolPurpose,
    },
    /// Start Quickthorn's Properties dialog for a captured folder itself — the
    /// background menu's fallback, never the folder's marked files. A folder
    /// the pane no longer shows refuses with `ContextScopeStale`.
    PrepareFolderProperties {
        folder: FolderTarget,
    },
    /// Invalidate a file-tool session. Never waits for native work to return.
    CloseFileTool {
        request_id: u64,
    },
    /// Launch an explicit application against the captured Open With files.
    LaunchApplication {
        request_id: u64,
        application: ApplicationChoice,
    },
    /// Queue explicit absolute native paths into a captured pane directory.
    /// URLs, relative paths, stale destinations and oversized batches refuse
    /// before submission. The worker checks existence and permissions.
    ImportFiles {
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
        destination: FileDestination,
        sources: Vec<String>,
        intent: FileTransferIntent,
        conflict: ConflictPolicy,
        #[serde(default)]
        error: ErrorPolicy,
    },
    /// Navigate the active pane's active tab to `path`.
    Navigate {
        path: VPathRepr,
    },
    /// Navigate a specific pane using typed route intent.
    NavigateRoute {
        pane: PaneSide,
        route: PaneRoute,
    },
    /// Place the catalogue cursor using a stable row key, never a file EntryId.
    SetCatalogueCursor {
        pane: PaneSide,
        cursor: Option<String>,
    },
    /// Re-sort the active tab's listing view by `key`/`direction`.
    SetSort {
        key: SortKey,
        direction: SortDirection,
    },
    /// Narrow the active tab's listing view to entries matching `pattern`.
    ///
    /// An empty `pattern` clears the active filter — the same semantic
    /// `quickthorn_core::listing::ListingTable::set_filter` documents for the
    /// engine; the dispatch layer passes it straight through with no
    /// special-casing at the API level.
    SetFilter {
        pattern: String,
    },
    /// Cancel the active tab's in-flight enumeration.
    ///
    /// A mutation variant, not an `Execute { id }` — cancelling requires no
    /// command-registry entry and no key binding (frontend-api spec,
    /// "Typed command cancels a tab's listing"). Carries no field: like
    /// [`Self::Navigate`]/[`Self::SetSort`]/[`Self::SetFilter`], it acts on
    /// the workspace's currently active pane's active tab rather than
    /// naming one explicitly.
    ///
    /// Cancelling a tab whose enumeration has already finished (complete,
    /// failed, or already cancelled) succeeds as a no-op rather than an
    /// error.
    CancelListing,
    /// Dispatch a registered command by id (e.g. `"nav.parent"`) — the wire
    /// entry point onto `quickthorn_core::Registry<Workspace>::dispatch`.
    ///
    /// `args` is validated by the registry itself (deserialized into the
    /// command's registered argument type); an unregistered `id`, an id
    /// with no handler attached, or arguments that don't fit the handler's
    /// type all surface as a typed [`ApiError`] rather than running
    /// anything. Omitting `args` is equivalent to `null` — the shape every
    /// no-argument command (`quickthorn_core::NoArgs`) expects.
    #[debug(
        "Execute {{ id: {id:?}, args: {safe:?}, binding_chord: {binding_chord:?} }}",
        safe = if matches!(id.as_str(), "archive.unlock" | "file.pack") {
            &"[REDACTED]" as &dyn ::std::fmt::Debug
        } else {
            args
        }
    )]
    #[serde(serialize_with = "serialize_execute")]
    Execute {
        id: String,
        #[serde(default)]
        args: serde_json::Value,
        /// Actual resolved shortcut, used only for diagnostics. It does not
        /// select the command, its arguments, or the active pane/tab.
        #[serde(default)]
        binding_chord: Option<String>,
    },

    // ------------------------------------------------------------- jobs ---
    /// Answer the current archive question. For a read retry, unlock the
    /// archive first. A creation retry can supply the replacement password.
    ResolveArchivePassword {
        job: JobId,
        decision: ArchivePasswordDecision,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_generation: Option<u64>,
        #[serde(default, skip_serializing)]
        #[schemars(with = "Option<String>")]
        password: Option<ArchivePasswordInput>,
    },
    /// Queue a file operation. The response names the job; the work happens
    /// on a worker and is followed through [`Query::Job`].
    SubmitJob {
        submission: JobSubmission,
        conflict: ConflictPolicy,
        #[serde(default)]
        error: ErrorPolicy,
    },
    /// Revalidate the displayed destination against a captured chosen set and
    /// submit exactly one interactive job. A refused confirmation creates none.
    ConfirmTransfer {
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alias_expectation: Option<AliasPathExpectation>,
        capture: u64,
        destination: String,
        interpretation: TransferInterpretation,
    },
    /// Change the speed limit of an unfinished transfer. None turns it off.
    SetJobSpeedLimit {
        job: JobId,
        limit: Option<u64>,
    },
    /// Move a waiting job to another waiting job's position in this session.
    MoveQueuedJob {
        job: JobId,
        target: JobId,
    },
    /// Pause current workers at a safe boundary and hold live waiting jobs.
    PauseAllJobs,
    /// Resume paused operations, excluding unresolved decisions and recovery.
    ResumeAllJobs,
    /// Ask a running job to stop at the next boundary. Resumable.
    PauseJob {
        job: JobId,
    },
    /// Let a paused job continue from where it stopped.
    ResumeJob {
        job: JobId,
    },
    /// Start a recovered job that reopened as queued.
    ///
    /// Distinct from [`Self::ResumeJob`]: a paused live worker and an
    /// abandoned job reconstructed from the journal are different
    /// preconditions. Recovery deliberately starts nothing until this
    /// command names the job (FINDING-7).
    ResumeRecovered {
        job: JobId,
    },
    /// Stop a job for good. Items already completed stay completed.
    CancelJob {
        job: JobId,
    },
    /// Settle the collision a job is parked on.
    ///
    /// The whole reason the conflict protocol is shaped this way: the engine
    /// cannot ask, because there may be a socket between it and whoever could
    /// answer (ADR-0004). So the question is a state a caller reads and the
    /// answer is an ordinary command — which also means a parked job outlives
    /// the frontend that parked it, where a callback would have died with it.
    ResolveConflict {
        job: JobId,
        decision: ConflictDecision,
        #[serde(default)]
        apply_to_all: bool,
        /// Generation of the displayed parked job, checked atomically with
        /// resolution. Omission retains legacy current-conflict semantics.
        /// A live process observation fence, not a durable/restart CAS token.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_generation: Option<u64>,
    },
    /// Answer one collision with a supplied leaf name, never apply-to-all.
    ResolveConflictNamed(NamedConflictResolution),
    /// Answer the displayed non-conflict failure. Omission addresses the current
    /// question; generations are live observations, not restart CAS tokens.
    ResolveFailure {
        job: JobId,
        decision: FailureDecision,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_generation: Option<u64>,
    },
    /// Answer the read-only question a permanent delete is parked on. An
    /// omitted `apply_to_all` answers this item only; `expected_generation`
    /// means what it means for [`Command::ResolveConflict`].
    ResolveReadOnly {
        job: JobId,
        decision: ReadOnlyDecision,
        #[serde(default)]
        apply_to_all: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_generation: Option<u64>,
    },
    /// Record that this session has seen `job`'s terminal issues as of
    /// `version` — the failure count the caller actually displayed
    /// (`design.md` decision 4: "Viewing Issues sends acknowledgement for
    /// the version actually displayed").
    ///
    /// Acknowledging a version the job has not reached yet, or one it has
    /// long since passed, is never an error — it just does or does not clear
    /// the unreviewed flag. Never erases failures, history or a conflict
    /// (frontend-api spec: "Acknowledgement SHALL name the observed issue
    /// version and SHALL NOT erase newer issues, failures or history"). An
    /// unknown job is refused with [`ApiErrorKind::UnknownJob`].
    AcknowledgeIssues {
        job: JobId,
        version: u64,
    },
    /// Remove every finished operation from History (and durably from the
    /// queue journal). Active, paused, and awaiting-decision jobs stay
    /// untouched, and the global Undo slot remains available.
    ClearHistory,
    /// Remove one finished operation from History (and durably from the queue
    /// journal). Refuses unknown or still-active jobs.
    DismissHistoryJob {
        job: JobId,
    },
    /// Retry the recorded failed items of a finished operation.
    RetryFailed {
        job: JobId,
        #[serde(default, skip_serializing_if = "is_false")]
        dry_run: bool,
    },
    /// Show a finished operation's first source, or that source's
    /// counterpart where the operation wrote it, in a pane with the cursor
    /// on it. `source` defaults to the active pane, `destination` to the
    /// other one. Answers [`QueryResult::Revealed`]; the selection is never
    /// changed. A job not in History is [`ApiErrorKind::UnknownJob`], a side
    /// the job does not have [`ApiErrorKind::NothingToReveal`], an
    /// unreachable folder [`ApiErrorKind::RevealUnavailable`].
    RevealJobPath {
        job: JobId,
        which: RevealWhich,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<PaneSide>,
    },
    /// Stop the provider-owned retry attempt at `attempt`, addressed by
    /// attempt id — never job-scoped (`remote-connect` spec: "Stop retrying
    /// SHALL address that attempt... UI and job observers MUST NOT start
    /// competing retry loops"; contrast [`Self::CancelJob`], which stays
    /// job-scoped). `path` is any route currently addressing the same
    /// mount — ordinarily the exact `path` a [`RecoveryTabSnapshot`] row
    /// just reported, which is what routes this to the right provider.
    ///
    /// Answers [`QueryResult::RecoveryStop`] with the attempt's real settled
    /// outcome (stopped / already reconnected / already exhausted / already
    /// stopped / unknown-or-stale — never a bare success) plus the bounded
    /// window of jobs and other tabs it affects — the disclosure IS the
    /// default-64/max-128 window (queue-ui spec: "Stop retrying SHALL
    /// disclose its shared-job scope").
    StopRecoveryAttempt {
        path: VPathRepr,
        attempt: u64,
        #[serde(default)]
        window: ConnectionAttemptWindow,
    },

    // --------------------------------------------------------- settings ---
    /// Update user settings. Every field is optional: a field present in the
    /// command is written, a field absent is left untouched — so a future
    /// setting is a new optional field here, not a new snapshot-guarded
    /// variant (frontend-api spec, "typed settings query and update
    /// command").
    ///
    /// `theme` is a plain `String`, deliberately NOT [`ThemeChoice`]: an
    /// invalid value must survive deserialization so core can refuse it with
    /// a typed [`ApiError`] ([`ApiErrorKind::SettingsUnknownTheme`]) while
    /// leaving the stored settings untouched — a serde-typed field would
    /// fail at the transport with no typed error at all. Accepted values are
    /// exactly [`ThemeChoice`]'s: `system | dark | light | night-quickthorn`.
    ///
    /// `preset`, `default_mode`, `sort_key`, and `sort_direction` follow the
    /// same `String`-not-enum precedent as `theme`, each earning
    /// [`ApiErrorKind::SettingsInvalidChoice`] on an out-of-set value.
    /// `editor` (one executable path/name, not shell-parsed) and boolean
    /// fields have no invalid values to refuse once the command has crossed
    /// the typed transport.
    UpdateSettings {
        /// `[favorites] record_health`. Identity capture remains independent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        record_health: Option<bool>,
        #[serde(default)]
        theme: Option<String>,
        #[serde(default)]
        first_run_seen: Option<bool>,
        /// Left pane's requested share of the dual-pane layout. This is a
        /// signed integer rather than `u8` so every out-of-range JSON integer
        /// reaches core and earns a typed range refusal. Persisted snapshots
        /// remain validated `u8` values in 25..=75.
        #[serde(default)]
        pane_split_percent: Option<i64>,
        /// `[ui] fn_bar_hidden` — hide the bottom function-key bar. A boolean
        /// has no invalid values to refuse.
        #[serde(default)]
        fn_bar_hidden: Option<bool>,
        /// These options are flat on the wire and share one allocation in Rust.
        #[serde(flatten)]
        dock: Box<SettingsUpdateExtras>,
        /// `[ui.column_widths]` — the listing's Ext/Size/Modified widths in
        /// CSS pixels, written when the user finishes dragging a column edge.
        /// Each width outside core's bounds earns a typed range refusal
        /// naming `ui.column_widths.<column>`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        column_widths: Option<ColumnWidths>,
        /// `[keymap] preset` — `quickthorn-default | vanilla-tc`. `String`, not
        /// [`KeymapPreset`], for the same reason as `theme`: an out-of-set
        /// value must survive deserialization and earn
        /// [`ApiErrorKind::SettingsInvalidChoice`] instead of failing at
        /// the transport with no typed error.
        #[serde(default)]
        preset: Option<String>,
        /// Filename quick-search gesture: typing, ctrl_alt, off or command_line.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quick_search: Option<QuickSearchMode>,
        /// `[tools] editor` — external editor executable path/name plus optional
        /// fixed arguments (not shell-parsed); empty means automatic resolution.
        #[serde(default)]
        editor: Option<String>,
        /// `[[tools.editor_rules]]` — ordered per-extension F4 editor overrides.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        editor_rules: Option<Vec<EditorRuleSnapshot>>,
        /// `[tools] open_created_file_in_editor` — launch external editor after `file.create`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open_created_file_in_editor: Option<bool>,
        /// `[viewer] default_mode` — `auto | text | hex`. `String`, not
        /// [`ViewerDefaultMode`] — see `preset`'s doc comment.
        #[serde(default)]
        default_mode: Option<String>,
        /// `[viewer] wrap_f3` — wrap lines in the modal F3 viewer.
        #[serde(default)]
        wrap_f3: Option<bool>,
        /// `[viewer] wrap_quick_view` — wrap lines in quick view.
        #[serde(default)]
        wrap_quick_view: Option<bool>,
        /// `[viewer] maximized_f3` — open the modal F3 viewer maximized.
        #[serde(default)]
        maximized_f3: Option<bool>,
        /// `[panel] show_hidden`.
        #[serde(default)]
        show_hidden: Option<bool>,
        /// `[panel] sort_key` — `name | ext | size | mtime`. `String`, not
        /// [`SortKey`] — see `preset`'s doc comment.
        #[serde(default)]
        sort_key: Option<String>,
        /// `[panel] sort_direction` — `asc | desc`. `String`, not
        /// [`SortDirection`] — see `preset`'s doc comment.
        #[serde(default)]
        sort_direction: Option<String>,
        /// `[safety] confirm_permanent_delete`.
        #[serde(default)]
        confirm_permanent_delete: Option<bool>,
        /// `[safety] confirm_trash`.
        #[serde(default)]
        confirm_trash: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offer_elevated_retry: Option<bool>,
        /// `[ui] density` — `compact | default | comfortable`. `String`, not
        /// [`DensityChoice`] — see `preset`'s doc comment.
        #[serde(default)]
        density: Option<String>,
        /// `[ui] icon_size` — `small | medium | large`. `String`, not
        /// [`IconSizeChoice`] — see `preset`'s doc comment. Independent of
        /// `density`: naming one never changes the other.
        #[serde(default)]
        icon_size: Option<String>,
        /// `[ui] cursor_style` — `outline | thin | bar | underline`. `String`,
        /// not [`CursorStyleChoice`] — see `preset`'s doc comment.
        #[serde(default)]
        cursor_style: Option<String>,
        /// `[ui] selection_style` — `fill | square | bar | minimal`. `String`,
        /// not [`SelectionStyleChoice`] — see `preset`'s doc comment.
        #[serde(default)]
        selection_style: Option<String>,
        /// `[ui] selection_opacity` — `15..=100` percent. Signed `i64` like
        /// `pane_split_percent` so out-of-range values survive deserialization
        /// and earn [`ApiErrorKind::SettingsInvalidRange`].
        #[serde(default)]
        selection_opacity: Option<i64>,
        /// `[find] record_recent_searches` — record successful `find.start`
        /// submissions in the recent-searches history. `false` also clears
        /// the history (before the setting is saved; a history that cannot
        /// be cleared refuses the whole update with its typed error).
        #[serde(default)]
        record_recent_searches: Option<bool>,
        /// `[find] use_system_index` — `off | auto`. A string so an invalid
        /// choice can earn [`ApiErrorKind::SettingsInvalidChoice`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        use_system_index: Option<Box<String>>,
        /// `[navigation] record_recent_folders`; disabling clears session recents.
        #[serde(default)]
        record_recent_folders: Option<bool>,
        /// `[navigation] folder_suggestions`. Absent leaves the stored value
        /// untouched. Effective only together with `record_recent_folders`.
        #[serde(default)]
        folder_suggestions: Option<bool>,
        /// `[navigation] suggest_network_folders`.
        #[serde(default)]
        suggest_network_folders: Option<bool>,
        /// `[navigation] suggest_removable_folders`.
        #[serde(default)]
        suggest_removable_folders: Option<bool>,
        /// `[navigation] suggestion_exclusions`, a list of patterns.
        #[serde(default)]
        suggestion_exclusions: Option<Box<[String]>>,
        /// `[navigation] project_places`. Absent leaves the stored value
        /// untouched. `false` stops discovery and clears the session cache.
        #[serde(default)]
        project_places: Option<bool>,
        /// Days of History to keep. Zero disables the age limit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history_keep_days: Option<u32>,
        /// Maximum number of finished jobs to keep in History.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history_keep_jobs: Option<u32>,
        /// Preview a History change by counting removals without saving settings.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dry_run: Option<bool>,
        /// `[ui] pinned_commands` — ordered list of pinned command / user-command IDs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pinned_commands: Option<Vec<String>>,
    },

    // ---------------------------------------------------------- session ---
    /// Write the attached session store immediately (active side, panes/tabs,
    /// cursor/selection basenames, history). Refuses with a typed error when
    /// no session store is configured — never a false success.
    SessionFlush,

    // ----------------------------------------------------------- keymap ---
    /// Bind `chord` to `command` in the user's keymap overrides, writing the
    /// result into `keymap.toml` (keymap-customization spec: "rebinding is a
    /// command that reports what it displaced"). Binding an already-bound
    /// chord SUCCEEDS rather than being refused; the answer names the
    /// command ids that chord no longer reaches — see
    /// [`QueryResult::KeymapRebound`].
    ///
    /// `chord` and `command` are plain `String`s, deliberately NOT typed
    /// (ADR-0048, the same reasoning as [`Command::UpdateSettings`]'s
    /// `theme`): an unparseable chord or an unregistered command id must
    /// survive deserialization and earn a typed [`ApiError`]
    /// ([`ApiErrorKind::InvalidChord`] / [`ApiErrorKind::UnknownCommand`])
    /// naming it, rather than failing at the transport with no typed error
    /// at all. Either refusal leaves the user's overrides file untouched.
    ///
    /// # Two further refusals, both about bindings that could never fire
    /// Omitted or null `args` dispatches with JSON `null`. Nonnull arguments
    /// require a binding-safe catalog schema; favorite captures contain only
    /// an existing stable ID and require a safe initial stroke.
    /// A `command` whose argument type cannot be
    /// deserialized from `null` is refused with
    /// [`ApiErrorKind::InvalidArguments`] naming the command, rather than
    /// persisted as a binding that loads cleanly and then fails at the
    /// keypress. (Commands whose argument types accept `null` on purpose —
    /// `file.edit`, `view.open`, `file.multi_rename.*` — stay bindable.)
    ///
    /// A multi-chord `chord` (comma-separated, e.g. `"Ctrl+K, S"`) whose
    /// own PREFIX is already bound is refused with
    /// [`ApiErrorKind::InvalidChord`] naming the prefix: chord resolution
    /// matches an exact binding before waiting for another key, so the
    /// longer sequence could never be reached. Unbind or rebind the shorter
    /// chord first.
    ///
    /// Both refusals leave the overrides file untouched, like the two
    /// above.
    RebindKey {
        chord: String,
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<serde_json::Value>,
    },
    /// Unbind `chord`, masking whatever lower layer (shipped default,
    /// preset, terminal variant) currently supplies it — the chord resolves
    /// to no command afterward, and raises no error. Persists: the mask
    /// survives a restart, exactly like [`Command::RebindKey`]'s write.
    UnbindKey {
        chord: String,
    },
    /// Reset the user's keymap overrides. `chord` names one chord to drop
    /// back to whatever a lower layer supplies (or to no binding at all, if
    /// nothing else supplies it); `None` resets every override at once,
    /// leaving `keymap.toml` equivalent to a missing file. One variant, not
    /// two, per ADR-0048.
    ResetKeymap {
        #[serde(default)]
        chord: Option<String>,
    },
    /// Move the Trash tab's row cursor to an opaque `TrashItemKey` (or clear it).
    SetTrashCursor {
        pane: PaneSide,
        tab: TabId,
        #[serde(default)]
        key: Option<String>,
    },
    /// Toggle selection on one Trash row addressed by its opaque `TrashItemKey`.
    ToggleTrashSelect {
        pane: PaneSide,
        tab: TabId,
        key: String,
    },
    /// Select all currently matching rows in a Trash tab.
    SelectAllTrash {
        pane: PaneSide,
        tab: TabId,
    },
    /// Clear all selected rows in a Trash tab.
    ClearTrashSelection {
        pane: PaneSide,
        tab: TabId,
    },
    /// Update the Trash tab's quick filter (matches display name and original location).
    SetTrashFilter {
        pane: PaneSide,
        tab: TabId,
        filter: String,
    },
    /// Update the Trash tab's sort order.
    SetTrashSort {
        pane: PaneSide,
        tab: TabId,
        sort: TrashSort,
    },
    /// Re-enumerate the OS trash for a Trash tab (off the workspace lock).
    RefreshTrash {
        pane: PaneSide,
        tab: TabId,
    },
    /// Open the OS trash in the system file manager (e.g. Finder on macOS)
    /// without reading or enumerating trash directories.
    OpenOsTrash,
}

// Execute retains its open JSON input for the registry. Omit the credential
// from the outbound form even before the registry has decoded the arguments.
fn serialize_execute<S: serde::Serializer>(
    id: &str,
    args: &serde_json::Value,
    binding_chord: &Option<String>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;

    let mut fields =
        serializer.serialize_struct("Execute", 2 + usize::from(binding_chord.is_some()))?;
    fields.serialize_field("id", id)?;
    match args
        .as_object()
        .filter(|_| matches!(id, "archive.unlock" | "file.pack"))
    {
        Some(args) => {
            let safe: std::collections::BTreeMap<_, _> =
                args.iter().filter(|(key, _)| *key != "password").collect();
            fields.serialize_field("args", &safe)?;
        }
        None => fields.serialize_field("args", args)?,
    }
    if let Some(chord) = binding_chord {
        fields.serialize_field("binding_chord", chord)?;
    }
    fields.end()
}

/// Hard limits for explicit file handoffs; larger batches must be split.
pub const MAX_FILE_HANDOFF_ENTRIES: usize = 16_384;
pub const MAX_FILE_HANDOFF_BYTES: usize = 8 * 1024 * 1024;

/// Directory captured before a clipboard read or a drag completes.
///
/// `pane`/`tab`/`path` name the pane folder the capture saw. A drop also
/// sends the listing it was captured from (`source_id`) and, when the pointer
/// was over a row, that row's identity (`row`). Core resolves it once for
/// `ImportFiles` and for `file.copy`/`file.move {"destination": …}`: a real
/// child directory row is the destination; no row, or an ordinary file row,
/// means the pane folder; the synthetic parent row refuses; and a changed
/// tab, folder, listing or row refuses with `ContextScopeStale` (or
/// `CursorGenerationMismatch`) instead of falling back to the pane folder.
/// Both fields are optional, so a clipboard paste keeps sending three.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileDestination {
    pub pane: PaneSide,
    pub tab: TabId,
    pub path: VPathRepr,
    /// The pane listing the capture was made from; refused once replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    /// The row under the pointer. Requires `source_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<DestinationRow>,
}

/// A destination row's identity inside [`FileDestination::source_id`]'s
/// listing: its view index and listing generation, plus the opaque
/// [`Row::entry_token`] when the window carried one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DestinationRow {
    pub index: u64,
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_token: Option<String>,
}

/// Cut only records intent; a move starts when an import is submitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileTransferIntent {
    Copy,
    Move,
}

/// Exact UTF-8 names and paths. Unrepresentable native names are refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileExportEntry {
    pub name: String,
    pub path: VPathRepr,
    /// None for providers without a native path; never a downloaded copy.
    pub os_path: Option<String>,
}

/// One generation-checked chosen set, bounded by the handoff limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileExport {
    /// Token of the core Cut offer staged by this capture. Native clipboard
    /// completion/loss reports must echo it so older work cannot clear a
    /// newer offer. Ordinary exports and Copy omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_offer: Option<u64>,
    pub source_id: u64,
    pub pane: PaneSide,
    pub tab: TabId,
    pub generation: u64,
    pub directory: VPathRepr,
    pub entries: Vec<FileExportEntry>,
}

/// Rendered identity used once to capture a file-tool request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileSource {
    pub source_id: u64,
    pub pane: PaneSide,
    pub tab: TabId,
    pub generation: u64,
    pub fallback_index: Option<u64>,
}

/// A pane's current folder, captured by a background context menu.
///
/// Folder actions act on this, never on marked rows. Core refuses it once
/// the pane shows another tab, another folder, or a replaced listing
/// (`source_id`). The listing generation is deliberately absent: it moves on
/// every landed batch, sort or rescan, none of which change the folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FolderTarget {
    pub pane: PaneSide,
    pub tab: TabId,
    pub source_id: u64,
    pub path: VPathRepr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileToolPurpose {
    Properties,
    OpenWith,
}

/// Which Properties dialog Quickthorn opens for one chosen set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PropertiesRouteKind {
    /// The operating system's own dialog, for exactly the paths reported.
    System,
    /// Quickthorn's own bounded dialog, for the whole captured set.
    Fallback,
}

/// The decided Properties route for one chosen set — see
/// [`Query::PropertiesRoute`], which computes it without opening anything.
///
/// All-or-nothing by construction: [`Self::paths`] is either every entry's
/// exact OS path or empty. A caller can neither split one request across both
/// dialogs nor drop an entry to make the system route apply, because it is
/// never handed a partial list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PropertiesRoute {
    pub route: PropertiesRouteKind,
    /// Why the system dialog was not used. `Some` exactly when `route` is
    /// [`PropertiesRouteKind::Fallback`] — a fallback is always explained, and
    /// the shell shows this text rather than substituting its dialog silently.
    pub reason: Option<String>,
    /// The exact OS paths to hand to the system dialog, in chosen order.
    /// Empty unless `route` is [`PropertiesRouteKind::System`].
    pub paths: Vec<String>,
}

/// Whether the native OS shell context menu can open for one chosen set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ShellMenuRouteKind {
    /// Native OS shell context menu (e.g. Windows Explorer `IContextMenu`).
    System,
    /// Native shell context menu is unavailable for this target or platform.
    Unavailable,
}

/// Target shape for a native shell context menu request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ShellMenuTargetKind {
    /// One or more files/folders in the same parent directory.
    Items,
    /// Background of a folder itself.
    FolderBackground,
}

/// Decided native shell context menu route — see [`Query::ShellMenuRoute`].
///
/// All-or-nothing by construction: [`Self::paths`] is either every chosen
/// entry's exact normalized OS path or empty, so a caller never drops an item
/// silently to make the native menu apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShellMenuRoute {
    pub route: ShellMenuRouteKind,
    pub target_kind: ShellMenuTargetKind,
    /// Why the native shell menu is unavailable (`Some` when `route` is
    /// [`ShellMenuRouteKind::Unavailable`]).
    pub reason: Option<String>,
    /// Exact OS paths to hand to the native shell menu. Empty unless `route`
    /// is [`ShellMenuRouteKind::System`].
    pub paths: Vec<String>,
}

/// Pending/Launching can be polled; Failed carries an actionable error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileToolState {
    Pending,
    Ready,
    Launching,
    Launched,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ApplicationChoice {
    /// A single executable path/name, never a shell command line.
    Executable { path: String },
    /// Opaque installed application id returned in this request's choices.
    Installed { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ApplicationInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileInformationKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// None explicitly means unavailable or not applicable. Directory size is
/// never calculated. Permission bits/attributes do not describe effective ACL access.
/// Timestamps are signed Unix epoch seconds; created is creation, not Unix ctime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileMetadata {
    pub kind: FileInformationKind,
    pub size: Option<u64>,
    pub modified: Option<i64>,
    pub accessed: Option<i64>,
    pub created: Option<i64>,
    pub read_only: Option<bool>,
    pub unix_mode: Option<u32>,
    pub link_target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileInformation {
    pub file: FileExportEntry,
    pub metadata: Option<FileMetadata>,
    /// Probe/field failures for this file; other files remain available.
    pub errors: Vec<String>,
}

pub const MAX_FILE_TOOL_ROWS: u32 = 256;

/// One bounded page, never the complete selected set on every poll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileToolWindow {
    pub request_id: u64,
    pub purpose: FileToolPurpose,
    pub state: FileToolState,
    pub total: u64,
    pub processed: u64,
    pub offset: u64,
    pub rows: Vec<FileInformation>,
    pub applications: Vec<ApplicationInfo>,
    /// Explicit fallback reason when installed suggestions cannot be provided.
    pub applications_unavailable: Option<String>,
    pub error: Option<String>,
}

/// Read-only ownership of a destructive chosen set. No selected paths or IDs
/// cross the wire. Directory captures conservatively require an unchanged
/// listing and selection; Find captures address the fed tab's marked hits
/// (unchanged selection revision) or, with none marked, one append-only
/// stable hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChosenScope {
    pub pane: PaneSide,
    pub tab: TabId,
    pub source: ChosenSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChosenSource {
    Directory {
        source_id: u64,
        generation: u64,
        epoch: u64,
        selection_revision: u64,
        /// Present only when the cursor, rather than marks, is chosen.
        cursor_token: Option<String>,
    },
    Find {
        source_id: u64,
        /// The hit under the cursor when captured (a hit id, not a row).
        hit: u64,
        /// The fed tab's mark revision when captured. With marks, the
        /// capture means every marked hit and refuses once they change.
        #[serde(default)]
        selection_revision: u64,
    },
}

/// An additive preflight contract. Captures are workspace-owned and ephemeral;
/// validation grants neither overwrite authority nor effective ACL permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TransferOperation {
    Copy,
    Move,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordedTransferSource {
    Pane { source: FileSource },
    Retained { capture: u64 },
    External { paths: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransferSourceOrigin {
    Pane { pane: PaneSide },
    Dropped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferDraft {
    pub capture: u64,
    pub operation: TransferOperation,
    pub count: u64,
    /// None means Unknown; directories and symlinks are never sized recursively.
    pub total_bytes: Option<u64>,
    pub destination: String,
    /// Actual captured source; absent legacy attribution must not invent a pane.
    pub origin: TransferSourceOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TransferInterpretation {
    Directory,
    ExactPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TransferRefusal {
    /// The destination now has a different meaning from the displayed probe.
    InterpretationChanged,
    StaleCapture,
    Busy,
    InvalidPath,
    Unavailable,
    MissingDirectory,
    NotDirectory,
    UnsupportedDirectoryAlias,
    ReadOnly,
    UnsupportedSource,
    SameSource,
    Descendant,
    IdentityUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum VerifyAvailability {
    Available,
    Unavailable { reason: VerifyUnavailableReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum VerifyUnavailableReason {
    StagedReadbackUnsupported,
    DestinationUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferSpeedProfile {
    Nvme,
    Ssd,
    Hdd,
    Removable,
    Network,
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferSpeedPresets {
    pub profile: TransferSpeedProfile,
    /// Prepopulated rate choices in bytes per second, ascending.
    pub rates_bytes_per_sec: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferValidation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<ResolvedAliasPath>,
    pub capture: u64,
    /// Echoed input identifies this answer; a frontend must discard obsolete answers.
    pub destination: String,
    pub interpretation: Option<TransferInterpretation>,
    /// Normalized logical destination (directory or exact path as interpreted).
    pub resolved_destination: Option<String>,
    pub refusal: Option<TransferRefusal>,
    /// Whether the resolved destination supports verifying the staged copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<VerifyAvailability>,
    /// Whether read-back would go through a remote provider connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_remote: Option<bool>,
    /// Machine- and destination-aware speed-limit presets for this transfer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit_presets: Option<TransferSpeedPresets>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitChangeRow {
    pub path: String,
    pub original: Option<String>,
    pub staged: char,
    pub unstaged: char,
    pub conflict: bool,
    pub can_jump: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum GitChangesPage {
    Disabled,
    Closed,
    Pending,
    Unavailable(String),
    Ready {
        branch: Option<String>,
        generation: u64,
        total: usize,
        rows: Vec<GitChangeRow>,
        refreshing: bool,
        error: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SvnChangeRow {
    /// Path relative to the scanned working-copy root.
    pub path: String,
    pub content: String,
    pub properties: String,
    pub tree_conflicted: bool,
    pub switched: bool,
    pub external: bool,
    /// The external's working-copy root if the row belongs to an external.
    pub external_root: Option<String>,
    pub local_lock: bool,
    pub out_of_date: Option<bool>,
    pub server_lock_owner: Option<String>,
    pub can_jump: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SvnServerCheckState {
    NotRun,
    Running,
    Done {
        /// Unix epoch seconds.
        checked_at: u64,
    },
    AuthenticationFailed(String),
    MissingExecutable(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum SvnChangesPage {
    Disabled,
    Closed,
    Pending,
    Unavailable(String),
    Ready {
        working_copy_root: String,
        repository_url: String,
        /// Lowest and highest revisions observed in the working copy.
        revision_range: [u64; 2],
        generation: u64,
        total: usize,
        rows: Vec<SvnChangeRow>,
        /// Poll while either the local scan or server check is running.
        refreshing: bool,
        error: Option<String>,
        partial: bool,
        server_check: SvnServerCheckState,
        /// Timestamp of the data still shown while a later server check runs or after it fails.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        previous_server_check_at: Option<u64>,
    },
}

/// State of a private copy opened in an external editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditSessionState {
    Clean,
    ModifiedPendingSync,
    Syncing,
    Conflict,
    SyncFailed,
    RecoveredDirty,
}

/// One external edit session as seen by a frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditSessionSnapshot {
    pub id: String,
    /// Omitted if the original path cannot be recovered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_route: Option<String>,
    pub temp_path: String,
    pub state: EditSessionState,
    pub dirty: bool,
    pub conflict: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_job_id: Option<JobId>,
}

/// Synchronous-feeling reads with bounded payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Query {
    ElevationAudit {
        job: JobId,
        offset: u32,
        len: u32,
    },
    LinkOptions,
    /// Current external edit sessions, including recoverable dirty copies.
    EditSessions,
    /// An offset into the current report, optionally limited to one group.
    ManagedReportWindow {
        group: Option<ManagedFolderGroup>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<ManagedReportView>,
        offset: usize,
        limit: usize,
        #[serde(default)]
        refresh: bool,
    },
    /// Review the plan kept in core. Decisions and reasons are paged.
    ManagedPlanWindow {
        offset: usize,
        limit: usize,
    },
    /// Completion of the latest managed apply or restore. Live jobs use Operations.
    ManagedMutation,
    ManagedQuarantineWindow {
        offset: usize,
        limit: usize,
        #[serde(default)]
        refresh: bool,
    },
    ManagedSettings,
    /// Most recent report written by `quickthorn-cli managed run-scheduled`, if any.
    ManagedLastReport,
    /// What a proposed location would report, using an unsaved configuration.
    ManagedSettingsPreview {
        draft: ManagedLocationDraft,
        offset: usize,
        limit: usize,
        #[serde(default)]
        refresh: bool,
    },
    /// What affected folders would report after this unsaved retention edit.
    ManagedRetentionPreview {
        edit: ManagedConfigEdit,
        offset: usize,
        limit: usize,
        #[serde(default)]
        refresh: bool,
    },
    /// Inspect or explicitly change per-drive developer storage protection.
    DeveloperStorage {
        request: StorageRequest,
    },
    /// Run a bounded discovery scan over user-selected local folders.
    ManagedScan {
        request: ManagedScanRequest,
    },
    /// Execute explicitly confirmed Scan & Move choices through Operations with Undo.
    ManagedIntake {
        items: Vec<ManagedIntakeChoice>,
        #[serde(default)]
        dry_run: bool,
    },
    /// Check, repair, or remove the automatic tool wiring (user environment,
    /// shell hooks, Claude Code hook).
    ManagedWiring {
        request: ManagedWiringRequest,
    },
    /// Preview, install, or remove the reversible external shell-profile hook.
    ManagedShellHook {
        shell: ManagedShellHookShell,
        action: ManagedShellHookAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        profile: Option<String>,
        #[serde(default)]
        dry_run: bool,
    },
    FolderTree {
        view: FolderTreeView,
        offset: usize,
        len: usize,
    },
    GitSettings,
    /// Read the file colour store for editing, including a failed load.
    FileColorRules,
    /// Evaluate draft rules against retained rows only. `len` is capped at 200.
    FileColorPreview {
        rules: Vec<FileColorRule>,
        tab: TabId,
        offset: u64,
        len: u32,
    },
    GitChanges {
        offset: usize,
        limit: usize,
    },
    /// Quick View's Git diff for the cursor file. Bounded like
    /// [`Self::DiffWindow`].
    QuickViewGitDiff {
        offset: u64,
        len: u32,
    },
    /// Loaded commits of the open file history; `limit` is capped at 50.
    GitFileHistory {
        offset: usize,
        limit: usize,
    },
    /// The last requested blame.
    GitBlame,
    /// Bounded list of branches, tags, and recent commits for the active pane's Git worktree.
    GitRevisions,
    /// Pending confirmation prompt for staging files with both staged and unstaged edits.
    GitStagePrompt,
    /// Worktrees of the active pane's Git repository with branch and state.
    GitWorktrees,
    SvnSettings,
    /// Read external VCS quick-actions setting and cached client installation state.
    VcsQuickActionsSettings,
    /// Saved user commands loaded from user-owned `commands.toml` plus any load diagnostic.
    UserCommands,
    SvnChanges {
        offset: usize,
        limit: usize,
    },
    /// Read the dock prompt and optionally classify the supplied draft.
    CmdlineDockState {
        pane: PaneSide,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<String>,
    },
    /// Read an insertion quoted for the resolved shell.
    CmdlineInsertText {
        pane: PaneSide,
        source: CmdlineInsertSource,
    },
    /// Read the most recent retained runs across both panes.
    CmdlineRuns,
    /// Read captured output from an absolute line offset. An evicted offset
    /// starts at the first retained line. The limit is capped at 1,000.
    CmdlineOutputWindow {
        run: CmdlineRunId,
        offset: u64,
        limit: u32,
    },
    /// Read ranked history with an optional case-insensitive prefix.
    /// The limit is capped at 500.
    CmdlineHistory {
        pane: PaneSide,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix: Option<String>,
        limit: u32,
    },
    /// Read up to 20 completion candidates for a UTF-8 byte position in the draft.
    CmdlineCompletion {
        pane: PaneSide,
        line: String,
        caret: u32,
    },
    /// Bounded cache-only project observation; requires a live workspace.
    ProjectPlaces {
        pane: PaneSide,
    },
    GroupOpenStatus {
        intent: String,
        generation: u64,
    },
    MissingFolderCreation {
        intent: String,
    },
    ResolveFavoriteTarget {
        query: DynamicResolveArgs,
    },
    FavoriteTargetResolution {
        intent: String,
        generation: u64,
    },
    /// Read-only conflict audit over both attached-store keymap compositions.
    BindingPreview {
        chord: String,
        command: String,
        #[serde(default)]
        args: Option<serde_json::Value>,
        #[serde(default)]
        host: Option<BindingPreviewHost>,
    },
    /// Hydrated folder-picker shortcuts, independent of folder-store health.
    FolderPickerBindings,
    /// Interpret a transfer filter without reading the filesystem.
    ParseTransferFilter {
        text: String,
        #[serde(default)]
        match_case: bool,
    },
    /// Replaces the workspace's one retained transfer capture. No provider I/O.
    PrepareTransfer {
        operation: TransferOperation,
        /// Propose the source itself instead of the other pane's folder: one
        /// item's own path, ready for a new name, or the pane's folder for
        /// several items.
        #[serde(default)]
        same_folder: bool,
    },
    /// Freeze a bounded addressed or external source, without provider I/O.
    PrepareRecordedTransfer {
        operation: TransferOperation,
        source: RecordedTransferSource,
        destination: String,
    },
    /// Read-only provider preflight; lock-owning callers use core's prepared seam.
    ValidateTransfer {
        capture: u64,
        destination: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alias_expectation: Option<AliasPathExpectation>,
    },
    /// Release an abandoned capture; an outstanding probe retains its admission permit.
    ReleaseTransfer {
        capture: u64,
    },
    /// Capture the active chosen source without changing marks or cursor.
    ChosenScope,
    FolderFavoriteDraft {
        source: CapturedFolderPane,
    },
    /// Classify one dropped folder; external metadata runs through prepared off-lock work.
    PrepareDroppedFavorite {
        source: RecordedTransferSource,
        intent: String,
    },
    CancelDroppedFavorite {
        intent: String,
    },
    ReleaseDroppedFavorite {
        token: u64,
    },
    FolderOpen {
        intent: String,
    },
    FolderCompletion {
        intent: String,
        generation: u64,
    },
    /// Cached full-collection folder search followed by bounded pagination.
    FolderSearch {
        query: FolderSearchArgs,
    },
    /// One page of folder suggestions. Default window 50, maximum 200.
    /// Requires a live workspace. `len` above 200 is [`ApiErrorKind::WindowLenExceeded`].
    FolderSuggestions {
        offset: u64,
        len: u32,
    },
    /// Cached quick menu for the exact captured pane/tab route.
    FolderQuickMenu {
        context: FolderOpenContext,
    },
    /// Cache-only transfer destination resolution; requires a live workspace.
    ResolveTransferDestination {
        query: FolderDestinationArgs,
    },
    /// Exact invoking and opposite tab captures; no provider I/O.
    FolderContext {
        pane: Option<PaneSide>,
    },
    /// Whether Add both panes, Open group as tabs (for `group_id`) and Undo
    /// open can run now, with the reasons they cannot. Cache-only; requires a
    /// live workspace.
    PlaceAvailability {
        #[serde(default)]
        group_id: Option<String>,
    },
    /// Nonblocking status/page read. `len` is clamped to 256.
    FileTool {
        request_id: u64,
        offset: u64,
        len: u32,
    },
    /// Export selection, otherwise the rendered fallback row or cursor.
    /// Refuses stale identities and non-UTF-8 names; native requests require
    /// every provider to supply an absolute OS path. Performs no metadata I/O.
    ExportFiles {
        source_id: u64,
        pane: PaneSide,
        tab: TabId,
        generation: u64,
        fallback_index: Option<u64>,
        require_native: bool,
    },
    /// Which Properties dialog `source`'s chosen set would open, and why.
    ///
    /// Asking decides; it never opens anything, reads no file contents and
    /// mutates nothing — so a headless caller (`quickthorn-cli`) can learn the route
    /// with no desktop session at all. The answer is
    /// [`QueryResult::PropertiesRoute`].
    PropertiesRoute {
        source: FileSource,
        /// Also ask the platform whether the route is reachable on this
        /// machine, instead of deciding from the chosen set alone.
        ///
        /// Off by default, and the **desktop leaves it off on purpose**:
        /// availability is a bounded *native* call, and a shell answers this
        /// query while holding its one workspace lock, so probing here would
        /// stall navigation and the panel poll for as long as that call's
        /// guard (5 s on Linux — two bus questions at 2 s each plus grace).
        /// The desktop learns an absent route from the handoff itself, which
        /// runs off the lock and comes back with the platform's own reason
        /// into the same fallback dialog.
        ///
        /// `quickthorn-cli` sets it: a scripted headless session holds no UI lock,
        /// and "which route would this machine take" is exactly its question.
        #[serde(default)]
        probe_support: bool,
    },
    /// [`Self::PropertiesRoute`] for a captured folder itself: the background
    /// menu's Properties. The answer's paths name that folder, never its
    /// marked files; a folder the pane no longer shows refuses with
    /// `ContextScopeStale` instead of answering for whatever it shows now.
    FolderPropertiesRoute {
        folder: FolderTarget,
        /// Same meaning, and the same desktop default, as
        /// [`Self::PropertiesRoute`]'s field.
        #[serde(default)]
        probe_support: bool,
    },
    /// Decide whether the native OS shell context menu (e.g. Windows Explorer)
    /// can open for `source`'s chosen set, and return its exact OS paths.
    ShellMenuRoute {
        source: FileSource,
        #[serde(default)]
        probe_support: bool,
    },
    /// [`Self::ShellMenuRoute`] for a captured folder's background itself.
    FolderShellMenuRoute {
        folder: FolderTarget,
        #[serde(default)]
        probe_support: bool,
    },
    /// Request a bounded window of listing rows for `tab`, addressed by its
    /// opaque [`TabId`] rather than by path — two tabs open on the same
    /// directory are told apart by which `TabId` a caller names, with no
    /// path disambiguation required.
    ///
    /// `len` is required — there is no unbounded list query.
    ListWindow {
        tab: TabId,
        offset: u64,
        len: u32,
    },
    /// PNG bytes of one decoded thumbnail named by a
    /// [`ThumbnailCell::Ready`] key. `None` once the cache evicted it:
    /// re-query the listing window to queue it again.
    Thumbnail {
        key: String,
    },
    /// Bounded core-owned chrome for any open opaque tab. Contains typed path,
    /// breadcrumbs, provider identity, sort, and committed filter, but never
    /// listing rows or totals. Requires a live workspace.
    PaneChrome {
        tab: TabId,
    },
    /// Bounded per-tab selection aggregates: counts, known bytes, unknown-size
    /// count, and a selection revision. Never a selected-entry list.
    /// Requires a live workspace.
    SelectionSummary {
        tab: TabId,
    },
    /// The workspace's pane/tab structure: each pane's open tabs with their
    /// path, sort, filter, and counts. Bounded by tab count, never by
    /// directory size (ADR-0002) — see [`WorkspaceSnapshot`].
    ///
    /// Requires a live workspace — `quickthorn_core::dispatch::handle_query`
    /// answers this (and `ListWindow`/`Hotlist`) with
    /// `ApiErrorKind::NoWorkspace` when dispatched with none.
    Workspace,
    /// The full command registry, enumerated with each command's current
    /// binding, optionally narrowed by a fuzzy subsequence `query` over
    /// command ids/titles (see `quickthorn_core::Registry::fuzzy_match`) — the
    /// palette's search backend, reachable over the wire. `None` (or
    /// omitted) lists the whole registry. Bounded by registry size
    /// (ADR-0002) either way — see [`CommandInfo`].
    ///
    /// Answerable with NO live workspace (registry metadata has nothing to
    /// do with any open directory) — `handle_query` accepts `None` for this
    /// variant, unlike `ListWindow`/`Workspace`/`Hotlist`.
    Commands {
        #[serde(default)]
        query: Option<String>,
    },
    /// Ordered favorites, default 50 and maximum 200 rows. An expected
    /// revision refuses a page from a different store snapshot.
    Hotlist {
        #[serde(default)]
        offset: u64,
        #[serde(default = "favorite_window_len")]
        len: u32,
        #[serde(default)]
        expected_revision: Option<String>,
        /// Management filter over all records, retaining same-target legacy aliases.
        #[serde(default)]
        filter: Option<String>,
    },
    /// Observe one import identity without target I/O. Requires a live workspace.
    #[serde(deserialize_with = "favorites_interchange_query::preview")]
    FavoritesImportPreview {
        preview: String,
        #[serde(default)]
        offset: u64,
        #[serde(default = "favorite_window_len")]
        len: u32,
        #[serde(default)]
        status: Option<FavoritesImportStatus>,
    },
    /// Cached ambiguity details for one ready import candidate; no target I/O.
    #[serde(deserialize_with = "favorites_interchange_query::connection_matches")]
    FavoritesImportConnectionMatches {
        preview: String,
        candidate: String,
        #[serde(default)]
        offset: u64,
        #[serde(default = "favorite_window_len")]
        len: u32,
    },
    /// One stable-ID favorite with its current store revision and bounded group metadata.
    /// Answers `QueryResult::Hotlist` with exactly one entry, or FavoriteNotFound.
    Favorite {
        id: String,
    },
    /// The workspace Locations registry (OS drives + connected remotes).
    /// Bounded by location count (ADR-0002) — see [`LocationInfo`]. Paths
    /// and metadata only; never directory listings.
    ///
    /// Requires a live workspace — `quickthorn_core::dispatch::handle_query`
    /// answers this (and `ListWindow`/`Workspace`/`Hotlist`) with
    /// `ApiErrorKind::NoWorkspace` when dispatched with none.
    Locations,
    /// Attribute-mutation capabilities for `path` (or the active tab's folder
    /// when omitted). Answers [`QueryResult::LocationCapabilities`].
    LocationCapabilities {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<VPathRepr>,
    },
    /// Cached SMB servers, shares, and explicit browse outcomes.
    NetworkShares,
    /// Finished asynchronous opens (`locations.open_smb_assist`) that have not
    /// been reported yet. Reading reports each attempt exactly once.
    OpenOutcomes,
    /// The latest bounded LAN discovery snapshot published by the registered
    /// `locations.discover` command. Reading this query never starts a browse
    /// and never registers a Location.
    ///
    /// Requires a live workspace and answers with
    /// [`ApiErrorKind::NoWorkspace`] when dispatched with none.
    DiscoveredLocations,
    /// Prepare a bounded, non-secret OS assistance plan for an explicit SMB
    /// host and share. The matching command rebuilds the plan from the same
    /// two fields; callers never supply an arbitrary URL or credentials.
    SmbMountAssistance(SmbMountAssistanceRequest),
    /// The active tab of the active pane's directory history as bounded
    /// back/forward path lists — see [`TabHistory`]. Paths only, never
    /// directory listings (ADR-0002).
    ///
    /// Requires a live workspace — `quickthorn_core::dispatch::handle_query`
    /// answers this (and `ListWindow`/`Workspace`/`Hotlist`) with
    /// `ApiErrorKind::NoWorkspace` when dispatched with none.
    TabHistory,
    /// Resolve a chord SEQUENCE (1 or more chord strings, in
    /// [`quickthorn_core::keymap::Chord`]'s grammar, e.g. `"Ctrl+PgUp"`) against
    /// the active keymap, modeling all three outcomes a real resolver
    /// distinguishes — see [`ChordResolution`]. `sequence` holds every
    /// chord fed so far in one multi-key attempt (`["Ctrl+K"]`, then
    /// `["Ctrl+K", "Ctrl+S"]`, …) — resolving the whole sequence fresh each
    /// call keeps this a stateless, transport-friendly request/response
    /// pair rather than requiring core to hold per-caller resolver state
    /// between calls; a caller wanting the incremental, one-chord-at-a-time
    /// feel a real `Resolver` provides just re-sends the growing sequence
    /// and clears it on `Command`/`Unbound` (a resolved or dead end) the
    /// same way a local `Resolver::feed` loop would.
    ///
    /// Answerable with no live workspace, like `Commands` — chord
    /// resolution depends only on the active keymap.
    ResolveChord {
        sequence: Vec<String>,
    },
    /// Every job the queue holds, oldest first. Bounded by job count, never
    /// by the size of any job (ADR-0002) — see [`JobInfo`].
    Jobs,
    /// Bounded workspace-global undo status. Contains only the source job,
    /// operation label, state and disabled reason; never receipt effects or
    /// pane ownership.
    Undo,
    /// One job's state. `None` in the result when no such job exists.
    Job {
        job: JobId,
    },
    /// A bounded window over one job's recorded failures.
    ///
    /// `len` is required, exactly as it is for `ListWindow`: a job over a
    /// hundred thousand entries must not be able to answer with a hundred
    /// thousand errors.
    JobErrors {
        job: JobId,
        offset: u64,
        len: u32,
    },
    /// One page of [`QueueView::Active`] or [`QueueView::History`] — see
    /// [`QueueWindow`]. `len` is required and capped at
    /// [`MAX_ROW_WINDOW_LEN`]; a request over the cap is refused with
    /// [`ApiErrorKind::WindowLenExceeded`] rather than silently clamped, and
    /// `len: 0` is a valid count-only read (frontend-api spec: "Count-only
    /// reads stay empty").
    QueueWindow {
        view: QueueView,
        offset: u64,
        len: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<HistoryFilter>,
    },
    /// A fixed-size digest of the whole queue — see [`QueueSummary`]. Bounded
    /// by job-state cardinality (ADR-0002), never by queue length.
    QueueSummary,
    /// One job's engine-owned transfer detail — see [`Observation`]. An
    /// unknown job is refused with [`ApiErrorKind::UnknownJob`]; see
    /// [`Observation`]'s own doc comment for why this differs from
    /// `Query::Job`'s `Option` answer.
    TransferDetail {
        job: JobId,
    },
    /// A bounded page over one job's file outcomes — see
    /// [`FileOutcomeWindow`]. `len` is required and capped at
    /// [`MAX_ROW_WINDOW_LEN`], exactly like `Query::QueueWindow`. An unknown
    /// job is refused with [`ApiErrorKind::UnknownJob`]; a settled position
    /// whose detail is no longer retained answers
    /// [`FileOutcomeRow::Expired`] instead — the two failure shapes never
    /// collapse into one (frontend-api spec: "Missing history remains
    /// distinguishable").
    FileOutcomeWindow {
        job: JobId,
        offset: u64,
        len: u32,
    },
    /// The current user settings (`ui.theme`, `ui.first_run_seen`) — see
    /// [`SettingsSnapshot`]. Bounded by the settings schema size (ADR-0002),
    /// never by anything on disk.
    ///
    /// Requires a live workspace, like `Query::Jobs`: the settings store
    /// handle hangs off the workspace the way the operation engine does, so
    /// with no workspace there is no store to ask.
    Settings,
    /// Resolve an accent for one background without saving anything. An
    /// accent that could not be saved is refused the same way. Needs no
    /// workspace.
    AccentColors {
        background: BackgroundChoice,
        /// A preset name or `#rrggbb`.
        accent: String,
    },
    /// Discover installed editors on this host and validate either an explicit
    /// draft command or the currently configured `tools.editor` + extension rules.
    ///
    /// Bounded, read-only stat/`PATH` check; never spawns a process.
    EditorDiagnostics {
        /// Optional draft command to validate instead of the stored default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// The current workspace session snapshot (v1 session-store fields:
    /// active side, per-pane tabs with paths, cursor name, selected names,
    /// and history stacks) — see [`SessionSnapshot`]. Bounded by tab count,
    /// never by directory size (ADR-0002); results MUST NOT include full
    /// directory listings.
    ///
    /// Requires a live workspace with a session store attached — refused
    /// with a typed error when either is missing (same arrangement as
    /// [`Query::Settings`]).
    Session,
    /// The active pane's active tab cursor entry's full path as text, or
    /// `None` when no entry is under the cursor — `file.copy_path`'s
    /// "what path would a copy right now write" (command-registry spec,
    /// "file.copy_path is a registered command"). Core joins the tab's
    /// directory and the cursor row's name (ADR-0017: path arithmetic is
    /// core's job, not a frontend's); the shell owns the actual clipboard
    /// write, a platform action outside core.
    ///
    /// A dedicated query rather than a field on [`TabSnapshot`]: `Workspace`
    /// is answered on every render tick while the cursor path is read only
    /// around one keystroke/palette entry, so folding it into the frequent
    /// snapshot would grow that payload for a rarely read value — the same
    /// reasoning ADR-0052 (`Query::TabHistory`) and ADR-0056
    /// (`Query::Locations`) already applied to similarly narrow reads.
    ///
    /// Requires a live workspace, like `Query::TabHistory`.
    CursorPath,
    /// Bounded window over the active F3 viewer session — session metadata
    /// plus a mode-tagged payload (text lines / hex rows / image info).
    /// `len` is required — there is no unbounded viewer query (ADR-0002).
    ///
    /// Requires a live workspace with an open viewer session; refused with
    /// [`ApiErrorKind::NoWorkspace`] / [`ApiErrorKind::NoViewerSession`]
    /// otherwise.
    View {
        offset: u64,
        len: u32,
    },
    /// Active file comparison. Offset is an aligned row in text mode or an
    /// absolute byte offset in binary mode. Length is bounded in both modes.
    DiffWindow {
        offset: u64,
        len: u32,
    },
    /// Bounded directory comparison window.
    SyncWindow {
        offset: u64,
        len: u32,
        #[serde(default)]
        show: SyncRowFilter,
    },
    /// Bounded window over the quick-view preview session (synced to the
    /// active cursor). Same answer shape as [`Self::View`]
    /// ([`QueryResult::View`]).
    ///
    /// Requires a live workspace. Refused with
    /// [`ApiErrorKind::QuickViewDisabled`] when quick-view mode is off;
    /// [`ApiErrorKind::NoViewerSession`] when enabled but no preview
    /// session exists (e.g. cursor on a directory).
    QuickView {
        offset: u64,
        len: u32,
    },
    /// Structured Markdown or the current bounded PDF page of a viewer.
    ViewerDocumentPreview {
        #[serde(default)]
        target: ViewTarget,
        kind: ViewerDocumentKind,
    },
    /// Logical record and column window over the selected viewer's VFS stream.
    ViewerTableWindow {
        #[serde(default)]
        target: ViewTarget,
        row_offset: u64,
        row_len: u32,
        column_offset: u32,
        column_len: u32,
    },
    /// Summary of the folder under the cursor while quick view is on
    /// ([`QueryResult::QuickViewFolder`]): recursive file / subfolder counts
    /// and total bytes from a bounded background walk that restarts when the
    /// cursor moves. Poll until `state` is no longer `counting`.
    ///
    /// Refused with [`ApiErrorKind::QuickViewDisabled`] when quick-view mode
    /// is off; [`ApiErrorKind::NoViewerSession`] when the cursor is not on a
    /// folder (a file preview answers [`Self::QuickView`] instead).
    QuickViewFolder,
    /// Bounded window over the active find-files session — listing-shaped
    /// hit rows (each row's `name` is the hit's full path) plus progress
    /// metadata and the find-results cursor. `len` is required — there is
    /// no unbounded find query (ADR-0002).
    ///
    /// Requires a live workspace with an active find session; refused with
    /// [`ApiErrorKind::NoWorkspace`] / [`ApiErrorKind::NoFindSession`]
    /// otherwise.
    Find {
        offset: u64,
        len: u32,
    },
    /// Status and counts of the active find session with no hit rows —
    /// [`FindStatus`]; for a background-search control that must not fetch
    /// hidden results.
    ///
    /// `session` names the session the caller is tracking (a previous
    /// [`FindStatus::session`] / window `source_id`); when a newer
    /// `find.start` has replaced it the query is refused with
    /// [`ApiErrorKind::StaleFindSession`] instead of answering for the
    /// replacement. Omitted → whatever session is active. Refused with
    /// [`ApiErrorKind::NoWorkspace`] / [`ApiErrorKind::NoFindSession`] like
    /// [`Self::Find`].
    FindStatus {
        #[serde(default)]
        session: Option<u64>,
    },
    /// The find extension-group table (`find.start` `extension_groups`):
    /// schema version plus every group's id, label and extensions — what a
    /// frontend lists and shows as help. Needs no workspace.
    FindExtensionGroups,
    /// Observe the mounted provider's index without starting a build.
    ArchiveIndexStatus {
        archive: VPathRepr,
    },
    /// Probe the system name index and check coverage for up to
    /// [`FIND_MAX_ROOTS`] folders.
    FindIndexStatus {
        #[serde(default, deserialize_with = "find_index::bounded_roots")]
        #[schemars(length(max = 16))]
        roots: Vec<FindRoot>,
        /// Bypass the cached probe.
        #[serde(default)]
        refresh: bool,
    },
    /// One page of the active find session's skipped entries, each with its
    /// typed reason ([`FindSkippedPage`]) — why coverage is incomplete, apart
    /// from intentional exclusions (counted, never listed). `len` is clamped
    /// to [`FIND_SKIPPED_PAGE_MAX`]; at most [`FIND_SKIPPED_RETAINED_MAX`]
    /// entries are retained per session.
    ///
    /// `session` works as for [`Self::FindStatus`] (a replaced session is
    /// refused with [`ApiErrorKind::StaleFindSession`]). Refused with
    /// [`ApiErrorKind::NoWorkspace`] / [`ApiErrorKind::NoFindSession`] like
    /// [`Self::Find`].
    FindSkipped {
        #[serde(default)]
        session: Option<u64>,
        #[serde(default)]
        offset: u64,
        len: u32,
    },
    /// One page of the active find session's refined result view
    /// ([`FindResultsPage`]): the complete collected hit set, filtered and
    /// sorted by `find.refine`, with stable hit ids, filtered and collected
    /// counts and the result cursor. No filesystem access.
    ///
    /// `len` defaults to [`FIND_RESULTS_WINDOW_DEFAULT`] and is clamped to
    /// [`FIND_RESULTS_WINDOW_MAX`]. `session` works as for
    /// [`Self::FindStatus`]. `view` pins a
    /// [`FindResultsPage::view_generation`]: while the view is unchanged the
    /// page is cut from that snapshot (hits found since are not absorbed);
    /// once a refine or an unpinned read has moved the view on, the request
    /// is refused with [`ApiErrorKind::StaleFindView`]. Omitted → the live
    /// view, absorbing every hit found so far. Refused with
    /// [`ApiErrorKind::NoWorkspace`] / [`ApiErrorKind::NoFindSession`] like
    /// [`Self::Find`].
    FindResults {
        #[serde(default)]
        session: Option<u64>,
        #[serde(default)]
        view: Option<u64>,
        #[serde(default)]
        offset: u64,
        #[serde(default)]
        len: Option<u32>,
    },
    /// Bounded text context for one hit of the active find session
    /// ([`FindPreview`]) — the Find dialog's F3 preview. `session` and `hit`
    /// are required: a replaced session is refused with
    /// [`ApiErrorKind::StaleFindSession`] and an id past the collected hits
    /// with [`ApiErrorKind::FindHitOutOfRange`], never answered for another
    /// hit. Reads at most [`FIND_PREVIEW_SCAN_MAX_BYTES`] of the hit's file
    /// through the viewer's text seam, lazily (only when asked) and never
    /// lists anything. Refused with [`ApiErrorKind::NoWorkspace`] /
    /// [`ApiErrorKind::NoFindSession`] like [`Self::Find`].
    FindPreview {
        session: u64,
        hit: u64,
    },
    /// Every saved search, in saved order (at most [`SAVED_SEARCHES_MAX`]),
    /// read from the attached store at the time of the query. Refused with
    /// [`ApiErrorKind::NoWorkspace`] without a workspace, and with the
    /// store's typed error ([`ApiErrorKind::SavedSearchSyntax`],
    /// [`ApiErrorKind::SavedSearchUnsupportedVersion`],
    /// [`ApiErrorKind::SavedSearchIo`]) when the file cannot be read as
    /// this build's schema — never as an empty list.
    SavedSearches,
    /// Load one saved search as a draft ([`SavedSearchDraft`]): names
    /// compare the way saving does (trimmed, case-insensitive). Loading
    /// only reads — it never starts, stops or replaces a find session or its
    /// results. An unknown name is refused with
    /// [`ApiErrorKind::UnknownSavedSearch`].
    SavedSearch {
        name: String,
    },
    /// The recent-searches history ([`RecentSearchList`]): the last
    /// [`RECENT_SEARCHES_MAX`] successfully submitted criteria, newest
    /// first, and whether recording is on. Read from the history file at the
    /// time of the query; a file this build cannot read is refused with the
    /// saved-search file kinds ([`ApiErrorKind::SavedSearchSyntax`],
    /// [`ApiErrorKind::SavedSearchUnsupportedVersion`],
    /// [`ApiErrorKind::SavedSearchIo`]) — never answered as empty.
    RecentSearches,
    /// Load one recent entry as a draft ([`RecentSearchDraft`]); `index`
    /// counts from the newest (`0`). Loading only reads — it never starts,
    /// stops or replaces a find session and never reorders the history. An
    /// index past the end is refused with
    /// [`ApiErrorKind::UnknownRecentSearch`].
    RecentSearch {
        index: u32,
    },
    /// Last computed multi-rename preview rows plus undo availability.
    ///
    /// Unarmed (no preview / no undo slot) answers with empty rows and
    /// `undo_slot_armed: false` / `apply_job_completed: false` — absence is
    /// data, not an error. Requires a live workspace
    /// ([`ApiErrorKind::NoWorkspace`] otherwise).
    MultiRenamePreview,
    /// Named rename presets from the workspace's configuration directory.
    MultiRenamePresets,
    /// Saved remote connections plus shared location identity, availability,
    /// connected, and credential-presence facts — see [`ConnectionInfo`]. Non-secret fields only;
    /// passwords and keychain secrets MUST NOT appear in the payload.
    ///
    /// No store (or an empty store) answers with an empty list — absence is
    /// data, not an error. Requires a live workspace
    /// ([`ApiErrorKind::NoWorkspace`] otherwise).
    Connections,
    /// One saved record, addressed by its stable id — the read that makes
    /// `connections.create`'s result observable.
    ///
    /// A created record's id is store-assigned, so a caller that dispatched
    /// `connections.create` cannot know what it minted; this answers with the
    /// persisted record (id included) and the same derived status flags
    /// [`Query::Connections`] reports. `None` when no record carries that id —
    /// absence is data here, the same shape [`Query::Job`] documents, because
    /// a frontend polling a record it just forgot must not read a refusal as a
    /// transport failure. Requires a live workspace
    /// ([`ApiErrorKind::NoWorkspace`] otherwise).
    ConnectionRecord {
        /// Stable record id from a create/update answer or
        /// [`Query::Connections`].
        id: String,
    },
    /// One bounded page over the observable connection attempts — pending
    /// first, then a window over the retained terminal outcomes.
    ///
    /// `len` defaults to [`CONNECTION_ATTEMPT_DEFAULT_WINDOW`] and is refused
    /// above [`CONNECTION_ATTEMPT_MAX_WINDOW`] with
    /// [`ApiErrorKind::WindowLenExceeded`] **before** any result allocation
    /// (the same discipline [`Query::NetworkCatalogue`] applies to
    /// [`CATALOGUE_MAX_LEN`]). A `generation` the workspace no longer shares
    /// answers [`ConnectionAttemptsResult::ReAnchor`] — data, not an error,
    /// because the caller still needs a generation to read against.
    ///
    /// Every text field is sanitized and no payload carries a password,
    /// keychain value or secret-bearing store error.
    ///
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    ConnectionAttempts {
        #[serde(default)]
        query: ConnectionAttemptWindow,
    },
    /// One attempt, addressed by its caller-named id: its typed stage while
    /// pending, or its separate connect/open/save/keychain/folder outcomes
    /// once settled.
    ///
    /// `generation` is optional and advisory: unlike the windowed query, a
    /// single-attempt read is never filtered by it. A value the workspace has
    /// moved past *or* one from the future both answer with the current
    /// snapshot — the answer carries `registry_generation`, which is always
    /// current, so a frontend resynchronizes instead of failing. An id that is
    /// neither pending nor retained answers with `attempt: None` — a settled
    /// and forgotten attempt is a normal polling outcome, not a refusal.
    ///
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    ConnectionAttempt {
        attempt: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generation: Option<u64>,
    },
    /// Subscribe one more anonymous observer to a pending attempt's shared
    /// transport, so a second view can follow work it did not start.
    ///
    /// **Not idempotent** and there is no unsubscribe: each call consumes one
    /// of [`MAX_CONNECTION_ATTEMPT_SUBSCRIBERS`] slots on that attempt, and
    /// the slot is released only when the attempt settles. A frontend must
    /// therefore not issue this on every render or poll tick — the 33rd
    /// subscriber on one attempt is refused with
    /// [`ApiErrorKind::ConnectionAttemptSubscriberLimit`] and can lock real
    /// subscribers out. Subscribe once per view of the attempt. An attempt that
    /// is not pending is [`ApiErrorKind::ConnectionAttemptNotFound`].
    ///
    /// Requires a live workspace.
    ConnectionAttemptSubscribe {
        attempt: u64,
    },
    /// One bounded page of the network catalogue for `view` — see
    /// [`CatalogueQuery`] / [`CatalogueResult`]. Default 64 rows, maximum
    /// [`CATALOGUE_MAX_LEN`], `len: 0` is a count-only read, and an oversize
    /// request is refused with [`ApiErrorKind::WindowLenExceeded`] before any
    /// source is read. A `generation` the workspace no longer shares answers
    /// [`CatalogueResult::ReAnchor`] — data, not an error, because the caller
    /// still needs a generation to page against.
    ///
    /// Performs no network or capacity I/O: it reads already-cached facts.
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    NetworkCatalogue {
        view: NetworkRouteView,
        #[serde(default)]
        query: CatalogueQuery,
    },
    /// The authoritative bounded discovery snapshot — status, round,
    /// observation timestamps and truncation (see
    /// [`DiscoveryStatusSnapshot`]).
    ///
    /// `subscriber` names the view asking, and is how a finished round reaches
    /// its caller: answering this query collects that subscriber's completion
    /// exactly once into `completion` (the drain path for
    /// `locations.refresh_discovery`, mirroring how `Query::NetworkShares`
    /// drains finished share browses). Omit it for a plain read.
    ///
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    DiscoveryStatus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subscriber: Option<u64>,
    },
    /// Re-derive the object-identity token for the row at `index` in `tab`
    /// under the claimed listing `generation`/`source_id`, and answer whether
    /// it is still the SAME OBJECT the caller's `entry_token` was minted for.
    ///
    /// This is the read-only "is this captured row still the same object"
    /// question. A matching basename, a matching index, or even a matching
    /// `EntryId` is never enough on its own: a freed slot is recycled by the
    /// next insert and the object that lands in it can wear the same name at
    /// the same position. The token carries the provider's `object_identity`
    /// when one exists and the slot's insert stamp otherwise, so a
    /// replacement mints a different token and this answers
    /// `same_object: false`.
    ///
    /// A stale `generation`/`source_id` answers `false` rather than resolving
    /// a superseded slot.
    ///
    /// This read leaves the cursor, marks, and keyboard-range session in
    /// place. Preparing a row context can move the cursor and reset the
    /// keyboard-range session while preserving the marks.
    ///
    /// Requires a live workspace; an unknown `tab` is
    /// [`ApiErrorKind::UnknownTab`].
    RenameTargetValidate {
        tab: TabId,
        index: u64,
        generation: u64,
        source_id: u64,
        /// The token the caller captured when its editor opened.
        entry_token: String,
    },
    /// One bounded page over every tab this snapshot has something to say
    /// about: every Unavailable tab, and every still-live `file` route that
    /// is genuinely mid-retry — each paired with its live provider retry
    /// (attempt id, generation, stage, next retry) when one is currently
    /// running — see [`RecoveryTabSnapshot`]. A live `file`-route tab with
    /// nothing retrying is not a row here at all: this is not a listing of
    /// every remote tab, only of the ones with a fact worth reporting.
    ///
    /// A settled retry (reconnected, exhausted or stopped) is not retained
    /// as a second fact here: a reconnected tab that was Unavailable simply
    /// leaves this list (it is no longer Unavailable), a `file`-route tab
    /// whose retry reconnected leaves it the same way (nothing left to
    /// report), and an exhausted/stopped Unavailable tab's outcome is
    /// already captured durably as that tab's own `cause` — reading this
    /// snapshot after missing an event still answers "what is true right
    /// now" without launching another retry (frontend-api spec: "Reconnect
    /// observer resynchronizes"), which is the resynchronization guarantee
    /// this query exists to provide, for a retrying pane exactly as much as
    /// an already-Unavailable one.
    ///
    /// `window.len` defaults to [`CONNECTION_ATTEMPT_DEFAULT_WINDOW`] and is
    /// refused above [`CONNECTION_ATTEMPT_MAX_WINDOW`] with
    /// [`ApiErrorKind::WindowLenExceeded`] **before** any result allocation
    /// — the exact idiom [`Query::ConnectionAttempts`] already uses for its
    /// own window, reused rather than reinvented. A stale `window.generation`
    /// answers [`RecoverySnapshotResult::ReAnchor`] — data, not an error.
    ///
    /// Performs no provider I/O: every retry reference comes from
    /// [`quickthorn_vfs::VfsProvider::recovery_attempt`]'s pure state read, never a
    /// fresh connect or reconnect (KF4: "provider I/O ran under the
    /// workspace lock from a read query" — this query never does).
    ///
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    RecoverySnapshot {
        #[serde(default)]
        window: ConnectionAttemptWindow,
    },
    /// The settled startup outcome: which saved auto-reconnect connections
    /// connected or failed, and which saved remote tabs could not restore —
    /// the wire answer to what core's `Workspace::poll_auto_reconnect` and
    /// `WorkspaceRestoreReport::tab_failures` hold in-process today (task
    /// 4.1). Bounded (at most one entry per saved auto-reconnect connection
    /// or saved tab) and secret-free — no password, keychain value or host
    /// credential ever appears.
    ///
    /// The restore call itself never waits for a saved remote connect to
    /// settle (workspace-session spec: "Local and catalogue tabs SHALL
    /// become usable without waiting for remote connection attempts"), so
    /// this is a snapshot taken fresh on every read, not a one-shot report:
    /// a caller that reads it again later sees connections that have since
    /// settled. See the "Route union compatibility" doc section on this
    /// module for exactly what an older client observes now that startup no
    /// longer waits.
    ///
    /// Requires a live workspace ([`ApiErrorKind::NoWorkspace`] otherwise).
    RestoreSnapshot,
    /// Bounded window of rows for a tab currently showing [`PaneRoute::Trash`].
    ///
    /// Defaults `len` to [`DEFAULT_TRASH_WINDOW_LEN`] (64), allows at most
    /// [`MAX_TRASH_WINDOW_LEN`] (256), answers `len == 0` with counts/metadata
    /// and empty `rows`, and refuses `len > 256` with
    /// [`ApiErrorKind::WindowLenExceeded`].
    TrashWindow {
        pane: PaneSide,
        tab: TabId,
        #[serde(default)]
        offset: u64,
        #[serde(default = "default_trash_window_len")]
        len: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<TrashSort>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<String>,
    },
}

fn default_trash_window_len() -> u32 {
    DEFAULT_TRASH_WINDOW_LEN
}

fn favorite_window_len() -> u32 {
    50
}

impl Query {
    /// First page in saved order, using the v2 bounded favorites contract.
    pub fn hotlist() -> Self {
        Self::Hotlist {
            offset: 0,
            len: 50,
            expected_revision: None,
            filter: None,
        }
    }
}

/// The answer to a [`Query`] — one variant per `Query` case, so a transport
/// that carries "the response to whatever was asked" has a single result
/// type to serialize.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum QueryResult {
    ElevationPlan(ElevationPlan),
    ElevatedJob(JobId),
    ElevationAudit(ElevationAudit),
    LinkOptions(LinkOptions),
    EditSessions(Vec<EditSessionSnapshot>),
    FileColorRules(FileColorRulesResult),
    FileColorPreview(Box<FileColorPreviewResult>),
    /// Answers [`Command::SetFileColorRules`].
    FileColorRulesSaved(FileColorSaveResult),
    ManagedReportWindow(ManagedReportWindow),
    ManagedPlanWindow(ManagedPlanWindow),
    ManagedMutation(ManagedMutation),
    ManagedQuarantineWindow(ManagedQuarantineWindow),
    ManagedSettings(ManagedSettingsSnapshot),
    ManagedSettingsChange(ManagedConfigChange),
    DeveloperStorage(StorageReport),
    ManagedScan(ManagedScanReport),
    ManagedIntake(ManagedIntakeReport),
    ManagedShellHook(ManagedShellHookReport),
    ManagedWiring(ManagedWiringReport),
    ManagedLastReport(Option<ManagedLastReport>),
    ManagedSchedule(ManagedScheduleState),
    FolderTree(FolderTreeResult),
    GitSettings {
        installed: bool,
        enabled: bool,
        #[serde(default)]
        dim_ignored: bool,
        #[serde(default)]
        badge_position: VcsBadgePosition,
    },
    /// Answers [`Query::Thumbnail`].
    Thumbnail(Option<Box<ThumbnailImage>>),
    GitChanges(GitChangesPage),
    QuickViewGitDiff(QuickViewGitDiff),
    GitFileHistory(GitFileHistoryPage),
    GitBlame(GitBlameAnswer),
    GitRevisions(GitRevisionsAnswer),
    GitIndexOutcome(GitIndexOutcome),
    GitStagePrompt(Option<GitStageConfirmationPrompt>),
    GitWorktrees(GitWorktreesAnswer),
    GitWorktreeOpened(GitWorktreeOpenOutcome),
    SvnSettings {
        installed: bool,
        enabled: bool,
    },
    VcsQuickActionsSettings(VcsQuickActionsSettings),
    VcsQuickActionOutcome(Box<VcsQuickActionPlan>),
    UserCommands(UserCommandsSnapshot),
    UserCommandOutcome(Box<UserCommandRunOutcome>),
    SvnChanges(SvnChangesPage),
    /// Answers [`Command::CmdlineSubmit`].
    CmdlineSubmitted(CmdlineSubmitOutcome),
    /// Answers [`Command::CmdlineRunInTerminal`].
    CmdlineTerminal(CmdlineTerminalOutcome),
    CmdlineDockState(CmdlineDockState),
    CmdlineInsertText(String),
    CmdlineRuns(CmdlineRunsSnapshot),
    CmdlineOutputWindow(CmdlineOutputWindow),
    CmdlineHistory(CmdlineHistoryWindow),
    CmdlineCompletion(CmdlineCompletionWindow),
    FavoriteRelocation(Box<HotlistRelocateResult>),
    ProjectPlaces(ProjectPlacesSnapshot),
    GroupOpenStatus(Box<GroupOpenStatus>),
    MissingFolderCreation(Box<MissingFolderCreationResult>),
    FavoriteTargetResolution(DynamicTargetResolution),
    BindingPreview(BindingPreview),
    FolderPickerBindings(FolderPickerBindings),
    TransferDraft(TransferDraft),
    TransferFilter(TransferFilter),
    TransferValidation(TransferValidation),
    TransferConfirmation(TransferConfirmation),
    TransferReleased {
        capture: u64,
    },
    /// Answers [`Query::ChosenScope`].
    ChosenScope(ChosenScope),
    FolderFavoriteDraft(FolderFavoriteDraft),
    DroppedFavoriteDraft(DroppedFavoriteDraft),
    DroppedFavoriteCancelled {
        intent: String,
    },
    DroppedFavoriteReleased {
        token: u64,
    },
    FolderDestination(ResolvedFolderDestination),
    TransferDestination(FolderDestinationResolution),
    FolderOpen(FolderOpenResult),
    /// `hotlist.go` for a pair record.
    PairOpen(PairOpenResult),
    /// `hotlist.open_group`.
    GroupOpen(GroupOpenResult),
    /// `hotlist.undo_open`.
    UndoOpen(UndoOpenResult),
    FolderCompletion(FolderCompletionWindow),
    FolderSearch(FolderSearchWindow),
    /// Answers [`Query::FolderSuggestions`].
    FolderSuggestions(FolderSuggestionsWindow),
    /// Answers `folders.forget_suggestion`.
    ForgetSuggestion(ForgetSuggestionOutcome),
    /// Answers `folders.clear_suggestions`.
    ClearSuggestions(ClearSuggestionsOutcome),
    /// Suggestion side effects of an effective settings change.
    SuggestionSettingsUpdated {
        disabled: Option<SuggestionSettingsTransition>,
        purge: Option<ExclusionPurgeOutcome>,
        fresh: bool,
        /// History outcome when the same command also changed retention.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        history: Option<HistorySettingsUpdate>,
        /// Deletion of the recent-folders file when the command turned
        /// `record_recent_folders` off.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recent_folders: Option<SuggestionSettingsTransition>,
    },
    /// Answers `folders.recent_clear`: the recent-folders file was deleted, or
    /// the paths that could not be.
    RecentFoldersCleared(SuggestionSettingsTransition),
    /// A saved or previewed History retention change.
    HistorySettingsUpdated(HistorySettingsUpdate),
    FolderQuickMenu(FolderQuickMenu),
    FolderContext(FolderOpenContext),
    /// Answers [`Query::PlaceAvailability`].
    PlaceAvailability(PlaceAvailability),
    FileToolStarted {
        request_id: u64,
        total: u64,
    },
    FileTool(FileToolWindow),
    /// Answers [`Query::ExportFiles`].
    FileExport(FileExport),
    /// Answers [`Query::PropertiesRoute`] — the decision only; nothing opened.
    PropertiesRoute(PropertiesRoute),
    /// Answers [`Query::ShellMenuRoute`] / [`Query::FolderShellMenuRoute`].
    ShellMenuRoute(ShellMenuRoute),
    /// Answers [`Query::ListWindow`].
    Window(WindowResult),
    /// Answers [`Query::Workspace`].
    Workspace(WorkspaceSnapshot),
    /// Answers [`Query::PaneChrome`].
    PaneChrome(PaneChromeSnapshot),
    /// Answers [`Query::SelectionSummary`].
    SelectionSummary(SelectionSummary),
    /// Answers `select.context_prepare`: captured menu-action scope.
    ContextScope(ContextScope),
    /// Answers [`Query::Commands`].
    Commands(Vec<CommandInfo>),
    /// Answers [`Query::Hotlist`].
    Hotlist(HotlistWindow),
    /// Durable favorite mutation result, including revision and bounded Undo.
    FavoriteMutation(FavoriteMutationResult),
    FavoritesImportStarted(FavoritesImportStarted),
    FavoritesImportPreview(Box<FavoritesImportPreviewWindow>),
    FavoritesImportConnectionMatches(Box<FavoritesImportConnectionMatchesWindow>),
    FavoritesImportApplied(FavoritesImportApplied),
    FavoritesImportCancelled(FavoritesImportCancelled),
    FavoritesExported(FavoritesExported),
    /// Answers [`Query::Locations`].
    Locations(Vec<LocationInfo>),
    /// Answers [`Query::LocationCapabilities`].
    LocationCapabilities(LocationCapabilities),
    NetworkShares(NetworkShares),
    OpenOutcomes(Vec<OpenAttempt>),
    /// Answers [`Query::DiscoveredLocations`].
    DiscoveredLocations(DiscoveredLocations),
    /// Answers [`Query::NetworkCatalogue`].
    NetworkCatalogue(CatalogueResult),
    /// Answers [`Query::DiscoveryStatus`].
    DiscoveryStatus(DiscoveryStatusSnapshot),
    /// Answers [`Query::SmbMountAssistance`].
    SmbMountAssistance(SmbMountAssistance),
    /// Answers [`Query::TabHistory`].
    TabHistory(TabHistory),
    /// Answers [`Query::ResolveChord`].
    ChordResolution(ChordResolution),
    /// Answers [`Query::Jobs`].
    Jobs(Vec<JobInfo>),
    /// Answers [`Query::Job`] — `None` when the id names no job.
    Job(Option<JobInfo>),
    /// Answers [`Query::JobErrors`].
    JobErrors(JobErrorWindow),
    /// Answers [`Query::QueueWindow`].
    QueueWindow(QueueWindow),
    /// Answers [`Query::QueueSummary`].
    QueueSummary(QueueSummary),
    /// Answers [`Query::TransferDetail`].
    TransferDetail(Observation),
    /// Answers [`Query::FileOutcomeWindow`].
    FileOutcomeWindow(FileOutcomeWindow),
    /// Answers [`Query::Undo`].
    Undo(UndoInfo),
    /// Answers [`Command::SubmitJob`], naming the job that was queued.
    ///
    /// A command that produces a value is unusual here, and deliberate: a
    /// caller that could not learn the id would have to guess which of the
    /// queue's jobs was its own.
    JobQueued(JobId),
    /// Answers [`Command::RetryFailed`], including refusals and dry runs.
    RetryFailed(RetryOutcome),
    /// Answers [`Command::RevealJobPath`]: the pane shows `folder`. `item`
    /// is the job's path that was asked for. When it no longer exists,
    /// `missing` is the first path below `folder` that is gone (the item
    /// itself when only it is gone) and the cursor is not on it.
    Revealed {
        folder: VPathRepr,
        item: VPathRepr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        missing: Option<VPathRepr>,
    },
    /// Answers [`Query::Settings`].
    Settings(SettingsSnapshot),
    /// Answers [`Query::AccentColors`].
    AccentColors(AccentPalettes),
    /// Answers [`Query::EditorDiagnostics`].
    EditorDiagnostics(EditorDiagnosticsSnapshot),
    /// Answers [`Query::Session`].
    Session(SessionSnapshot),
    /// Displacements in the workspace's active desktop or terminal composition.
    /// The legacy command ID vector remains sorted and deduplicated.
    KeymapRebound {
        displaced: Vec<String>,
        #[serde(default)]
        displaced_bindings: Vec<DisplacedCommandBinding>,
    },
    /// Answers [`Query::CursorPath`] — `None` when the active pane's active
    /// tab has no cursor entry. `None` is a successful answer naming
    /// absence, the same "absence is a variant, not an empty string" shape
    /// [`Self::Job`] already uses, so a caller cannot mistake "nothing under
    /// the cursor" for a path that happens to render empty.
    CursorPath(Option<VPathRepr>),
    /// Answers [`Query::DiffWindow`] with retained progress and bounded rows.
    DiffWindow(DiffWindowAnswer),
    SyncWindow(SyncWindowAnswer),
    /// Answers [`Query::View`] and [`Query::QuickView`] — session metadata
    /// plus a mode-tagged bounded window. Both queries share this shape so
    /// a frontend can render F3 and Ctrl+Q with one payload type.
    View(ViewResult),
    /// Answers [`Query::ViewerDocumentPreview`].
    ViewerDocumentPreview(ViewerDocumentPreview),
    /// Answers [`Query::ViewerTableWindow`].
    ViewerTableWindow(DocumentPreview<TableWindow>),
    /// Answers [`Query::QuickViewFolder`].
    QuickViewFolder(QuickViewFolderSummary),
    /// Answers [`Query::Find`] — hit window plus find-results cursor.
    Find(FindResult),
    /// Answers [`Query::FindStatus`] — find status and counts, no rows.
    FindStatus(FindStatus),
    /// Answers [`Query::ArchiveIndexStatus`].
    ArchiveIndexStatus(ArchiveIndexStatus),
    /// Answers [`Query::FindIndexStatus`].
    FindIndexStatus(FindIndexStatus),
    /// Answers [`Query::FindExtensionGroups`] — the versioned group table.
    FindExtensionGroups(FindExtensionGroupTable),
    /// Answers [`Query::FindSkipped`] — one page of skipped entries.
    FindSkipped(FindSkippedPage),
    /// Answers [`Query::FindResults`] — one page of the refined view.
    FindResults(FindResultsPage),
    /// Answers [`Query::FindPreview`] — one hit's bounded text context.
    FindPreview(FindPreview),
    /// Answers [`Query::SavedSearches`] — saved searches in saved order.
    SavedSearches(Vec<SavedSearchInfo>),
    /// Answers [`Query::SavedSearch`] — one saved search as a draft.
    SavedSearch(SavedSearchDraft),
    /// Answers [`Query::RecentSearches`] — the history, newest first.
    RecentSearches(RecentSearchList),
    /// Answers [`Query::RecentSearch`] — one recent entry as a draft.
    RecentSearch(RecentSearchDraft),
    /// Answers [`Query::MultiRenamePreview`] — preview rows plus undo flags.
    MultiRenamePreview(MultiRenamePreviewResult),
    /// Answers [`Query::MultiRenamePresets`].
    MultiRenamePresets(MultiRenamePresetSnapshot),
    /// Answers [`Query::Connections`] — saved connections with status flags.
    Connections(Vec<ConnectionInfo>),
    /// Answers [`Query::ConnectionRecord`] — `None` when no record carries the
    /// id (see that query's doc comment for why absence is data).
    ConnectionRecord(Option<ConnectionInfo>),
    /// Answers [`Query::ConnectionAttempts`] — a bounded window or a
    /// re-anchoring generation.
    ConnectionAttempts(ConnectionAttemptsResult),
    /// Answers [`Query::ConnectionAttempt`] — the current registry generation
    /// plus the attempt, when it exists.
    ///
    /// `None` is a successful answer naming absence: an id that is neither
    /// pending nor retained (settled and evicted, or never admitted) is a
    /// normal polling outcome, and the same shape [`Self::Job`] already uses
    /// keeps a caller from mistaking "gone" for a failed transport.
    ConnectionAttempt(Option<ConnectionAttemptSnapshot>),
    /// Answers [`Query::ConnectionAttemptSubscribe`] — how many subscribers
    /// the shared attempt now serves.
    ConnectionAttemptSubscribers {
        /// Subscribers this attempt serves after the subscribe.
        subscribers: u64,
    },
    /// Answers [`Query::RenameTargetValidate`] — the identity evidence behind
    /// one captured listing row.
    RenameTarget(RenameTargetIdentity),
    /// Answers [`Query::RecoverySnapshot`] — a bounded window over
    /// recovery-worthy tabs (every Unavailable tab, plus every still-live
    /// `file` route genuinely mid-retry), or a re-anchoring generation.
    RecoverySnapshot(RecoverySnapshotResult),
    /// Answers [`Query::RestoreSnapshot`] — the settled startup auto-reconnect
    /// and remote-tab restore outcome.
    RestoreSnapshot(RestoreSnapshotResult),
    /// Answers [`Command::StopRecoveryAttempt`] — the attempt's real settled
    /// outcome plus the bounded jobs/tabs it affects.
    RecoveryStop(RecoveryStopResult),
    /// Answers [`Query::TrashWindow`].
    TrashWindow(TrashWindow),
}

/// Object-identity evidence for one row captured from a listing window.
///
/// # Why a token, and why it is opaque
/// An inline rename draft outlives the listing it was opened on. Reattaching
/// it after a refresh needs the answer to "is the row at this index still the
/// same OBJECT", and every cheaper answer is wrong: a basename can be reused,
/// an index is a position, and a core `EntryId` is a slot number that a later
/// insert recycles (`crates/quickthorn-core/src/listing.rs`). The token carries what
/// actually identifies the object — the provider's `ObjectIdentity` when it
/// supplies one, the slot's insert stamp otherwise — mixed with the
/// enumeration epoch so a `Rescan` cannot resurrect a stale slot.
///
/// It is opaque on purpose: a frontend carries it back verbatim and never
/// parses it, so core may strengthen what the token encodes (as it does when
/// a provider starts reporting `ObjectIdentity`) without a wire change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RenameTargetIdentity {
    /// Whether the row addressed by the query resolved at all.
    ///
    /// `false` is not an error: it is the honest answer for an index past the
    /// end of the listing, a superseded generation, or a token that no longer
    /// matches the object now at that index. Absence is data here for exactly
    /// the reason [`QueryResult::Job`]'s `Option` documents.
    pub same_object: bool,
    /// The listing generation the answer was resolved under — the value a
    /// reattached draft must carry to a later submission.
    pub generation: u64,
    /// The listing source the answer was resolved under.
    pub source_id: u64,
    /// The row's current basename, for copy and accessibility. Never identity.
    pub name: String,
    /// The opaque per-object token. Empty when `same_object` is false.
    pub entry_token: String,
    /// The view index the object sits at now — where a reattached draft must
    /// address it. Differs from the queried index when rows moved under the
    /// captured object (a sibling arrived or left); echoes the queried index
    /// when `same_object` is false.
    #[serde(default)]
    pub index: u64,
}

/// Known current reachability of a Location or saved connection.
///
/// This is deliberately separate from mounted/connected action state. `Unknown`
/// means no cached reachability fact; it must not be presented as offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum LocationAvailability {
    Available,
    Unavailable,
    Unknown,
}

/// Transport options are absent on legacy SFTP and SMB records.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RemoteFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls_mode: Option<TlsMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unencrypted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearer: Option<bool>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TlsMode {
    Explicit,
    Implicit,
    None,
}

/// The exact transport, including the credential boundary for insecure profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferProtocol {
    Ftp,
    Ftps,
    ImplicitFtps,
    WebDav { unencrypted: bool, bearer: bool },
}
impl TransferProtocol {
    pub fn fields(self, root: Option<&str>) -> RemoteFields {
        match self {
            Self::WebDav {
                unencrypted,
                bearer,
            } => RemoteFields {
                base_path: Some(root.unwrap_or("/").into()),
                unencrypted: Some(unencrypted),
                bearer: Some(bearer),
                tls_mode: None,
            },
            _ => RemoteFields {
                tls_mode: Some(match self {
                    Self::Ftp => TlsMode::None,
                    Self::ImplicitFtps => TlsMode::Implicit,
                    _ => TlsMode::Explicit,
                }),
                unencrypted: Some(self == Self::Ftp),
                ..Default::default()
            },
        }
    }
    pub fn kind(self) -> ConnectionKind {
        match self {
            Self::Ftp => ConnectionKind::Ftp,
            Self::Ftps | Self::ImplicitFtps => ConnectionKind::Ftps,
            Self::WebDav { .. } => ConnectionKind::WebDav,
        }
    }
    pub fn default_port(self) -> u16 {
        match self {
            Self::Ftp | Self::Ftps => 21,
            Self::ImplicitFtps => 990,
            Self::WebDav {
                unencrypted: true, ..
            } => 80,
            Self::WebDav { .. } => 443,
        }
    }
    pub fn scheme(self) -> &'static str {
        match self {
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
            Self::ImplicitFtps => "ftps-implicit",
            Self::WebDav {
                unencrypted: true, ..
            } => "dav",
            Self::WebDav { .. } => "davs",
        }
    }
}
impl ConnectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sftp => "sftp",
            Self::Smb => "smb",
            Self::Ftp => "ftp",
            Self::Ftps => "ftps",
            Self::WebDav => "webdav",
        }
    }
}
/// Connection kind on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    Ftp,
    Ftps,
    WebDav,
    /// SFTP remote.
    Sftp,
    /// SMB share.
    Smb,
}

/// How an SFTP connection signs in. One method per connect; Quickthorn does not
/// fall back from one to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SftpAuthMethod {
    /// Password, explicit or from the credential store.
    #[default]
    Password,
    /// A private key file (`key_file`), with an optional passphrase.
    Key,
    /// The running SSH agent.
    Agent,
}

impl SftpAuthMethod {
    /// True for the default, so a password record's wire form is unchanged.
    #[must_use]
    pub fn is_password(&self) -> bool {
        *self == Self::Password
    }
}

/// One saved remote connection — answers part of [`Query::Connections`].
///
/// Non-secret fields only (nickname, kind, host, port, username, remote root,
/// optional SMB share, auto-reconnect, shared location identity) plus separate
/// availability, connected, and credential-presence facts. Secrets MUST NEVER
/// appear here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionInfo {
    #[serde(flatten)]
    pub transport: RemoteFields,
    /// Opaque, stable saved-record id — the address `connections.update` /
    /// `connections.rename` / `connections.forget` and
    /// [`Query::ConnectionRecord`] take.
    ///
    /// Persistence identity only, and deliberately **not**
    /// [`Self::location_id`]: that one is derived from the endpoint
    /// (`user@host:port#root` / `host/share`) and changes when the endpoint
    /// does, while this one survives a rename or an endpoint edit
    /// (`design.md` decision 1 — the saved-record namespace is distinct from
    /// the derived endpoint identity). Additive on the wire: a legacy caller
    /// that ignores it keeps working, and nickname-addressed commands remain
    /// valid adapters.
    pub id: String,
    pub nickname: String,
    pub kind: ConnectionKind,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub remote_root: Option<String>,
    pub auto_reconnect: bool,
    /// SMB share name. Present for `kind=smb`; omitted for SFTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// Deterministic id shared with this connection's mounted [`LocationInfo`].
    pub location_id: String,
    /// True when a remote [`LocationInfo`] matching this connection is mounted.
    pub connected: bool,
    /// Cached reachability only; separate from `connected` and action selection.
    pub availability: LocationAvailability,
    /// True when the keychain reports a credential for this account (no secret).
    /// For a key record: a stored passphrase for its key file.
    pub credential_present: bool,
    /// SFTP sign-in method. Omitted for the default (`password`).
    #[serde(default, skip_serializing_if = "SftpAuthMethod::is_password")]
    pub auth: SftpAuthMethod,
    /// Private key file path when `auth` is `key`. Never a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// One explicit write intent for an optional record field.
///
/// # Why a tri-state and not `Option<String>`
/// `connections.update` documents "an omitted field keeps its stored value",
/// so a wire `Option` collapses two different intents into one: a caller that
/// omits the field and a caller that sends JSON `null` both deserialize to
/// `None`, and a field can therefore never be *cleared*. This type separates
/// them:
///
/// | wire JSON | variant | stored result |
/// |---|---|---|
/// | field absent | [`Self::Keep`] | unchanged |
/// | `null` | [`Self::Clear`] | `None` |
/// | `"value"` | [`Self::Set`] | `Some("value")` |
///
/// The bare spellings are exactly what `connections.update`'s argument fields
/// serialize to (`serialize_optional_field_update`), so a caller round-trips by
/// echoing what it read. This type derives `Deserialize`/`Serialize` for its
/// Rust-level use (and for `schemars` to see the closed set of intents), but the
/// command argument carries it through the two helpers below — a `null` and an
/// absent field are indistinguishable to `serde`'s own `Option` handling, which
/// is the whole reason the helpers exist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionFieldUpdate<T> {
    /// Leave the stored value exactly as it is.
    #[default]
    Keep,
    /// Drop the stored value (`None`).
    Clear,
    /// Replace the stored value.
    Set(T),
}

impl<T> ConnectionFieldUpdate<T> {
    /// True for [`Self::Keep`], the `skip_serializing_if` predicate that keeps
    /// an unchanged field off the wire entirely.
    #[must_use]
    pub fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }

    /// The value a write would store, given the current stored `Option`.
    ///
    /// The one place the tri-state is applied, so no caller can accidentally
    /// treat `Clear` as "keep" or `Keep` as "clear".
    #[must_use]
    pub fn apply(self, current: Option<T>) -> Option<T> {
        match self {
            Self::Keep => current,
            Self::Clear => None,
            Self::Set(value) => Some(value),
        }
    }
}

/// Deserialize an optional record field from the three wire spellings above.
///
/// A missing field never reaches this function (`#[serde(default)]` supplies
/// [`ConnectionFieldUpdate::Keep`]); JSON `null` is the explicit clear; a bare
/// value is a set.
fn deserialize_field_update<'de, D, T>(
    deserializer: D,
) -> std::result::Result<ConnectionFieldUpdate<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(|value| match value {
        Some(value) => ConnectionFieldUpdate::Set(value),
        None => ConnectionFieldUpdate::Clear,
    })
}

/// The [`deserialize_field_update`] spelling a `#[serde(deserialize_with)]`
/// attribute names (a generic function cannot be named there without its type
/// parameters).
///
/// # Errors
/// Propagates the underlying deserializer's error unchanged.
pub fn deserialize_optional_field_update<'de, D>(
    deserializer: D,
) -> std::result::Result<ConnectionFieldUpdate<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_field_update(deserializer)
}

/// The [`serialize_field_update`] spelling a `#[serde(serialize_with)]`
/// attribute names.
///
/// # Errors
/// Propagates the underlying serializer's error unchanged.
pub fn serialize_optional_field_update<S>(
    value: &ConnectionFieldUpdate<String>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    match value {
        ConnectionFieldUpdate::Set(inner) => inner.serialize(serializer),
        ConnectionFieldUpdate::Keep | ConnectionFieldUpdate::Clear => serializer.serialize_none(),
    }
}

/// Which protocol a connection attempt speaks. Wire mirror of
/// `quickthorn_core::ConnectionAttemptKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionAttemptKind {
    Ftp,
    Ftps,
    WebDav,
    /// SSH/SFTP endpoint, authenticated by Quickthorn with an explicit or stored
    /// password.
    Sftp,
    /// SMB endpoint, authenticated by the operating system. Quickthorn never passes
    /// a password.
    Smb,
}

/// The typed stage a pending attempt is in.
///
/// A frontend reads this value; it never parses a message or invents a
/// percentage (`design.md` decision 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAttemptStage {
    /// Arguments and endpoint shape are being checked.
    Validating,
    /// The server's identity is being checked before any credential is used.
    VerifyingHost,
    /// A credential must be supplied before the attempt can continue.
    CredentialsRequired,
    /// Credentials are being presented to the endpoint.
    Authenticating,
    /// A bounded OS mount is running and is being waited on outside the lock.
    AwaitingOs,
    /// The OS work finished and the matching mount is being located.
    LocatingMount,
    /// The connected location is being registered and navigated to.
    Opening,
    /// The attempt has a terminal outcome.
    Finished,
}

/// What an attempt was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAttemptAction {
    /// Connect the endpoint and, when a still-valid captured intent exists,
    /// open the resulting location in it.
    ConnectAndOpen,
    /// Persist one shortcut with **no** network work and no pane change — the
    /// editor's "Save only" confirmation.
    SaveOnly,
}

/// The navigation half of a settled attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAttemptOpen {
    /// No pane was named, so there was nothing to navigate.
    NotRequested,
    /// The captured tab was navigated to the connected location.
    Navigated,
    /// The connection succeeded but the captured tab had moved, closed or
    /// been superseded — catalogue truth landed, navigation did not.
    IntentStale,
    /// The connection never produced a location to open.
    NotConnected,
}

/// One connection attempt as a caller observes it, pending or settled.
///
/// `pending` and `terminal` are mutually exclusive halves: while the attempt is
/// in flight only the pending half is present; once it has an outcome only the
/// terminal half is. The typed [`Self::stage`] and the separate
/// connect/open/save/keychain/folder halves are what let a frontend tell
/// "connected but not saved" from "not connected" without parsing a message
/// (frontend-api spec, "Attempt result").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionAttemptSnapshot {
    /// Caller-named attempt id this snapshot describes.
    pub attempt: u64,
    /// Monotonic generation the attempt carried when it was admitted.
    pub generation: u64,
    /// Current workspace attempt-registry generation — the value to page
    /// against, always present so a stale read can re-anchor.
    pub registry_generation: u64,
    /// Typed stage, never text to parse.
    pub stage: ConnectionAttemptStage,
    /// Non-secret endpoint context (`kind`/`host`/`port`/`username`, plus
    /// `remote_root` or `share`). A password is never part of this payload —
    /// the only secret-bearing field on the whole contract is
    /// `connections.attempt.begin`'s command argument.
    pub endpoint: ConnectionEndpointInfo,
    /// `"connect_and_open"` / `"save_only"` — what the attempt was asked to do.
    pub action: ConnectionAttemptAction,
    /// The pending half, while the attempt is in flight. `None` once it has a
    /// terminal outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<PendingConnectionAttemptInfo>,
    /// The terminal half, once the attempt settled. `None` while pending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<TerminalConnectionAttemptInfo>,
}

/// Non-secret endpoint context of one attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionEndpointInfo {
    #[serde(flatten)]
    pub transport: RemoteFields,
    /// `"sftp"` / `"smb"`.
    pub kind: ConnectionAttemptKind,
    /// Hostname or IP.
    pub host: String,
    /// TCP port (SFTP; `0` for SMB).
    pub port: u16,
    /// SFTP username (empty for SMB).
    pub username: String,
    /// Sanitized SFTP start folder. `None` when the endpoint has none or the
    /// value could not be displayed safely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_root: Option<String>,
    /// Sanitized SMB share name. `None` for SFTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
}

/// The in-flight half of one attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PendingConnectionAttemptInfo {
    /// How many subscribers this shared attempt currently serves.
    pub subscribers: u64,
}

/// The settled half of one attempt: separate connect / open / save / keychain
/// / folder outcomes, so a frontend can tell "connected but not saved" from
/// "not connected" without parsing a message.
///
/// Every text field here is sanitized (`sanitize_display_text`): control
/// characters are neutralized, URL user-info and credential assignments are
/// redacted, and a secret-bearing store error is reported as an opaque
/// refusal rather than echoed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TerminalConnectionAttemptInfo {
    /// Terminal stage — `Finished` for a completion, or the stage the attempt
    /// had reached when it was cancelled or expired.
    pub stage: ConnectionAttemptStage,
    /// The connect half: the registered location id, or why there is none.
    pub connection: ConnectionOutcome,
    /// The navigation half.
    pub open: ConnectionAttemptOpen,
    /// The shortcut-persistence half, when a save was requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveOutcome>,
    /// The keychain half, when consent was given. Never a secret value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keychain: Option<KeychainOutcome>,
    /// The target-folder half, when a captured pane asked for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<ConnectionAttemptFolderInfo>,
}

/// The connect half of a settled attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum ConnectionOutcome {
    /// The endpoint connected and this location id was registered.
    Connected {
        /// Registered location id to open.
        location: String,
    },
    /// No location: the typed reason, sanitized.
    Failed {
        /// Machine-readable reason class, never a message to parse.
        failure: ConnectionAttemptFailureKind,
        /// Sanitized, human-readable detail.
        reason: String,
        /// The presented SSH host key, when the refusal was a trust decision.
        ///
        /// A first-seen or changed key is a typed failure a frontend answers
        /// with a prompt, so the same complete evidence the `ApiErrorKind`
        /// carries rides here too (group-5 review RG-6). Absent for every other
        /// failure class.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host_key: Option<PresentedHostKey>,
    },
}

/// Machine-readable class of a connect refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAttemptFailureKind {
    /// A credential must be supplied before the attempt can continue.
    CredentialsRequired,
    /// The provider refused the connection.
    Provider,
    /// SSH presented a first-seen host key: the trust prompt's decision point.
    /// Its evidence rides [`ConnectionOutcome::Failed::host_key`].
    HostKeyUntrusted,
    /// SSH presented a key that changed relative to known_hosts — a hard
    /// refusal with no accept action. Its evidence rides
    /// [`ConnectionOutcome::Failed::host_key`].
    HostKeyMismatch,
    /// The bounded OS mount failed and no matching location appeared.
    OsMount,
    /// The mount finished but no matching location is listed.
    OsMountMissing,
    /// More than one mount matches, so the caller must choose one.
    AmbiguousMount,
    /// A Save only request never tried to connect.
    NotConnected,
    /// The attempt did not finish inside its own bounded wait.
    Deadline,
    /// The subscriber cancelled before the work finished.
    Cancelled,
}

/// The shortcut-persistence half of a settled attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum SaveOutcome {
    /// The record was persisted.
    Saved {
        /// Stable record id the save minted or replaced. `None` when the save
        /// succeeded but the store could not read the id back: a frontend must
        /// treat that as "saved, address unknown", never poll
        /// `Query::ConnectionRecord` with a fabricated empty id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// The save failed; the connection itself is unaffected.
    Failed {
        /// Sanitized reason.
        reason: String,
    },
}

/// The keychain half of a settled attempt. Never carries the secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "outcome")]
pub enum KeychainOutcome {
    /// The credential was written to the OS keychain.
    Stored,
    /// The write failed; sanitized reason, never the value.
    Failed {
        /// Sanitized reason.
        reason: String,
    },
}

/// The target-folder half of a settled attempt: a denied folder is a folder
/// failure, never an offline endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionAttemptFolderInfo {
    /// Connected location the folder belongs to.
    pub location: String,
    /// The folder that was asked for.
    pub root: String,
    /// Sanitized reason the folder refuses, when it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

/// The bounded attempt list answer to [`Query::ConnectionAttempts`].
///
/// `ReAnchor` is data, not an error: a caller whose `generation` is stale still
/// needs a current value to page against, exactly as
/// [`CatalogueResult::ReAnchor`] documents for the network catalogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum ConnectionAttemptsResult {
    /// The requested window, plus the current registry generation.
    Window(ConnectionAttemptsWindow),
    /// The caller's generation is stale; re-anchor against this one.
    ReAnchor {
        /// Current generation to page against.
        generation: u64,
    },
}

/// One bounded page over the attempt registry.
///
/// Pending attempts are reported in full — they are capped at
/// [`MAX_CONNECTION_ATTEMPT_PENDING`] [`ConnectionAttempts`] slots by core, so
/// the list cannot grow with caller activity. Terminal attempts are the real
/// unbounded-in-principle set and are the ones `offset`/`len` page over, with
/// `len` refused above [`MAX_CONNECTION_ATTEMPT_WINDOW`] **before** any
/// allocation.
///
/// [`ConnectionAttempts`]: crate::Query::ConnectionAttempts
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionAttemptsWindow {
    /// Registry generation this page was taken at.
    pub generation: u64,
    /// Every pending attempt, oldest first. Bounded by core's admission cap.
    pub pending: Vec<ConnectionAttemptSnapshot>,
    /// The requested page of retained terminal attempts, oldest first.
    pub terminal: Vec<ConnectionAttemptSnapshot>,
    /// Offset this page starts at within the retained terminal attempts.
    pub offset: u32,
    /// The `len` this page was taken with (the requested value, or
    /// [`CONNECTION_ATTEMPT_DEFAULT_WINDOW`] when none was given).
    pub len: u32,
    /// Retained terminal attempts in total, before the window.
    pub terminal_total: u32,
    /// Pending attempts in total — equals `pending.len()`, reported so a caller
    /// reads its bound instead of inferring one.
    pub pending_total: u32,
    /// Oldest retained terminal outcomes were dropped to stay within core's
    /// retention cap, so `terminal_total` is a prefix of what happened.
    pub truncated: bool,
}

/// One bounded attempt-window request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionAttemptWindow {
    /// First retained terminal attempt to return.
    #[serde(default)]
    pub offset: u32,
    /// Terminal attempts requested; absent means
    /// [`CONNECTION_ATTEMPT_DEFAULT_WINDOW`], zero means counts only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub len: Option<u32>,
    /// Registry generation the caller last saw, when re-anchoring matters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
}

/// Terminal attempt window returned when a caller omits `len`. Mirrors
/// `quickthorn_core::workspace::DEFAULT_ATTEMPT_WINDOW`.
pub const CONNECTION_ATTEMPT_DEFAULT_WINDOW: u32 = 64;

/// Largest terminal attempt window a caller may request. Mirrors
/// `quickthorn_core::workspace::MAX_ATTEMPT_WINDOW`; a request above it is refused
/// with [`ApiErrorKind::WindowLenExceeded`] before anything is materialised.
pub const CONNECTION_ATTEMPT_MAX_WINDOW: u32 = 128;

/// Pending attempts core admits at once. Mirrors
/// `quickthorn_core::workspace::MAX_PENDING_ATTEMPTS`; the [`ApiErrorKind::Busy`]
/// refusal names the reached cap.
pub const MAX_CONNECTION_ATTEMPT_PENDING: u32 = 32;

/// Subscribers one shared attempt serves. Mirrors
/// `quickthorn_core::workspace::MAX_ATTEMPT_SUBSCRIBERS`.
pub const MAX_CONNECTION_ATTEMPT_SUBSCRIBERS: u32 = 32;

/// One tab this snapshot has something to say about, paired with its live
/// provider retry when one is currently running — one row of
/// [`RecoverySnapshotWindow`].
///
/// Two kinds of row share this one shape (coordinator review, task 4.1
/// follow-up): an Unavailable tab (`cause: Some(..)`, always included,
/// exactly as before) and a still-live `file` route that is genuinely
/// mid-retry (`cause: None`, included only while `retry` is `Some` — a live
/// tab with nothing retrying contributes no new fact here). The second kind
/// closes a real gap: without it, a retry running against a tab that has
/// not yet exhausted was invisible to this snapshot, so a client could
/// never resynchronize onto it (frontend-api spec: "expose … provider-owned
/// retry observations") and a UI could never discover the attempt ID to
/// offer Stop retrying on a still-retrying pane (task 5.1's N13).
///
/// Carries only what `PaneRoute::Unavailable`/`PaneRoute::File` already
/// carry plus addressing (`pane`/`tab`) and this tab's own route
/// generation; never a cached row, credential or secret (frontend-api spec:
/// "omit secrets and cached file contents").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecoveryTabSnapshot {
    pub pane: PaneSide,
    pub tab: TabId,
    /// The retained destination path (mirrors `PaneRoute::Unavailable.path`
    /// / `PaneRoute::File.path`).
    pub path: VPathRepr,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteRouteIdentity>,
    /// `Some` for an Unavailable tab; `None` for a still-live `file` route
    /// that is merely retrying mid-operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<UnavailableCause>,
    #[serde(default)]
    pub has_cached_context: bool,
    /// This tab's own route generation — bumps on every route change, so a
    /// caller can tell whether the row it is looking at is still current
    /// even between reads of the outer window `generation`.
    pub generation: u64,
    /// The live provider retry affecting this tab's path, when one is
    /// currently running. `None` once it settles on an Unavailable tab — a
    /// reconnected tab is no longer Unavailable at all (it leaves this
    /// list), and an exhausted/stopped one is already captured as `cause`
    /// above. Always `Some` on a live `file`-route row (that is the only
    /// reason such a row exists at all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<ProviderRecoveryRef>,
}

/// One bounded page over the workspace's recovery-worthy tabs — the answer
/// to [`Query::RecoverySnapshot`]. Since the live-retry extension (task
/// 4.1 follow-up) this covers every Unavailable tab (`cause: Some`) AND
/// every still-live `file` route genuinely mid-retry (`cause: None`) — not
/// only Unavailable tabs (M2, group-4 review).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecoverySnapshotWindow {
    /// Generation this page was taken at — bumps whenever the set of rows
    /// this snapshot answers changes (a tab became Unavailable,
    /// reclassified, or reopened live; a live retry started or settled).
    pub generation: u64,
    /// The requested page of rows (Unavailable tabs and live-retry tabs
    /// alike), stable pane-then-index order.
    pub tabs: Vec<RecoveryTabSnapshot>,
    pub offset: u32,
    /// The `len` this page was taken with (the requested value, or
    /// [`CONNECTION_ATTEMPT_DEFAULT_WINDOW`] when none was given).
    pub len: u32,
    /// Rows in total (Unavailable tabs and live-retry tabs alike), before
    /// the window.
    pub total: u32,
}

/// The bounded answer to [`Query::RecoverySnapshot`].
///
/// `ReAnchor` is data, not an error — same shape
/// [`ConnectionAttemptsResult::ReAnchor`] documents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum RecoverySnapshotResult {
    Window(RecoverySnapshotWindow),
    ReAnchor {
        /// Current generation to page against.
        generation: u64,
    },
}

/// One saved auto-reconnect connection that failed at startup — sanitized
/// nickname plus reason, never a password or keychain value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RestoreReconnectFailure {
    pub nickname: String,
    pub reason: String,
}

/// One saved remote tab that could not restore — wire mirror of core's
/// `SessionTabRestoreFailure`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RestoreTabFailure {
    pub pane: PaneSide,
    pub tab_index: u64,
    pub saved_path: String,
    pub reason: String,
}

/// The bounded, secret-free answer to [`Query::RestoreSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RestoreSnapshotResult {
    /// Bumps whenever a new auto-reconnect completion or restore tab
    /// failure is folded in.
    pub generation: u64,
    /// Saved-connection nicknames that reconnected successfully.
    pub connected: Vec<String>,
    /// Saved-connection auto-reconnect attempts that failed, sanitized.
    pub reconnect_failures: Vec<RestoreReconnectFailure>,
    /// Saved remote tabs that could not restore.
    pub tab_failures: Vec<RestoreTabFailure>,
    /// Auto-reconnect attempts admitted at startup that have not settled
    /// yet — best-effort visibility; poll again to see them move into
    /// `connected`/`reconnect_failures`.
    pub pending: u32,
}

/// [`SftpConnection::stop_retry`]'s real result, on the wire — wire mirror
/// of `quickthorn_vfs::ProviderRecoveryOutcome` (task 4.1, closes the filed "Stop
/// reports true after success" finding).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryStopOutcome {
    Stopped,
    AlreadyReconnected,
    AlreadyExhausted,
    AlreadyStopped,
    UnknownOrStale,
}

/// One bounded page of jobs a Stop retrying command affected — the
/// `Engine::jobs_waiting_on` disclosure, windowed with the same
/// default-64/max-128 discipline as [`ConnectionAttemptWindow`] rather than
/// crossing the wire as an unbounded `Vec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AffectedJobWindow {
    pub offset: u32,
    pub len: u32,
    pub total: u32,
    pub jobs: Vec<JobId>,
}

/// One bounded page of other Unavailable tabs sharing the same stopped
/// attempt (same retained remote identity) — the tab half of the
/// shared-scope disclosure, same window discipline as [`AffectedJobWindow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AffectedTabWindow {
    pub offset: u32,
    pub len: u32,
    pub total: u32,
    pub tabs: Vec<TabId>,
}

/// The answer to [`Command::StopRecoveryAttempt`] — the attempt's real
/// settled outcome plus the bounded jobs/tabs it affects (queue-ui spec:
/// "Stop retrying SHALL disclose its shared-job scope; ordinary Cancel
/// SHALL remain job-scoped").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecoveryStopResult {
    pub outcome: RecoveryStopOutcome,
    /// The shared recovery generation after this call — bumped only when
    /// `outcome` is `Stopped` (a real recovery-state change). A replayed or
    /// bogus Stop (`UnknownOrStale`, `AlreadyReconnected`,
    /// `AlreadyExhausted`, `AlreadyStopped`) leaves this unchanged, matching
    /// "a read that finds nothing new never republishes".
    pub generation: u64,
    pub affected_jobs: AffectedJobWindow,
    pub affected_tabs: AffectedTabWindow,
}

/// Rules persisted by a named multi-rename preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiRenameRulesSnapshot {
    pub mask: String,
    pub search: String,
    pub replace: String,
    pub regex: bool,
    pub counter_start: u64,
    pub counter_step: u64,
    pub counter_width: usize,
    pub case: MultiRenameCase,
}

impl Default for MultiRenameRulesSnapshot {
    fn default() -> Self {
        Self {
            mask: String::new(),
            search: String::new(),
            replace: String::new(),
            regex: false,
            counter_start: 1,
            counter_step: 1,
            counter_width: 1,
            case: MultiRenameCase::None,
        }
    }
}

/// Case transform applied after the mask, search and replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MultiRenameCase {
    #[default]
    None,
    Upper,
    Lower,
    Title,
}

/// A named rule set. Also the argument for `file.multi_rename.preset_save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiRenamePreset {
    pub name: String,
    pub rules: MultiRenameRulesSnapshot,
}

/// Wire answer for [`Query::MultiRenamePresets`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiRenamePresetSnapshot {
    pub presets: Vec<MultiRenamePreset>,
}

/// Wire answer for [`Query::MultiRenamePreview`].
///
/// Rows mirror core's last preview (source / destination / status). The apply
/// id lets a dialog compare its operation with the workspace-global undo owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiRenamePreviewResult {
    /// Last preview rows; empty when no preview has been computed yet.
    pub rows: Vec<MultiRenamePreviewRow>,
    /// Last apply submitted by this workspace, retained only as bounded
    /// observation metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apply_job_id: Option<JobId>,
    /// True only while the global Ready slot belongs to `apply_job_id`.
    pub undo_slot_armed: bool,
    /// True when `apply_job_id` reached `Completed`.
    pub apply_job_completed: bool,
    /// True while the rows are still receiving image metadata. Apply waits.
    #[serde(default)]
    pub metadata_pending: bool,
    /// True while the editor's names file is available to reload.
    #[serde(default)]
    pub editor_ready: bool,
    /// A failed reload preserved the preview and blocked Apply.
    #[serde(default)]
    pub editor_import_failed: bool,
    /// Explicit basenames in the preview's source order, when in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_names: Option<Vec<String>>,
}

/// One multi-rename preview row on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MultiRenamePreviewRow {
    pub source: String,
    pub destination: String,
    pub status: MultiRenamePreviewStatus,
    /// Informational detail for an unavailable image field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Per-row preview status on the wire (kebab-case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MultiRenamePreviewStatus {
    Ok,
    Unchanged,
    Collision,
    Invalid,
}

/// Wire answer for [`Query::Find`].
///
/// Embeds the existing listing [`WindowResult`] (hit rows, total hit count,
/// completeness, enumeration phase, listing_error) and adds the workspace
/// find-results cursor — a separate concept from [`WindowResult::cursor_index`]
/// (listing cursor within a tab view).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindResult {
    /// Bounded window over current hits. `rows[*].name` is each hit's full
    /// path; `total` is the hit count so far; phase / complete / listing_error
    /// report walk progress. `listing_error` is [`FindStatus::failure`]: set
    /// only when the search failed — per-root failures and unlistable
    /// folders are in `coverage`.
    pub window: WindowResult,
    /// Find-results cursor index used when `find.jump` omits an explicit
    /// index (workspace `find_cursor`).
    pub find_cursor: u64,
    /// Entries visited by the walk so far — progress feedback only; says
    /// nothing about hit count (`window.total`).
    pub scanned: u64,
    /// Directory the walk is currently listing (display string) — live
    /// progress feedback. `None` once the walk has settled (complete, failed,
    /// or cancelled): a settled walk is no longer "in" any directory.
    #[serde(default)]
    pub current_dir: Option<String>,
    /// How the walk ended, set by core — see [`FindOutcome`] for how it maps
    /// onto `window.complete` / `window.enumeration_phase`. Absent from an
    /// older peer → [`FindOutcome::Unknown`], never proof of exhaustion.
    #[serde(default)]
    pub outcome: FindOutcome,
    /// The criteria this session was started with, captured by core at
    /// `find.start` — labels and reopens results without the frontend's
    /// (possibly edited, unsent) draft. `None` from an older peer, or for a
    /// session not started through `find.start`.
    #[serde(default)]
    pub query: Option<FindQueryInfo>,
    /// Per-root status (aligned with `query.roots`). Empty from an older
    /// peer.
    #[serde(default)]
    pub coverage: FindCoverage,
}

/// What a find has covered so far — one status per submitted root, and what
/// it left out on purpose. Intentional exclusions are counted here, apart
/// from anything that could not be searched (a `failed` / `partial` root).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct FindCoverage {
    /// One entry per [`FindQueryInfo::roots`] entry, in the same order.
    #[serde(default)]
    pub roots: Vec<FindRootStatus>,
    /// Folders left out on purpose — matched by `exclude_folders`, or hidden
    /// under `hidden: exclude`. Never listed, so their contents are neither
    /// searched nor counted.
    #[serde(default)]
    pub excluded_folders: u64,
    /// Other entries (files, links) left out on purpose — matched by
    /// `exclude_files`, or hidden under `hidden: exclude`.
    #[serde(default)]
    pub excluded_files: u64,
    /// Entries excluded by Git ignore rules, including pruned directories.
    #[serde(default)]
    pub skipped_git_ignored: u64,
    /// Entries every other criterion kept but that could not be judged
    /// because the provider reported no metadata the search needs (no
    /// modified time under a date criterion): skipped — neither hits nor
    /// silently dropped. Incomplete coverage, unlike the exclusions above.
    #[serde(default)]
    pub skipped_unknown_metadata: u64,
    /// Content candidates that could not be opened or failed part-way
    /// through a read: not judged — never a hit, not even a
    /// `not_contains` one. Incomplete coverage.
    #[serde(default)]
    pub skipped_unreadable: u64,
    /// Content candidates that were read but are not valid UTF-8 (content
    /// search covers UTF-8 text; the whole file is validated as it is
    /// read): skipped unless a `contains`/`regex` match was found first —
    /// never a `not_contains` hit. Incomplete coverage.
    #[serde(default)]
    pub skipped_invalid_encoding: u64,
    /// Content candidates with a NUL byte in their first 8 KiB (binary;
    /// git's rule): not searched as text — never a hit. Incomplete coverage.
    #[serde(default)]
    pub skipped_binary: u64,
    /// Content candidates longer than [`FIND_CONTENT_SCAN_LIMIT_BYTES`]
    /// without a match in that many leading bytes (under `not_contains`: any
    /// whose listed size is past the limit, which is then not opened):
    /// never a hit. Incomplete coverage.
    #[serde(default)]
    pub skipped_over_limit: u64,
    /// Content candidates a cloud service keeps online only: reading them
    /// would download them, so they are not opened. Incomplete coverage.
    #[serde(default)]
    pub skipped_online_only: u64,
    /// Folders that could not be listed below a root, or were listed only
    /// in part (an entry the provider could not return — a root's own
    /// folder included): that root is `partial`. Incomplete coverage.
    #[serde(default)]
    pub skipped_listing_failures: u64,
    /// Files opened to read content so far — `0` for a name/metadata-only
    /// search, which never reads content (so binary or unreadable files are
    /// ordinary hits there, not skips).
    #[serde(default)]
    pub content_reads: u64,
    /// Allowlisted archives opened and inspected so far — `0` when
    /// `search_archives` is `false`.
    #[serde(default)]
    pub archives_inspected: u64,
    /// Archives skipped because their headers or members are encrypted /
    /// password-protected. Incomplete coverage.
    #[serde(default)]
    pub skipped_archives_encrypted: u64,
    /// Archives skipped because they were corrupt, malformed, or failed to
    /// read/decompress. Incomplete coverage.
    #[serde(default)]
    pub skipped_archives_corrupt: u64,
    /// Archives skipped or stopped early because they hit the per-archive or
    /// per-member uncompressed byte cap, zip-bomb ratio guard, or
    /// `max_archive_depth` nesting limit. Incomplete coverage.
    #[serde(default)]
    pub skipped_archives_truncated: u64,
    /// Everything the criteria allow was searched: the walk is `exhausted`,
    /// every root is `complete` (or a `duplicate`), and nothing was skipped
    /// (every `skipped_*` counter is `0`). False while running, after a
    /// stop or failure, and whenever any root failed or is partial — even
    /// though such a multi-root search still ends `exhausted`. Intentional
    /// exclusions never make it false. `false` from an older core: unknown.
    #[serde(default)]
    pub complete: bool,
}

/// Most bytes of one file a content criterion reads (1 GiB). A match inside
/// them counts; a longer file without one is skipped
/// ([`FindCoverage::skipped_over_limit`]), never a negative hit.
pub const FIND_CONTENT_SCAN_LIMIT_BYTES: u64 = 1 << 30;

/// Default maximum archive nesting depth when `search_archives` is enabled
/// (`1` = top-level archives only, `2` = archives inside archives).
pub const FIND_ARCHIVE_DEPTH_DEFAULT: u8 = 2;

/// Hard upper bound accepted for `max_archive_depth` in Find criteria.
pub const FIND_ARCHIVE_DEPTH_MAX: u8 = 8;

/// Default uncompressed byte limit scanned per archive member during Find
/// content search (16 MiB).
pub const FIND_ARCHIVE_MEMBER_SCAN_LIMIT_BYTES: u64 = 16 * 1024 * 1024;

/// Default total uncompressed byte budget scanned per archive during Find
/// (128 MiB). Exceeding it stops scanning that archive and records
/// [`FindSkipReason::ArchiveTruncated`].
pub const FIND_ARCHIVE_SCAN_LIMIT_BYTES: u64 = 128 * 1024 * 1024;

/// Default maximum uncompressed-to-compressed expansion ratio before an
/// archive stream trips the zip-bomb guard ([`FindSkipReason::ArchiveTruncated`]).
pub const FIND_ARCHIVE_MAX_EXPANSION_RATIO: u64 = 100;

fn default_find_archive_depth() -> u8 {
    FIND_ARCHIVE_DEPTH_DEFAULT
}

/// Most entries one [`Query::FindSkipped`] page returns; a larger `len` is
/// clamped to it.
pub const FIND_SKIPPED_PAGE_MAX: u32 = 200;
/// Most skipped entries one find session retains for [`Query::FindSkipped`].
/// Later skips are still counted ([`FindSkippedPage::total`], the
/// [`FindCoverage`] counters) and flagged
/// ([`FindSkippedPage::more_not_retained`]), but not listed.
pub const FIND_SKIPPED_RETAINED_MAX: usize = 10_000;

/// Why an entry a find could not judge was skipped
/// ([`FindSkippedEntry::reason`]). Every reason is incomplete coverage —
/// intentional exclusions are never listed as skips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindSkipReason {
    /// Git ignore rules could not be checked for a directory.
    GitIgnoreUnavailable,
    /// Every other criterion kept it, but a date criterion cannot judge an
    /// entry without a modified time ([`FindCoverage::skipped_unknown_metadata`]).
    UnknownMetadata,
    /// Its content could not be opened or read to the end
    /// ([`FindCoverage::skipped_unreadable`]).
    Unreadable,
    /// Not valid UTF-8, and no match found
    /// ([`FindCoverage::skipped_invalid_encoding`]).
    InvalidEncoding,
    /// Binary content ([`FindCoverage::skipped_binary`]).
    Binary,
    /// Past [`FIND_CONTENT_SCAN_LIMIT_BYTES`] without a match
    /// ([`FindCoverage::skipped_over_limit`]).
    OverLimit,
    /// Kept online only by a cloud service; not opened, because that would
    /// download it ([`FindCoverage::skipped_online_only`]).
    OnlineOnly,
    /// A folder below a root could not be listed, or an entry of a searched
    /// folder could not be returned; the path is that folder, and its root
    /// is `partial`
    /// ([`FindCoverage::skipped_listing_failures`]).
    ListingFailed,
    /// A root could not be listed at all; its [`FindRootStatus`] is `failed`.
    RootFailed,
    /// An archive (or member inside it) is encrypted / password-protected
    /// ([`FindCoverage::skipped_archives_encrypted`]).
    ArchiveEncrypted,
    /// An archive was corrupt, truncated on disk, or unreadable during
    /// inspection ([`FindCoverage::skipped_archives_corrupt`]).
    ArchiveCorrupt,
    /// An archive exceeded the uncompressed byte cap, expansion ratio guard,
    /// or `max_archive_depth` nesting limit
    /// ([`FindCoverage::skipped_archives_truncated`]).
    ArchiveTruncated,
}

/// One skipped entry ([`Query::FindSkipped`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindSkippedEntry {
    /// The entry's full display path (for `listing_failed` / `root_failed`,
    /// the folder), bounded like every find text.
    pub path: FindQueryText,
    /// Why it was skipped.
    pub reason: FindSkipReason,
    /// The provider's error, for `unreadable`, `listing_failed` and
    /// `root_failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ApiError>,
}

/// Answer of [`Query::FindSkipped`]: one page of the session's skipped
/// entries, in walk order (root order, then the order results publish).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindSkippedPage {
    /// The session these belong to (same as [`FindStatus::session`]).
    pub session: u64,
    /// Every skip so far, retained or not — root failures included.
    pub total: u64,
    /// Entries retained for paging, at most [`FIND_SKIPPED_RETAINED_MAX`].
    pub retained: u64,
    /// More entries were skipped than retained; the counters still count
    /// them.
    pub more_not_retained: bool,
    /// Index of `entries[0]` among the retained entries.
    pub offset: u64,
    /// At most [`FIND_SKIPPED_PAGE_MAX`] entries from `offset`.
    pub entries: Vec<FindSkippedEntry>,
}

/// The versioned find extension-group table ([`Query::FindExtensionGroups`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindExtensionGroupTable {
    /// Version of the table's schema.
    pub schema_version: u32,
    /// Every group, in display order.
    pub groups: Vec<FindExtensionGroup>,
}

/// One named extension group: `find.start` `extension_groups` names it by
/// `id`; a file belongs to it when its name ends in `.` plus one of
/// `extensions`, compared ASCII case-insensitively, with at least one
/// character before that dot. Folders never belong to a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindExtensionGroup {
    /// Stable id (`[a-z0-9_-]`, at most [`FIND_EXTENSION_GROUP_ID_MAX_BYTES`]).
    pub id: String,
    /// Display label.
    pub label: String,
    /// Lowercase extensions without the leading dot (`jpg`, `tar.gz`).
    pub extensions: Vec<String>,
}

/// The "common project exclusions" preset: folder basenames a frontend fills
/// into `exclude_folders`, visibly and only when the user chooses it. Find
/// never excludes anything by default.
pub const FIND_COMMON_PROJECT_EXCLUDED_FOLDERS: [&str; 3] = [".git", "node_modules", "target"];

/// How far a find got in one submitted root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindRootStatus {
    /// Where this root stands.
    pub state: FindRootState,
    /// How this root was searched.
    #[serde(default)]
    pub source: FindSource,
    /// Why the walk was used or the index search has partial coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<FindIndexFallbackReason>,
    /// Whether the requested Git ignore criterion could be applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_ignore: Option<FindGitIgnoreCoverage>,
    /// Why searching the root failed, or why an index query stopped partway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ApiError>,
    /// For a `duplicate` root: the index of the earlier, identical root that
    /// is searched instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<u32>,
}

/// How the Git ignore criterion applied to a submitted Find root.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindGitIgnoreCoverage {
    /// Git ignore rules applied.
    Applied,
    /// This local folder is outside a Git worktree.
    OutsideWorktree,
    /// This provider has no local worktree path.
    NonLocal,
    /// Git could not evaluate ignore rules for some or all of this root.
    Unavailable,
}

/// State of one submitted root ([`FindRootStatus`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindRootState {
    /// Not searched yet — roots are searched one after another, in order. A
    /// root still `pending` after the search settled was never searched.
    Pending,
    /// Being searched.
    Searching,
    /// The chosen source finished searching this root.
    Complete,
    /// Some folders could not be listed, or the index search was cut short.
    Partial,
    /// The root itself could not be listed (`failure` says why); the other
    /// roots are searched regardless.
    Failed,
    /// The same folder as an earlier root; searched once, as that root.
    Duplicate,
    /// The search was stopped (or died) while this root was being searched.
    Stopped,
}

/// How a find session ended — authoritative, set by core when the search
/// settles, never inferred by a frontend.
///
/// Mapping onto the legacy window fields, which keep their meaning for old
/// consumers (`complete` = "a poller may stop"):
///
/// | outcome     | `complete` | `enumeration_phase` | cause |
/// | ----------- | ---------- | ------------------- | ----- |
/// | `running`   | false      | Streaming / Slow    | — |
/// | `exhausted` | true       | Complete            | — |
/// | `complete_from_index` | true | Complete       | One or more roots used an index |
/// | `stopped`   | true       | Complete            | — (`find.stop`; results are partial) |
/// | `failed`    | true       | Failed              | `window.listing_error` / [`FindStatus::failure`] |
///
/// A stop therefore still reads Complete on the legacy fields, exactly as
/// before this field existed; only `outcome` tells it from exhaustion.
/// `complete: true` implies a terminal outcome. A peer that predates this
/// field reports `unknown` whatever `complete` says. The first way the search
/// settled wins (a `find.stop` after exhaustion stays `exhausted`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindOutcome {
    /// Not reported — an observation from a peer that predates this field.
    /// Treat as unknown, never as successful exhaustion.
    #[default]
    Unknown,
    /// The walk is still running.
    Running,
    /// `find.stop` halted the walk before it finished; the hits are partial.
    Stopped,
    /// The walk visited everything its criteria allow.
    Exhausted,
    /// Finished with results from an index for at least one root.
    CompleteFromIndex,
    /// The walk died (root unreadable, no progress within the hard deadline).
    Failed,
}

/// Longest text (in UTF-8 bytes) one [`FindQueryText`] carries. Longer
/// submitted text is cut at a character boundary and marked `truncated`.
pub const FIND_QUERY_TEXT_MAX_BYTES: usize = 4096;

/// One submitted free-text criterion, bounded to
/// [`FIND_QUERY_TEXT_MAX_BYTES`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindQueryText {
    /// The submitted text, or its longest prefix that fits the bound.
    pub text: String,
    /// True when `text` is a cut prefix of what was submitted — a frontend
    /// must not resubmit it as if it were the original criterion.
    pub truncated: bool,
}

impl FindQueryText {
    /// Bound `text` to [`FIND_QUERY_TEXT_MAX_BYTES`] at a char boundary.
    pub fn bounded(text: &str) -> Self {
        if text.len() <= FIND_QUERY_TEXT_MAX_BYTES {
            return Self {
                text: text.to_owned(),
                truncated: false,
            };
        }
        let mut cut = FIND_QUERY_TEXT_MAX_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        Self {
            text: text[..cut].to_owned(),
            truncated: true,
        }
    }
}

/// Entry-kind restriction a find was submitted with (same wire strings as
/// `find.start`'s `target` argument).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FindQueryTarget {
    /// Files and directories.
    #[default]
    All,
    /// Non-directories only.
    Files,
    /// Directories only.
    Dirs,
}

/// Most folders one find searches (`find.start` `roots`).
pub const FIND_MAX_ROOTS: usize = 16;
/// Longest root path (UTF-8 bytes) `find.start` accepts in `roots` — the
/// same bound as [`FIND_QUERY_TEXT_MAX_BYTES`], so a submitted root is never
/// cut in the summary.
pub const FIND_ROOT_PATH_MAX_BYTES: usize = FIND_QUERY_TEXT_MAX_BYTES;
/// Most patterns in each of `exclude_files` / `exclude_folders`.
pub const FIND_MAX_EXCLUDE_PATTERNS: usize = 64;
/// Longest single exclusion pattern (UTF-8 bytes) — one basename.
pub const FIND_EXCLUDE_PATTERN_MAX_BYTES: usize = 255;
/// Most extension groups one find names.
pub const FIND_MAX_EXTENSION_GROUPS: usize = 32;
/// Longest extension-group id (bytes; ids are `[a-z0-9_-]`).
pub const FIND_EXTENSION_GROUP_ID_MAX_BYTES: usize = 64;
/// Longest time-zone name in a calendar date range (bytes).
pub const FIND_TIMEZONE_MAX_BYTES: usize = 64;
/// Largest age amount in a relative date criterion (any unit).
pub const FIND_AGE_MAX_AMOUNT: u32 = 100_000;

/// Where a find looks. Pane-relative scopes are resolved to concrete folders
/// once, when `find.start` is submitted; the summary's `roots` are what they
/// resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindScope {
    /// The active pane's folder (today's default).
    #[default]
    CurrentPane,
    /// The folders of both panes' active tabs.
    BothPanes,
    /// The folders selected in the active pane.
    SelectedFolders,
    /// The folders listed in `roots` (or the legacy `root`).
    Custom,
}

/// How the `;`-separated name pattern parts match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindNameMode {
    /// Today's behavior: a part is a substring, or — when it contains `*` /
    /// `?` — a wildcard over the whole name.
    #[default]
    Text,
    /// Every part is a wildcard over the whole name, with or without `*`/`?`
    /// (`*` any run, `?` exactly one character — a Unicode scalar value of
    /// the compared text, never a byte).
    Wildcard,
    /// Every part must equal the whole name; `*` and `?` are literal.
    Exact,
    /// Every part is a regular expression (the legacy `regex: true`), in the
    /// Rust `regex` crate's syntax, matched anywhere unless anchored.
    ///
    /// Case-insensitively, `text` / `wildcard` / `exact` compare Unicode
    /// lowercase mappings (`ẞ` = `ß`, never `ss`; no locale rules, and `İ`
    /// lowercases to two characters), while `regex` uses Unicode simple case
    /// folding.
    Regex,
}

/// What the name pattern is matched against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindNameTarget {
    /// The entry's own name (today's behavior).
    #[default]
    Name,
    /// The entry's path relative to the root it was found under (the
    /// deepest submitted root containing it): names joined by `/` on every
    /// platform, e.g. `src/main.rs`; a root's own entries are just their
    /// name. `*` and `?` match `/` like any other character.
    RelativePath,
}

/// How the content text matches a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindContentMode {
    /// The file contains the text (today's behavior).
    #[default]
    Contains,
    /// The file was read completely, is valid UTF-8 text, and does not
    /// contain the text (the literal text under the same case and
    /// whole-word rules as `contains`; a regex is never negated). A file
    /// that could not be read to its end — open/read error, invalid UTF-8,
    /// binary, longer than [`FIND_CONTENT_SCAN_LIMIT_BYTES`] — is skipped
    /// and counted in [`FindCoverage`], never a hit.
    NotContains,
    /// The file contains a match of the text as a regular expression
    /// (`regex` crate syntax), tested line by line: a match never spans a
    /// `\n` (a `\r` before it is not part of the line) and `^`/`$` anchor at
    /// each line. A line longer than 1 MiB is tested in 1 MiB pieces, so a
    /// match across a piece edge is not found. Case-insensitive matching
    /// uses Unicode simple case folding (`contains` folds ASCII only); whole
    /// word requires ASCII word boundaries (`[A-Za-z0-9_]`) at both ends of
    /// the match. Binary files are skipped as for `contains`.
    Regex,
}

/// Whether hidden entries take part in a find.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindHidden {
    /// Hidden entries are searched like any other (today's behavior).
    #[default]
    Include,
    /// Hidden entries (and hidden folders' contents) are skipped.
    Exclude,
}

/// Unit of a relative age in [`FindModified`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindAgeUnit {
    /// Hours.
    Hours,
    /// Days (the legacy `modified_within_days` unit).
    Days,
    /// Weeks.
    Weeks,
    /// Calendar months.
    Months,
    /// Calendar years.
    Years,
}

/// A modified-date criterion. Relative ages are resolved once at submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FindModified {
    /// Modified within the last `amount` `unit`s (the legacy
    /// `modified_within_days: n` is `within n days`): at or after the
    /// cut-off. Hours, days and weeks are fixed lengths (a day is 86 400 s);
    /// months and years step the UTC calendar date back, clamping to the
    /// month's last day.
    Within {
        /// 1 ..= [`FIND_AGE_MAX_AMOUNT`].
        amount: u32,
        /// Unit of `amount`.
        unit: FindAgeUnit,
    },
    /// Modified longer ago than `amount` `unit`s: strictly before the
    /// cut-off (same units as `within`).
    OlderThan {
        /// 1 ..= [`FIND_AGE_MAX_AMOUNT`].
        amount: u32,
        /// Unit of `amount`.
        unit: FindAgeUnit,
    },
    /// Modified on a calendar day from `from` through `to` inclusive
    /// (`YYYY-MM-DD`, at least one of them), with day boundaries taken in
    /// `timezone` — the last day ends at that zone's next-day boundary.
    /// Days are local days (23 or 25 hours across a DST change); a day
    /// starts at its first local 00:00, or at the transition when one skips
    /// midnight.
    Range {
        /// First included day, `YYYY-MM-DD`. Omitted → no lower bound.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// Last included day, `YYYY-MM-DD`. Omitted → no upper bound.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        /// `local` — this machine's time zone — or that zone's identifier
        /// (what a submitted query records, e.g. `Europe/Ljubljana` on Unix,
        /// `Central Europe Standard Time` on Windows), at most
        /// [`FIND_TIMEZONE_MAX_BYTES`]. Any other zone is refused
        /// (`InvalidFindCriteria { field: "modified.timezone" }`).
        timezone: String,
    },
}

/// One folder a find searches, as `find.start` takes it: the path plus, for a
/// remote folder, the remote identity it was captured with — the same pair a
/// [`PaneRoute::File`] carries, so a root read back from
/// [`FindQueryInfo::roots`] reopens the same place. A `remote` that no longer
/// matches what `path` names is refused, never searched as if it did.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindRoot {
    /// Folder path (display form, as tab routes carry it), at most
    /// [`FIND_ROOT_PATH_MAX_BYTES`], absolute, without `.` / `..` segments.
    pub path: String,
    /// Remote identity of the folder, when it is remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteRouteIdentity>,
}

/// A submitted root as core resolved it (see [`FindRoot`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindQueryRoot {
    /// Folder path (display form).
    pub path: FindQueryText,
    /// Remote identity of the folder, when it is remote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteRouteIdentity>,
    /// How this root was searched.
    #[serde(default)]
    pub source: FindSource,
    /// Why the walk was used or the index search has partial coverage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<FindIndexFallbackReason>,
}

/// What is wrong with one `find.start` criterion — the `problem` of
/// [`ApiErrorKind::InvalidFindCriteria`], whose `field` names the argument
/// (`name_mode`, `roots[2].path`, `modified.timezone`, …).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FindCriteriaProblem {
    /// Git integration is disabled in Quickthorn's settings.
    GitDisabled,
    /// Quickthorn cannot find an installed Git executable.
    GitNotInstalled,
    /// The value is malformed (bad date, empty pattern, path separator in a
    /// basename pattern, remote identity that does not match the path, …).
    InvalidValue,
    /// The value does not compile as a regular expression.
    InvalidRegex,
    /// A required value is absent (e.g. `scope: custom` without `roots`, a
    /// content option without content text).
    Missing,
    /// The list holds more than `max` entries.
    TooMany {
        /// Largest accepted entry count.
        max: u32,
    },
    /// The value is longer than `max_bytes` UTF-8 bytes.
    TooLong {
        /// Largest accepted length in bytes.
        max_bytes: u32,
    },
    /// The value disagrees with the argument named by `with` (usually a
    /// legacy flag such as `regex` or `match_case`).
    Contradicts {
        /// The other argument.
        with: String,
    },
}

/// Bounded summary of the criteria a find session was started with, as core
/// resolved them at `find.start` (an omitted root is the pane path the walk
/// used; empty content is no content criterion). Field names match
/// `find.start`'s arguments so a frontend can reopen the search from it.
///
/// Bounded: every free text is a [`FindQueryText`] (at most
/// [`FIND_QUERY_TEXT_MAX_BYTES`] each); `roots` holds at most
/// [`FIND_MAX_ROOTS`]; each exclusion list at most
/// [`FIND_MAX_EXCLUDE_PATTERNS`] patterns of at most
/// [`FIND_EXCLUDE_PATTERN_MAX_BYTES`]; `extension_groups` at most
/// [`FIND_MAX_EXTENSION_GROUPS`] ids of at most
/// [`FIND_EXTENSION_GROUP_ID_MAX_BYTES`]; a date range's zone at most
/// [`FIND_TIMEZONE_MAX_BYTES`]. Everything else is fixed-size.
///
/// The legacy fields (`root`, `match_case`, `regex`, `whole_words`,
/// `modified_within_days`) keep being reported for older readers: `root` is
/// the first resolved root, `match_case` the name case flag, `regex` whether
/// the name mode is regex, `whole_words` the content whole-word flag, and
/// `modified_within_days` the day count of a `within … days` age. The fields
/// after them are the full typed model; every one is defaulted, so a summary
/// from an older core reads as today's defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindQueryInfo {
    /// Whether Find skipped entries ignored by Git in local worktrees.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_git_ignored: bool,
    /// Walk root as a display path.
    pub root: FindQueryText,
    /// Name pattern as typed (`;`-separated alternatives, or regexes).
    pub name: FindQueryText,
    /// Content text, when the search had a content criterion.
    pub content: Option<FindQueryText>,
    /// Case-sensitive name and content matching.
    pub match_case: bool,
    /// Name pattern parts are regular expressions.
    pub regex: bool,
    /// Content matches must be whole words.
    pub whole_words: bool,
    /// Entry-kind restriction.
    pub target: FindQueryTarget,
    /// Search method resolved at submission.
    #[serde(default)]
    pub index: FindIndexMode,
    /// Minimum entry size in bytes.
    pub size_min: Option<u64>,
    /// Maximum entry size in bytes.
    pub size_max: Option<u64>,
    /// "Modified within the last N days", as submitted (relative, not the
    /// absolute cut-off core derived from it at start).
    pub modified_within_days: Option<u32>,
    /// Walk depth cap (`0` = root entries only).
    pub max_depth: Option<u32>,
    /// Scope as submitted (pane scopes are already resolved into `roots`).
    #[serde(default)]
    pub scope: FindScope,
    /// Every folder searched, resolved at submission — resubmit these as
    /// `roots` with `scope: custom` to reopen exactly the same places.
    #[serde(default)]
    pub roots: Vec<FindQueryRoot>,
    /// How name pattern parts match.
    #[serde(default)]
    pub name_mode: FindNameMode,
    /// What the name pattern is matched against.
    #[serde(default)]
    pub name_target: FindNameTarget,
    /// Case-sensitive name matching.
    #[serde(default)]
    pub name_match_case: bool,
    /// How the content text matches.
    #[serde(default)]
    pub content_mode: FindContentMode,
    /// Case-sensitive content matching.
    #[serde(default)]
    pub content_match_case: bool,
    /// Content matches must be whole words.
    #[serde(default)]
    pub content_whole_word: bool,
    /// Extension groups a file must belong to (any of them).
    #[serde(default)]
    pub extension_groups: Vec<String>,
    /// Modified-date criterion, as submitted.
    #[serde(default)]
    pub modified: Option<FindModified>,
    /// Hidden-entry handling.
    #[serde(default)]
    pub hidden: FindHidden,
    /// File basename patterns that are never hits.
    #[serde(default)]
    pub exclude_files: Vec<String>,
    /// Folder basename patterns that are neither hits nor searched.
    #[serde(default)]
    pub exclude_folders: Vec<String>,
    /// Whether Find also searches inside allowlisted archives.
    #[serde(default)]
    pub search_archives: bool,
    /// Maximum archive nesting depth (`1` = top-level archives, `2` = default).
    #[serde(default = "default_find_archive_depth")]
    pub max_archive_depth: u8,
}

/// Time spent searching, independent of how often the UI polls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindProgress {
    pub elapsed_ms: u64,
    /// Absent for searches that do not inspect file contents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<FindContentProgress>,
}

/// Content work after metadata filtering, including archive members.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindContentProgress {
    /// Checks that reached a verdict, including skips but excluding cancellation.
    pub processed: u64,
    /// Candidates found so far. Can grow until discovery finishes.
    pub discovered: u64,
    /// All participating folders have finished listing.
    pub discovery_complete: bool,
}

/// Wire answer for [`Query::FindStatus`]: the active find session's status
/// and counts without any hit row — what a hidden dialog's background-search
/// control polls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindStatus {
    /// Older providers can omit progress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<FindProgress>,
    /// This session's identity — the same value as
    /// [`FindResult::window`]'s `source_id`, new for every `find.start`.
    /// Name it in [`Query::FindStatus`] to have a replaced session refused,
    /// and compare it against a [`FindResult`] to drop a stale window.
    pub session: u64,
    /// Hit-list generation (same as the session's window `generation`).
    pub generation: u64,
    /// Hit count so far.
    pub total: u64,
    /// Entries visited by the walk so far.
    pub scanned: u64,
    /// Same meaning as [`WindowResult::complete`]: a poller may stop.
    pub complete: bool,
    /// Same value a find window reports.
    pub enumeration_phase: EnumerationPhase,
    /// How the walk ended — see [`FindOutcome`].
    #[serde(default)]
    pub outcome: FindOutcome,
    /// Why the search failed — set only when `outcome` is `failed` (every
    /// searched root failed: the first root's cause; or the walk stopped
    /// advancing), the same for one root or several. A failed root beside
    /// good ones, or a folder that could not be listed below a root, leaves
    /// the search `exhausted` and this empty: those causes are per root in
    /// [`FindCoverage::roots`] and per entry in [`Query::FindSkipped`].
    #[serde(default)]
    pub failure: Option<ApiError>,
    /// Directory the walk is listing; `None` once settled.
    #[serde(default)]
    pub current_dir: Option<String>,
    /// Criteria the session was started with.
    #[serde(default)]
    pub query: Option<FindQueryInfo>,
    /// Per-root status (aligned with `query.roots`) — see [`FindCoverage`].
    #[serde(default)]
    pub coverage: FindCoverage,
}

/// Rows one [`Query::FindResults`] page returns when `len` is omitted.
pub const FIND_RESULTS_WINDOW_DEFAULT: u32 = 50;
/// Most rows one [`Query::FindResults`] page returns; a larger `len` is
/// clamped to this.
pub const FIND_RESULTS_WINDOW_MAX: u32 = 500;

/// Sort key of a find session's refined result view (`find.refine`).
/// Every key breaks ties by ascending hit id — discovery order — in both
/// directions, so equal keys never swap places between pages or refreshes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindResultSort {
    /// The order the walk found the hits in (the hit id). The default.
    #[default]
    Discovery,
    /// Basename, natural and case-insensitive (`file2` before `file10`).
    Name,
    /// Size in bytes.
    Size,
    /// Modified time; a hit without one sorts before every dated hit
    /// ascending (after them descending).
    Modified,
}

/// Single-line context from at most 192 source bytes around the first match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindMatchExcerpt {
    pub before: String,
    pub matched: String,
    pub after: String,
}

/// One hit of a [`FindResultsPage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindResultHit {
    /// Stable hit id within its session: the hit's discovery number (`0` for
    /// the first hit found). It never changes when the view is sorted,
    /// filtered or receives new hits, and it equals the hit's index in the
    /// legacy discovery-order window ([`Query::Find`]). Only meaningful
    /// together with [`FindResultsPage::session`].
    pub hit: u64,
    /// Full path (display string).
    pub path: String,
    /// Basename (display string).
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_hidden: bool,
    #[serde(default)]
    pub mtime: Option<i64>,
    /// One-based line and scalar column of the first positive content match.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_column: Option<u64>,
    /// Positive content matches only. No extra reads are made for this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_excerpt: Option<Box<FindMatchExcerpt>>,
}

/// The find session's result cursor ([`FindResultsPage::cursor`]): held by
/// hit id, so sorting, filtering and incoming hits move its position, never
/// its hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindResultCursor {
    /// The hit the cursor is on.
    pub hit: u64,
    /// Its index in the refined view; `None` while the filter hides it.
    #[serde(default)]
    pub position: Option<u64>,
}

/// Answer of [`Query::FindResults`]: one bounded page of the active find
/// session's refined view — the complete collected hit set filtered and
/// sorted in core (`find.refine`), never one window of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindResultsPage {
    /// The session these hits belong to (same as [`FindStatus::session`]).
    pub session: u64,
    /// Identity of the view this page was cut from. It changes whenever
    /// `find.refine` runs and whenever the view absorbs newly found hits;
    /// name it in [`Query::FindResults`] `view` to page a stable snapshot.
    pub view_generation: u64,
    /// The active name/path filter (empty = every collected hit).
    pub filter: String,
    pub sort: FindResultSort,
    pub descending: bool,
    /// Hits collected by the search and absorbed by this view.
    pub collected: u64,
    /// Of those, hits the filter keeps — the length of the refined view.
    pub filtered: u64,
    /// Index of `hits[0]` in the refined view (clamped to `filtered`).
    pub offset: u64,
    /// At most [`FIND_RESULTS_WINDOW_MAX`] hits.
    pub hits: Vec<FindResultHit>,
    /// The result cursor; `None` until one is set (`find.set_cursor`,
    /// `find.jump`, a fed pane's cursor).
    #[serde(default)]
    pub cursor: Option<FindResultCursor>,
    /// `true` once the walk has settled and this view has absorbed every
    /// hit it found — a snapshot page never claims completion early.
    pub complete: bool,
    /// How the walk ended so far — see [`FindOutcome`].
    #[serde(default)]
    pub outcome: FindOutcome,
}

/// Most leading bytes of a hit's file one [`Query::FindPreview`] reads and
/// scans for the search's first content match (after a UTF-8 BOM).
pub const FIND_PREVIEW_SCAN_MAX_BYTES: u64 = 256 * 1024;
/// Lines of context a [`Query::FindPreview`] shows on each side of the first
/// matching line (fewer at the file's edges or the scan bound).
pub const FIND_PREVIEW_CONTEXT_LINES: u32 = 3;
/// Lines a [`Query::FindPreview`] shows from the top of the file when there
/// is no matching line to centre on.
pub const FIND_PREVIEW_LEADING_LINES: u32 = 2 * FIND_PREVIEW_CONTEXT_LINES + 1;
/// Longest text one [`FindPreviewLine`] carries, in UTF-8 bytes; a longer
/// line is clipped around its first match (or from its start).
pub const FIND_PREVIEW_LINE_MAX_BYTES: u32 = 512;
/// Most match spans one [`FindPreviewLine`] carries.
pub const FIND_PREVIEW_LINE_SPANS_MAX: u32 = 16;

/// Answer of [`Query::FindPreview`]: bounded text context for one hit,
/// read lazily when asked. It names the session and hit it was cut for, so
/// a caller can drop an answer that arrives after its cursor moved on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindPreview {
    /// The session the hit belongs to ([`FindResultsPage::session`]).
    pub session: u64,
    /// The hit's stable id ([`FindResultHit::hit`]).
    pub hit: u64,
    /// The hit's full path (display string).
    pub path: String,
    /// The file's size or modified time now differ from what the search
    /// saw: the content below is the file as it is now, which may no longer
    /// be what matched. `false` for a folder (not compared).
    pub changed: bool,
    pub content: FindPreviewContent,
}

/// What a [`FindPreview`] could show for its hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FindPreviewContent {
    /// Text lines around the first content match — or from the top of the
    /// file when the search had no positive content criterion, or no match
    /// lies within the scan bound.
    Text {
        /// At most [`FIND_PREVIEW_LEADING_LINES`] consecutive lines.
        lines: Vec<FindPreviewLine>,
        /// Zero-based line of the first line the search's content criterion
        /// matches within the scanned bytes; `None` when there is none (or
        /// nothing was searched for).
        #[serde(default)]
        match_line: Option<u64>,
        /// The search had a positive content criterion (`contains` /
        /// `regex`), matched here with the search's own rules. A
        /// `not_contains` or name-only search has no match to locate.
        content_searched: bool,
        /// Bytes of the file this preview scanned (at most
        /// [`FIND_PREVIEW_SCAN_MAX_BYTES`]).
        scanned_bytes: u64,
        /// The scan reached the end of the file.
        scan_complete: bool,
    },
    /// Not previewable as text; the hit is still openable.
    Unsupported { reason: FindPreviewUnsupported },
    /// The file could not be read now (removed, locked, permission, …).
    Unreadable { failure: ApiError },
}

/// Why a hit has no text preview ([`FindPreviewContent::Unsupported`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindPreviewUnsupported {
    /// The hit is a folder.
    Folder,
    /// Binary content (the viewer's hex mode, or a NUL byte where find's
    /// binary probe looks).
    Binary,
    /// An image the viewer shows as a picture, not text.
    Image,
    /// A document format (PDF, office, e-book) whose text is not plain.
    Document,
}

/// One line of a [`FindPreviewContent::Text`] preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindPreviewLine {
    /// Zero-based line number in the file.
    pub line: u64,
    /// Byte offset in the file of `text`'s first byte.
    pub byte_offset: u64,
    /// The line (without its line break), at most
    /// [`FIND_PREVIEW_LINE_MAX_BYTES`]; invalid UTF-8 is shown lossily.
    pub text: String,
    /// Bytes of the line precede `text`.
    pub clipped_start: bool,
    /// Bytes of the line follow `text`.
    pub clipped_end: bool,
    /// Where the search's content criterion matches inside `text` (UTF-8
    /// byte offsets into `text`; at most [`FIND_PREVIEW_LINE_SPANS_MAX`]).
    #[serde(default)]
    pub matches: Vec<FindPreviewSpan>,
}

/// One match inside a [`FindPreviewLine`]: `text[start..end]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindPreviewSpan {
    pub start: u64,
    pub end: u64,
}

/// Most saved searches one store holds (`find.saved.save`).
pub const SAVED_SEARCHES_MAX: usize = 100;
/// Longest saved-search name, in UTF-8 bytes, after trimming.
pub const SAVED_SEARCH_NAME_MAX_BYTES: usize = 120;

/// Complete find criteria in their canonical form — what a saved search
/// holds and what loading one returns as the draft.
///
/// Every criterion is explicit (no legacy argument, nothing left to a
/// default), and the field names are `find.start`'s own: the object is a
/// `find.start` argument object as it stands, so a frontend submits a loaded
/// draft verbatim. `roots` is present only for `scope: custom`. Content
/// options are reset (`contains`, both flags `false`) when there is no
/// `content`, since they mean nothing without it. A pane scope
/// (`current_pane`, `both_panes`, `selected_folders`) resolves to folders
/// when the draft is submitted, never when it is saved or loaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindCriteriaDraft {
    /// Whether to skip entries ignored by Git in local worktrees.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_git_ignored: bool,
    /// Where to search.
    pub scope: FindScope,
    /// `custom` folders (path + remote identity; never a credential).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roots: Vec<FindRoot>,
    /// Name pattern text.
    pub name: String,
    /// How name parts match.
    pub name_mode: FindNameMode,
    /// What the name pattern matches.
    pub name_target: FindNameTarget,
    /// Case-sensitive name matching.
    pub name_match_case: bool,
    /// Content text; `None` = no content criterion.
    #[serde(default)]
    pub content: Option<String>,
    /// How the content text matches.
    pub content_mode: FindContentMode,
    /// Case-sensitive content matching.
    pub content_match_case: bool,
    /// Whole-word content matching.
    pub content_whole_word: bool,
    /// Entry kind.
    pub target: FindQueryTarget,
    /// Search method override. Omitted uses the setting at submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<FindIndexMode>,
    /// Extension group ids.
    #[serde(default)]
    pub extension_groups: Vec<String>,
    /// Inclusive minimum size in bytes.
    #[serde(default)]
    pub size_min: Option<u64>,
    /// Inclusive maximum size in bytes.
    #[serde(default)]
    pub size_max: Option<u64>,
    /// Modified-date criterion (a relative age stays relative).
    #[serde(default)]
    pub modified: Option<FindModified>,
    /// Hidden-entry handling.
    pub hidden: FindHidden,
    /// Walk depth cap (`0` = root entries only, `None` = unlimited).
    #[serde(default)]
    pub max_depth: Option<u32>,
    /// File basename exclusion patterns.
    #[serde(default)]
    pub exclude_files: Vec<String>,
    /// Folder basename exclusion patterns.
    #[serde(default)]
    pub exclude_folders: Vec<String>,
    /// Whether Find also searches inside allowlisted archives.
    #[serde(default)]
    pub search_archives: bool,
    /// Maximum archive nesting depth (`1` = top-level archives, `2` = default).
    #[serde(default = "default_find_archive_depth")]
    pub max_archive_depth: u8,
}

/// One saved search as [`Query::SavedSearches`] lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavedSearchInfo {
    /// The name, as saved (trimmed; at most [`SAVED_SEARCH_NAME_MAX_BYTES`]).
    pub name: String,
    /// Where the saved criteria search.
    pub scope: FindScope,
    /// The complete criteria, so a list (the Saved page) can summarize every
    /// entry from this one answer instead of loading each with
    /// [`Query::SavedSearch`]. Additive: absent from an older core's answer
    /// and treated as "load it to see" by a client that needs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub criteria: Option<FindCriteriaDraft>,
}

/// Whether a saved `custom` root can be searched as it was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SavedSearchRootState {
    /// Local, or remote with its saved identity currently connected.
    Available,
    /// Remote, and no connected location has the saved identity at that
    /// path any more: `find.start` would refuse this root
    /// (`InvalidFindCriteria { field: "roots[i].remote" }`) until the
    /// location is connected again. The saved identity is returned as it
    /// was saved — core never substitutes another location or path.
    Unavailable,
}

/// A loaded saved search ([`Query::SavedSearch`]) — the draft, nothing
/// started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavedSearchDraft {
    /// The name, as saved.
    pub name: String,
    /// The complete criteria, ready to submit to `find.start`.
    pub criteria: FindCriteriaDraft,
    /// One state per `criteria.roots` entry, in order (empty for a pane
    /// scope).
    pub roots: Vec<SavedSearchRootState>,
}

/// Why a saved-search name was refused
/// ([`ApiErrorKind::SavedSearchNameInvalid`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedSearchNameProblem {
    /// Nothing but whitespace.
    Empty,
    /// Longer than `max_bytes` UTF-8 bytes after trimming.
    TooLong {
        /// Largest accepted length in bytes.
        max_bytes: u32,
    },
    /// Contains a control character (tab, line break, …).
    ControlCharacter,
}

/// Most entries the recent-searches history keeps; recording one more drops
/// the oldest.
pub const RECENT_SEARCHES_MAX: usize = 10;

/// The recent-searches history — answers [`Query::RecentSearches`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentSearchList {
    /// Whether successful `find.start` submissions are being recorded
    /// (`[find] record_recent_searches`; off by default).
    pub recording: bool,
    /// At most [`RECENT_SEARCHES_MAX`] criteria in canonical form, newest
    /// first, each as it was submitted: a pane scope is kept as the scope,
    /// and `custom` roots carry the remote identity they resolved to
    /// (never a credential). Resubmitting identical criteria moves that
    /// entry to the front rather than adding a second one.
    pub entries: Vec<FindCriteriaDraft>,
    /// Why the most recent recording in this workspace failed (a history
    /// write that failed, or a history file this build cannot read or
    /// write); `None` once a later recording or a clear succeeds. A failed
    /// recording never fails or undoes the search it followed, and leaves
    /// the history as it was.
    pub record_error: Option<String>,
}

/// One recent entry loaded as a draft ([`Query::RecentSearch`]) — nothing
/// started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RecentSearchDraft {
    /// Position in the history (`0` = newest) when it was loaded.
    pub index: u32,
    /// The complete criteria, ready to submit to `find.start` (a pane scope
    /// resolves against the panes as they are at that submission).
    pub criteria: FindCriteriaDraft,
    /// One state per `criteria.roots` entry, in order (empty for a pane
    /// scope) — see [`SavedSearchRootState`].
    pub roots: Vec<SavedSearchRootState>,
}

/// Wire answer for [`Query::QuickViewFolder`]: totals beneath one folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuickViewFolderSummary {
    /// Absolute path of the summarized folder.
    pub path: VPathRepr,
    /// Files (non-directories) beneath the folder, recursively.
    pub files: u64,
    /// Subfolders beneath the folder, recursively.
    pub folders: u64,
    /// Sum of the files' sizes in bytes.
    pub total_bytes: u64,
    /// Whether the totals are final.
    pub state: FolderSummaryState,
}

/// Progress of a [`QuickViewFolderSummary`] walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FolderSummaryState {
    /// Still walking; totals so far.
    Counting,
    /// Final totals.
    Complete,
    /// The walk stopped at its entry cap; totals are a lower bound.
    Truncated,
    /// The folder itself could not be listed.
    Failed,
}

/// Wire answer for [`Query::View`] / [`Query::QuickView`].
///
/// Mirrors core's viewer session metadata + a mode-tagged window; DTOs live
/// here (serde + schema) rather than on quickthorn-core viewer types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewResult {
    /// Absolute path of the open file.
    pub path: VPathRepr,
    /// Resolved display mode (never Auto).
    pub mode: ResolvedViewerMode,
    /// Text encoding when known (text mode); `None` for hex/image.
    pub encoding: Option<DetectedEncoding>,
    /// File size in bytes from VFS metadata at open.
    pub file_size: u64,
    /// Bounded state for the active literal search, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<ViewSearchState>,
    /// Latest search landing or explicit goto-line target, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<ViewNavigationState>,
    /// Mode-tagged bounded payload for the requested window.
    pub payload: ViewPayload,
    /// Stable system-document kind detected from a curated extension list at
    /// open (`pdf`, `word`, `excel`, `powerpoint`, `opendocument`, `epub`),
    /// or `None` outside that list. Detection never changes `mode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_kind: Option<String>,
    /// Core-advertised rich preview kind when `Query::ViewerDocumentPreview`
    /// is available for this file (`markdown`, `pdf`, `key-value`, or
    /// `formatted-text`), or `None` when the file uses raw text/hex/table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rich_preview: Option<ViewerDocumentKind>,
}

/// Viewer session addressed by search and line-navigation commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewTarget {
    /// The full-screen F3 viewer.
    #[default]
    View,
    /// The Ctrl+Q quick-view pane.
    QuickView,
}

/// Arguments for `view.search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSearchArgs {
    #[serde(default)]
    pub target: ViewTarget,
    pub needle: String,
    #[serde(default, alias = "case_sensitive")]
    pub match_case: bool,
    /// Interpret the needle as a regular expression.
    #[serde(default)]
    pub regex: bool,
    /// Optional zero-based line from which the initial search starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_line: Option<u64>,
}

/// Target-only arguments for `view.search_clear`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct ViewTargetArgs {
    #[serde(default)]
    pub target: ViewTarget,
}

impl<'de> Deserialize<'de> for ViewTargetArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            target: ViewTarget,
        }
        Ok(Option::<Raw>::deserialize(deserializer)?
            .map_or_else(Self::default, |raw| Self { target: raw.target }))
    }
}

/// Arguments for `view.search_next` / `view.search_previous`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct ViewSearchNavigateArgs {
    #[serde(default)]
    pub target: ViewTarget,
    /// Cross the file boundary once when no match exists in the requested
    /// direction. Omitted and bare command args preserve the unwrapped default.
    #[serde(default)]
    pub wrap: bool,
}

impl<'de> Deserialize<'de> for ViewSearchNavigateArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            target: ViewTarget,
            #[serde(default)]
            wrap: bool,
        }
        Ok(
            Option::<Raw>::deserialize(deserializer)?.map_or_else(Self::default, |raw| Self {
                target: raw.target,
                wrap: raw.wrap,
            }),
        )
    }
}

/// Arguments for `view.goto_line`; `line` is one-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewGotoLineArgs {
    #[serde(default)]
    pub target: ViewTarget,
    pub line: u64,
}

/// Pattern and comparison mode retained by one viewer search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSearchCriteria {
    pub needle: String,
    pub match_case: bool,
    #[serde(default)]
    pub regex: bool,
}

/// Direction used to choose the active viewer match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewSearchDirection {
    Forward,
    Backward,
}

/// Current phase of the bounded background search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewSearchPhase {
    Searching,
    Found,
    NotFound,
    Failed,
}

/// One retained active match. Offsets and columns count UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSearchMatch {
    pub byte_start: u64,
    pub byte_end: u64,
    pub line: u64,
    pub byte_column: u64,
}

/// Bounded state for one viewer-search generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSearchState {
    pub generation: u64,
    pub criteria: ViewSearchCriteria,
    pub direction: ViewSearchDirection,
    pub phase: ViewSearchPhase,
    pub bytes_scanned: u64,
    pub total_bytes: u64,
    pub wrapped: bool,
    /// At most one active match is retained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_match: Option<ViewSearchMatch>,
    /// A worker failure is typed like every other frontend-facing failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<ApiError>,
}

/// Latest viewer scroll target. `target_line` is zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewNavigationState {
    pub revision: u64,
    pub target_line: u64,
}

/// Resolved viewer mode on the wire — Auto is never present (detection has
/// already picked Text / Hex / Image).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ResolvedViewerMode {
    Text,
    Hex,
    Image,
}

/// Encoding reported for text viewer windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DetectedEncoding {
    Utf8,
    Utf8Lossy,
}

/// Mode-tagged window payload inside [`ViewResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ViewPayload {
    Text(ViewTextWindow),
    Hex(ViewHexWindow),
    Image(ViewImageInfo),
}

/// Bounded text window (wire mirror of core `TextWindow`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewTextWindow {
    pub lines: Vec<ViewTextLine>,
    /// Best-effort syntax spans over the concatenated window text.
    pub spans: Vec<ViewSyntaxSpan>,
    /// Matches only for lines present in this returned window.
    #[serde(default)]
    pub match_spans: Vec<ViewMatchSpan>,
    /// True when no further lines exist past this window.
    pub exhausted: bool,
    /// Lines the session has indexed so far — a scroll surface sizes itself
    /// over this prefix and grows as reads extend it; once `exhausted` is
    /// true this is the file's exact line count.
    #[serde(default)]
    pub indexed_lines: u64,
}

/// One match within a returned text line. Byte positions are local
/// to that line's decoded UTF-8 bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewMatchSpan {
    pub line_index: u64,
    pub byte_start: u64,
    pub byte_end: u64,
    pub active: bool,
}

/// One decoded text line in a [`ViewTextWindow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewTextLine {
    pub line_index: u64,
    pub byte_offset: u64,
    pub text: String,
}

/// Advisory syntax span over concatenated window text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSyntaxSpan {
    pub start: usize,
    pub end: usize,
    pub kind: ViewSyntaxKind,
}

/// Span kind (advisory; no theme).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewSyntaxKind {
    Keyword,
    Comment,
    String,
    /// Numeric literal (integer or simple decimal).
    Number,
    /// Config/object/attribute key or property name.
    Key,
    /// Type name, section header, markup tag, or diff hunk header.
    Type,
    /// Assignment/delimiter operator, diff marker, or log severity marker.
    Operator,
}

/// Bounded hex window (wire mirror of core `HexWindow`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewHexWindow {
    pub rows: Vec<ViewHexRow>,
}

/// One hex dump row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewHexRow {
    pub offset: u64,
    pub hex: String,
    pub ascii: String,
}

/// Image metadata (+ optional preview bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewImageInfo {
    pub format: ViewImageFormat,
    pub width: u32,
    pub height: u32,
    /// Present only when the file is within the viewer's preview size cap.
    pub preview: Option<Vec<u8>>,
}

/// Detected image container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
}

/// The outcome of resolving a chord sequence against a keymap — the wire
/// mirror of `quickthorn_core::keymap::Resolution`, answering [`Query::ResolveChord`].
///
/// Three outcomes, not `Option<Option<_>>` and not a two-way collapse of
/// `Pending` into `Unbound`: a frontend driving multi-key prefix chords
/// (`docs/ARCHITECTURE.md` §7's `Ctrl+K, Ctrl+S`-style bindings) needs to
/// tell "no such binding, give up" apart from "a real binding could still
/// complete with one more key" — collapsing the two would make multi-key
/// chords unusable over the wire even though the keymap layer itself
/// supports them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ChordResolution {
    /// The fed sequence resolved to this command.
    Command {
        id: String,
        #[serde(default)]
        args: serde_json::Value,
    },
    /// The fed sequence is a proper prefix of at least one longer binding;
    /// resolution is not yet complete.
    Pending,
    /// No binding, complete or pending, matches the fed sequence.
    Unbound,
}

/// Subscription events pushed from core to frontends.
///
/// Every variant is strictly invalidation-shaped: it carries only the address
/// of queryable state and, where needed, a monotonic generation. Listing
/// variants name a pane/tab; global state must not invent either. No event
/// carries data a consumer could not recover by re-issuing its matching query,
/// which is what keeps a missed event recoverable (ADR-0004) — see
/// `quickthorn_core::dispatch`'s event-recovery tests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Event {
    /// Re-query [`Query::EditSessions`]; carries no session data.
    EditSessionsChanged { generation: u64 },
    /// Re-query rules and bounded windows after a successful write.
    FileColorsChanged { revision: String },
    /// Re-query the view's bounded folder tree window.
    FolderTreeChanged {
        view: FolderTreeView,
        generation: u64,
    },
    /// Re-query the pane's project state; never carries project entries.
    ProjectPlacesChanged { pane: PaneSide, revision: String },
    /// The listing for `pane`'s `tab` is no longer valid and should be
    /// refreshed via `Query::ListWindow`.
    ListingInvalidated { pane: PaneSide, tab: TabId },
    /// `pane`'s `tab` reported a landed batch, a sort/filter change, or
    /// enumeration completion. Carries only `generation`/`total` — never a
    /// re-listing; consumers re-issue `Query::ListWindow` for that `tab` if
    /// they want fresh rows.
    ListingUpdated {
        pane: PaneSide,
        tab: TabId,
        generation: u64,
        total: u64,
    },
    /// A job changed. Carries identity and a monotonic counter and **nothing
    /// else** — no progress numbers, no item list, no error text.
    ///
    /// The same rule the listing events follow, for the same reason: a
    /// consumer that misses this must be able to catch up by asking. A
    /// progress figure carried only in an event would make the event stream
    /// load-bearing, and ADR-0004 requires that it never is.
    JobUpdated { job: JobId, generation: u64 },
    /// Run state or output changed. Re-query the run list or output window.
    /// The generation increases for that run.
    CmdlineRunUpdated { run: CmdlineRunId, generation: u64 },
    /// The workspace's bounded LAN-discovery snapshot changed.
    ///
    /// Global invalidation: no pane, tab, candidates, errors, credentials,
    /// paths, or mount actions. A consumer recovers by issuing
    /// [`Query::DiscoveredLocations`].
    LocationsChanged { generation: u64 },
    /// One connection attempt advanced or settled, or the attempt registry
    /// otherwise changed.
    ///
    /// Global and invalidation-only, exactly like [`Self::LocationsChanged`]:
    /// it carries a monotonic registry generation and **nothing else** — no
    /// attempt id, no stage, no endpoint, no error text — so a consumer that
    /// missed it recovers by reading [`Query::ConnectionAttempts`] (or
    /// [`Query::ConnectionAttempt`] for the id it already holds) without the
    /// event stream ever becoming load-bearing (ADR-0004).
    ConnectionAttemptsChanged { generation: u64 },
    /// The workspace's recovery/restore state changed: an Unavailable tab
    /// appeared, was reclassified or reopened live, a provider retry
    /// attempt was stopped, or the startup auto-reconnect/restore report
    /// gained a newly settled entry (task 4.1, `workspace-network-recovery`).
    ///
    /// Global and invalidation-only, exactly like [`Self::LocationsChanged`]
    /// / [`Self::ConnectionAttemptsChanged`]: one monotonic generation and
    /// nothing else, so a consumer that missed it recovers by reading
    /// [`Query::RecoverySnapshot`] or [`Query::RestoreSnapshot`] — the event
    /// stream never becomes load-bearing (ADR-0004).
    RecoveryChanged { generation: u64 },
    /// Diff progress, completion, or a binary window changed. Re-query the
    /// current session and ignore events from a superseded session.
    DiffChanged { session: u64 },
    /// Re-query the directory scan for progress and results.
    SyncChanged { session: u64 },
    /// The workspace's retained space-usage scan changed state (progress,
    /// completion, staleness, cancellation, or clear).
    ///
    /// Global and invalidation-only: carries only a monotonic generation and
    /// no paths, sizes, or progress figures. Consumers recover by re-querying
    /// the visible [`Query::ListWindow`] windows (ADR-0004).
    SpaceUsageChanged { generation: u64 },
    /// Git decoration changed. Re-query this tab's listing window.
    GitMarkersChanged { tab: TabId, generation: u64 },
    /// Lazily read column cells or thumbnails landed for this tab.
    /// Re-query its listing window.
    EnrichmentChanged { tab: TabId, generation: u64 },
    /// Trash inventory or selection changed for a Trash tab. Re-query
    /// [`Query::TrashWindow`] for fresh rows.
    TrashUpdated {
        pane: PaneSide,
        tab: TabId,
        generation: u64,
    },
    /// A find session landed hits or settled. Invalidation-only: consumers
    /// recover status and bounded pages via [`Query::FindStatus`] /
    /// [`Query::FindResults`] (ADR-0004).
    FindUpdated { session: u64, generation: u64 },
}

/// Semantic colour role resolved by the active frontend theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileColorSlot {
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Muted,
}

/// The first enabled file colour rule that matched a content row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileColor {
    pub slot: FileColorSlot,
    pub rule_id: String,
}

/// One row in a directory listing window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Row {
    pub name: String,
    /// For a file: its on-disk byte size, as reported by the provider.
    ///
    /// For a DIRECTORY: whatever the provider reported (often `0`, or the
    /// filesystem's own inode/allocation size — never content bytes) until a
    /// recursive size has been explicitly computed via the
    /// `select.toggle_size` command, and the LAST COMPUTED value after that.
    /// [`Self::dir_size_computed`] says which of the two this is; a
    /// frontend must not render a directory's `size` as content bytes unless
    /// that flag is set. A computed value is not permanent: any later change
    /// that re-stats and re-inserts the entry (a watch `Created`/`Modified`
    /// touching it) reverts this field to the provider's raw size and clears
    /// [`Self::dir_size_computed`], with no signal beyond the ordinary
    /// generation bump `Query::ListWindow` callers already watch for.
    pub size: u64,
    pub is_dir: bool,
    /// Whether the entry itself is a symlink (not whether its target is a
    /// dir — a symlink-to-dir is `is_symlink: true`, `is_dir: false`).
    pub is_symlink: bool,
    /// Provider-native "hidden" convention (dotfile on Unix, `FILE_ATTRIBUTE_HIDDEN`
    /// on Windows — see `quickthorn_vfs::Metadata::is_hidden`).
    pub is_hidden: bool,
    /// Unix epoch seconds; `None` when the provider has no mtime.
    pub mtime: Option<i64>,
    /// One-based line and scalar column for a positive Find content hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_column: Option<u64>,
    /// Semantic colour assigned by the first matching rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_color: Option<FileColor>,
    /// Whether this entry is in the owning tab's selection set.
    ///
    /// The listing engine (`quickthorn_core::listing::ListingTable`) always emits
    /// `false` here — it has no notion of selection (see the
    /// `listing-engine` spec). The workspace/session layer decorates a
    /// tab's window with its real selection state before it crosses this
    /// boundary (`quickthorn_core::workspace::Tab::query_window`).
    pub selected: bool,
    /// Whether this entry is one of the rows Quickthorn's owned Cut offer is still
    /// waiting to move (`file-interchange`'s "Pending cut is visible without
    /// becoming selection state").
    ///
    /// **Not a second selection flag.** A row may be marked, pending-cut,
    /// both, or neither, and the two are decorated from different state: the
    /// mark from the tab's selection set, this from the one Cut offer the
    /// workspace owns (`quickthorn_core::Workspace::pending_cut_entries`). Staging
    /// a Cut never touches marks, and clearing a mark never ends a pending
    /// cut. A frontend must therefore give it its own appearance and its own
    /// accessible description rather than reusing the selected one.
    ///
    /// Emitted `false` by everything below the workspace — the listing engine
    /// (`quickthorn_core::listing::ListingTable`), the session
    /// (`quickthorn_core::session`) and the find engine all have no notion of an
    /// offer. `quickthorn_core::Workspace::query_list_window` is the one place that
    /// decorates it, and only on a tab showing its **own directory**: a
    /// find-results window carries hits from other directories, whose rows
    /// this offer's ids do not name.
    ///
    /// Ends when the job that consumed the offer proves it moved the source,
    /// when a new clipboard write replaces the offer, or when the frontend
    /// that owns the OS clipboard reports the offer lost
    /// (`file.clipboard_offer_lost`). A source that was not proven moved
    /// stays pending — see `quickthorn_core::workspace::reconcile`.
    #[serde(default)]
    pub pending_cut: bool,
    /// True only for the pinned parent entry the active view emits at view
    /// index 0. False for every enumerated entry. Consumers identify the
    /// parent entry by this flag, never by the name `".."`.
    #[serde(default)]
    pub is_parent: bool,
    /// True only for a DIRECTORY row whose [`Self::size`] is a recursive
    /// content total computed by `select.toggle_size` (ADR-0149). False for
    /// every file row (a file's `size` is always its byte size), for the
    /// parent entry, and for a directory whose size was never computed or
    /// whose computed total was reverted by a later re-stat. Absent from an
    /// older core it reads `false`: the directory's size is unknown.
    #[serde(default)]
    pub dir_size_computed: bool,
    /// True only for a DIRECTORY row whose recursive size is being computed by
    /// `select.toggle_size` right now and has no computed total to show yet.
    /// A frontend shows a busy mark in place of the size. Never `true`
    /// together with [`Self::dir_size_computed`]; `false` when absent.
    #[serde(default)]
    pub dir_size_pending: bool,
    /// Opaque object-identity token for THIS row, minted by the session that
    /// produced the window — the evidence an inline single-rename draft
    /// captures and hands back to [`Query::RenameTargetValidate`].
    ///
    /// Identity, never a name or a position: a freed listing slot is recycled
    /// by the next insert, and the object that lands in it can wear the same
    /// basename at the same index. Core mints the token (see
    /// `quickthorn_core::session::entry_token_for`); a frontend carries it verbatim.
    ///
    /// `None` from a bare [`quickthorn_api::WindowResult`] with no session context
    /// (the listing engine and find engine have no per-object identity of their
    /// own), and from test fixtures built by hand. A row without a token is
    /// never reattached to a draft on identity alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_token: Option<String>,
    /// Optional provider-scoped content identity (e.g. Git blob/tree object ID).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_identity: Option<String>,
    /// Explicit non-ordinary entry marker (e.g. Git submodule or Git LFS pointer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_kind: Option<RowEntryKind>,
}

/// Lifecycle of a tab's provider enumeration — wire mirror of core's
/// listing-deadline phase.
///
/// Queryable via [`WindowResult::enumeration_phase`] so a remote frontend
/// can show a spinner (Slow) or error (Failed) without in-process access to
/// `ListingSession` (ADR-0004). Prefer this over [`WindowResult::complete`]
/// alone: Failed also sets `complete = true`, so `complete` cannot distinguish
/// a successful empty directory from a provider failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum EnumerationPhase {
    /// Enumeration in progress; not yet past the no-progress slow threshold.
    Streaming,
    /// No progress past the session slow threshold — show a spinner.
    Slow,
    /// Provider stream exhausted successfully.
    Complete,
    /// Provider enumeration failed; no further rows will land.
    Failed,
    /// Still running without recent progress past the stall threshold.
    /// **Not** an error and **not** complete — carries no
    /// [`WindowResult::listing_error`]. This is the state in which a UI
    /// offers a Cancel control (see [`crate::Command::CancelListing`]).
    Stalled,
    /// The caller explicitly stopped enumeration via
    /// [`crate::Command::CancelListing`]. Terminal, but carries no
    /// [`WindowResult::listing_error`] — a cancel is a caller decision, not
    /// a failure. Rows that had already landed are retained.
    Cancelled,
}

/// Overall run state of a workspace's retained space-usage scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UsageRunState {
    /// Background workers are still scanning or rescanning.
    Running,
    /// Walk finished without cancellation.
    Finished,
    /// Scan was cancelled before finishing every branch.
    Cancelled,
}

/// Space-usage state of one directory or row inside a covered folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UsageState {
    /// Queued for walking; not started yet.
    Queued,
    /// Currently walking; `bytes` reports the non-decreasing total found so far.
    Scanning,
    /// Complete; `bytes` reports the exact recursive total.
    Done,
    /// Finished with at least one unreadable subtree or cancelled mid-walk;
    /// `bytes` is a lower bound.
    Incomplete,
    /// Symlink, junction, or other volume; not walked.
    Excluded,
    /// Changed since it was scanned; `bytes` is the last known figure.
    Stale,
}

/// Space-usage figures for one folder or listing row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UsageEntry {
    pub state: UsageState,
    pub bytes: u64,
    /// Share of the enclosing folder's total in basis points (`0..=10_000`),
    /// absent when the folder total is unknown, incomplete, or zero, or when
    /// this row's own bytes are not comparable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_bps: Option<u16>,
    /// True when the folder total or this row's total is `stale`.
    #[serde(default)]
    pub approximate: bool,
}

/// Optional space-usage decoration attached to [`WindowResult`] whenever the
/// workspace's retained scan covers the tab's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UsageWindow {
    pub scan: UsageRunState,
    /// Unix epoch milliseconds when the scan finished or was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    /// False when the tree hit its directory-record cap before retaining this
    /// folder's direct subfolders; subfolder entries in `rows` are then `None`.
    pub detail_retained: bool,
    /// The displayed folder's own total and state.
    pub folder: UsageEntry,
    /// Direct subfolders that have finished scanning.
    pub subfolders_done: u32,
    /// Total direct subfolders discovered in this folder.
    pub subfolders_total: u32,
    /// Aligned 1-to-1 with [`WindowResult::rows`]; `None` for the pinned `".."`
    /// parent row and for unretained subfolder rows.
    pub rows: Vec<Option<UsageEntry>>,
}

/// Local Subversion status for the visible rows, in listing order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SvnWindow {
    pub state: GitScanState,
    /// Repository-relative working-copy path (e.g. `"trunk"` or `"branches/v2"`),
    /// read locally from `svn info --xml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Working-copy root revision read locally from `svn info --xml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// Repository URL for the working-copy root, for tooltips and diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub markers: Vec<Option<SvnMarker>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SvnMarker {
    Change {
        content: char,
        properties: char,
        tree_conflicted: bool,
    },
    Folder {
        changed_descendants: usize,
    },
}

impl SvnMarker {
    pub fn badge(self) -> String {
        match self {
            Self::Folder {
                changed_descendants,
            } => format!("+{changed_descendants}"),
            Self::Change {
                content,
                properties,
                tree_conflicted,
            } => {
                if tree_conflicted || content == 'C' || properties == 'C' {
                    return "!".into();
                }
                let letter = match content {
                    '?' => 'N',
                    '!' => '−',
                    other => other,
                };
                format!("{letter}{properties}").trim().to_owned()
            }
        }
    }
}

/// How a tab presents its listing. Core owns it so `quickthorn-cli` and every
/// frontend share one cursor and selection model in both modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PaneViewMode {
    /// One row per entry.
    #[default]
    Details,
    /// A grid of tiles; `Up`/`Down` step by the reported grid column count.
    Thumbnails,
    /// Dense, multi-column names.
    Compact,
    /// Horizontal cards with a type icon and metadata.
    Tiles,
    /// One row per entry with proportional disk usage.
    SpaceUsage,
    /// Files grouped by local modification date, newest first.
    Timeline,
    /// Folder sections by file type, extension or size.
    Grouped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GroupBy {
    #[default]
    FileType,
    Extension,
    Size,
}

/// Counts and totals include folded entries. The parent has no section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FolderSection {
    pub label: String,
    pub count: u64,
    pub bytes: u64,
    pub collapsed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FolderSections {
    /// Absent for the calendar grouping in Timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<GroupBy>,
    pub groups: Vec<FolderSection>,
}

/// Calendar group for one entry in a Timeline window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TimelineGroup {
    Parent,
    Folders,
    Future,
    Today,
    Yesterday,
    ThisWeek,
    LastWeek,
    ThisMonth,
    LastMonth,
    Older,
    Unknown,
}

impl PaneViewMode {
    pub fn is_grid(self) -> bool {
        matches!(self, Self::Compact | Self::Tiles | Self::Thumbnails)
    }

    fn is_details(&self) -> bool {
        *self == Self::Details
    }
}

/// Built-in column profile for a tab (`view.column_set`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColumnSetId {
    /// Name, Ext, Size, Modified.
    #[default]
    Default,
    /// Name, Ext, Dimensions, Taken, Size.
    Media,
    /// Name, Ext, Size, Modified, Attributes.
    Permissions,
    /// Name, Ext, Git, Size, Modified. The Git cells come from
    /// [`WindowResult::git`], present only while Git integration is on.
    Git,
}

impl ColumnSetId {
    /// Settings-file and CLI spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Media => "media",
            Self::Permissions => "permissions",
            Self::Git => "git",
        }
    }
}

/// Thumbnail edge size preset (`ui.thumbnail_size`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThumbnailSize {
    /// 64 px.
    Small,
    /// 128 px.
    #[default]
    Medium,
    /// 256 px.
    Large,
}

impl ThumbnailSize {
    /// Settings-file and CLI spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Longest edge of a decoded thumbnail, in pixels.
    pub fn pixels(self) -> u32 {
        match self {
            Self::Small => 64,
            Self::Medium => 128,
            Self::Large => 256,
        }
    }
}

/// Lazily read cell state for one visible row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaCell {
    /// A background read is queued or running. Re-query after
    /// [`Event::EnrichmentChanged`].
    Pending,
    /// Header read finished. Absent fields were not in the file.
    Ready {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        /// EXIF capture date, `YYYY-MM-DD`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        taken: Option<String>,
    },
}

/// Extra column cells for one row, aligned with [`WindowResult::rows`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnCells {
    /// Dimensions/Taken. `None` for directories, the parent row, and files
    /// that are not images by extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaCell>,
    /// Attribute letters from the listing's own metadata (`r` read-only,
    /// `h` hidden, `s` system, `x` executable, `l` link), `-` per unknown or
    /// unset flag. Never a disk read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<String>,
}

/// Column-set decoration for a directory window. Present when the tab's
/// column set is not [`ColumnSetId::Default`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnWindow {
    pub set: ColumnSetId,
    /// Aligned with [`WindowResult::rows`].
    pub cells: Vec<ColumnCells>,
}

/// Thumbnail state for one visible row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThumbnailCell {
    /// Decode queued or running. Re-query after [`Event::EnrichmentChanged`].
    Pending,
    /// Decoded; fetch the PNG with [`Query::Thumbnail`].
    Ready {
        key: String,
        width: u32,
        height: u32,
    },
    /// Not decodable (corrupt, too large, unsupported). Show the file-type
    /// icon; core does not retry until the file changes.
    Unavailable,
}

/// Thumbnail decoration for a directory window in [`PaneViewMode::Thumbnails`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThumbnailWindow {
    pub size: ThumbnailSize,
    /// Aligned with [`WindowResult::rows`]. `None` for directories, the
    /// parent row, and non-image files: show the file-type icon.
    pub cells: Vec<Option<ThumbnailCell>>,
}

/// One cached thumbnail, answering [`Query::Thumbnail`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThumbnailImage {
    pub key: String,
    pub width: u32,
    pub height: u32,
    /// PNG bytes, base64 (standard alphabet, padded): drops straight into a
    /// `data:image/png;base64,` URL.
    pub png_base64: String,
}

/// Git data for an ordinary directory window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitWindow {
    pub state: GitScanState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead_behind: Option<GitAheadBehind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Aligned with [`WindowResult::rows`]. Pending scans and synthetic parent
    /// rows have no markers.
    pub markers: Vec<Option<GitMarker>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitScanState {
    Pending,
    Current,
    Refreshing,
    Stale,
    Unavailable,
}

impl GitScanState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Current => "current",
            Self::Refreshing => "refreshing",
            Self::Stale => "stale",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GitAheadBehind {
    pub ahead: u64,
    pub behind: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GitMarker {
    Change {
        /// Git porcelain index state.
        index: char,
        /// Git porcelain worktree state.
        worktree: char,
        conflicted: bool,
    },
    Folder {
        changed_descendants: usize,
    },
    Ignored,
}

/// Bounded listing window returned for [`Query::ListWindow`].
///
/// `rows.len()` MUST NOT exceed the requested `len` (enforced by core).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WindowResult {
    /// Unix seconds at which a visible file colour may change with age.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_colors_recheck_at: Option<i64>,
    /// Bounded display acknowledgement and keyboard-range baseline for these rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_context: Option<SelectionWindowContext>,
    /// Bounded filename-search feedback; does not filter this listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quick_search: Option<QuickSearchStatus>,
    /// Space-usage decoration when a retained workspace scan covers this
    /// folder. Absent when no scan covers the folder or on find results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Box<UsageWindow>>,
    /// Git decoration for a local worktree when Git integration is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<Box<GitWindow>>,
    /// Local SVN working-copy status when the SVN integration is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svn: Option<Box<SvnWindow>>,
    /// Extra column cells when the tab's column set is not `default`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Box<ColumnWindow>>,
    /// Effective folder layout for this window. Older windows imply Details.
    #[serde(default, skip_serializing_if = "PaneViewMode::is_details")]
    pub view_mode: PaneViewMode,
    /// One group per returned row, only in Timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Vec<TimelineGroup>>,
    /// Section summaries in display order. Headers are never listing entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sections: Option<Box<FolderSections>>,
    /// Thumbnail states when the tab is in [`PaneViewMode::Thumbnails`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnails: Option<Box<ThumbnailWindow>>,
    /// Identity of the listing or find session, unique within this core process.
    /// Pair with generation when acting on rendered rows. Zero means a legacy
    /// or bare-table window and cannot authorize a file export.
    #[serde(default)]
    pub source_id: u64,
    pub rows: Vec<Row>,
    pub total: u64,
    /// True exactly when view index 0 is the pinned parent entry.
    ///
    /// `total` counts content entries only, so the view length is
    /// `total + has_parent_entry as u64`. Every other index on the wire
    /// (window offset, `cursor_index`, range endpoints, reveal targets) is a
    /// view index counting the parent entry. Find-results windows always
    /// report false.
    #[serde(default)]
    pub has_parent_entry: bool,
    /// The listing's current generation counter (see
    /// `quickthorn_core::ListingSession::generation`). `0` when the window was
    /// produced with no session context (e.g. `ListingTable::query_window`
    /// called directly, outside a `ListingSession`) — a real session always
    /// overwrites this with its own monotonically increasing counter.
    pub generation: u64,
    /// The cursor's position in the CURRENT VIEW (post sort and filter) —
    /// not an `EntryId`, and not an offset within `rows`. `None` when there
    /// is no cursor, or its entry is not in the active view right now (e.g.
    /// filtered out). Always `None` from the listing engine/session layer
    /// alone — a real cursor position is decorated in by
    /// `quickthorn_core::workspace::Tab::query_window`, same as [`Row::selected`].
    pub cursor_index: Option<u64>,
    /// Whether the owning tab's enumeration has finished landing every
    /// entry — `false` means this window may still grow or reorder as more
    /// batches arrive. `true` when produced with no session context (e.g.
    /// `ListingTable::query_window` called directly, outside a
    /// `ListingSession` — there is nothing left to stream in that case).
    ///
    /// This is the wire-level answer to "is this listing still streaming?"
    /// — without it, that state existed only in-process
    /// (`quickthorn_core::ListingSession::is_complete`), unreachable to any
    /// remote frontend (ADR-0004), which is exactly the transport-
    /// neutrality violation the ADR exists to prevent. A caller that wants
    /// a deterministic, fully-landed window polls `Query::ListWindow` until
    /// this is `true` — the same repaint it already issues, no extra round
    /// trip.
    ///
    /// Note: a listing timeout also sets `complete = true`. Use
    /// [`Self::enumeration_phase`] / [`Self::listing_error`] to tell success
    /// from failure.
    pub complete: bool,
    /// Landed entries before filtering/hidden-entry rules while a directory's
    /// first uncached read is active, including zero before the first batch.
    /// Absent for terminal reads, completed cached refreshes and Find results.
    /// Partial rows remain available to headless/streaming consumers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_read_count: Option<u64>,
    /// Enumeration lifecycle — see [`EnumerationPhase`]. A bare
    /// `ListingTable` (no session) reports [`EnumerationPhase::Complete`].
    pub enumeration_phase: EnumerationPhase,
    /// When [`Self::enumeration_phase`] is [`EnumerationPhase::Failed`], the
    /// wire error (listing timeout, VFS denial, …). `None` otherwise —
    /// including while still streaming/slow.
    pub listing_error: Option<ApiError>,
}

/// What a tab's pane is currently showing — part of [`TabSnapshot`] and
/// [`PaneChromeSnapshot`].
///
/// A tab always keeps its real directory session underneath;
/// [`ListingKind::FindResults`] is a view overlay (`find.feed_to_listbox`)
/// showing the workspace find session's hits in place of that listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListingKind {
    /// The tab's own directory listing.
    #[default]
    Directory,
    /// The workspace find session's hits, fed to this pane.
    FindResults,
}

/// Find-query summary for a pane in [`ListingKind::FindResults`] mode —
/// what a frontend needs to render a "find results" badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindResultsInfo {
    /// Walk root as a display string — the first submitted root, for the badge.
    pub root: String,
    /// Every root the search was submitted with, display form, in submitted
    /// order (the first is [`Self::root`]). A pane names each hit relative to
    /// the root it was found under, so it needs all of them. Absent (empty)
    /// from an older core: use `root`.
    #[serde(default)]
    pub roots: Vec<String>,
    /// Name pattern as typed.
    pub pattern: String,
    /// Hit count so far (same value as the fed window's `total`).
    pub total: u64,
    /// True once the pane has sorted its results (`view.sort`); the pane
    /// chrome's `sort_key`/`sort_direction` then describe the rows. False
    /// = the order they were found in, and the chrome's sort fields are
    /// the folder's underneath, not the rows'.
    #[serde(default)]
    pub sorted: bool,
}

/// One tab's summary within [`PaneSnapshot`] — answers part of
/// [`Query::Workspace`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TabSnapshot {
    /// This tab's stable identity — the value a later `Query::ListWindow`
    /// names to read its rows.
    pub tab: TabId,
    pub route: PaneRoute,
    pub path: Option<VPathRepr>,
    pub sort_key: Option<SortKey>,
    pub sort_direction: Option<SortDirection>,
    /// The active filter pattern, if any.
    pub filter: Option<String>,
    /// The tab's active-view entry count (post filter) — the same count
    /// `WindowResult.total` reports for this tab.
    pub total: Option<u64>,
    /// Whether the pane shows its directory listing or fed find results.
    #[serde(default)]
    pub listing_kind: Option<ListingKind>,
    /// Whether this tab has a previous completed-copy selection that could
    /// still be restored right now — the signal `file-panel` requires for
    /// "expose a named Restore previous selection action **when available**".
    ///
    /// A bounded flag and nothing more. The snapshot behind it (which rows,
    /// and the identity evidence they were verified against) stays in core
    /// and never crosses this boundary. True means the very same verification
    /// `select.restore_previous` would perform has just succeeded, so the
    /// action will not refuse; false means it would answer
    /// [`ApiErrorKind::RestoreUnavailable`].
    ///
    /// Goes false again the moment navigation, a refresh or a rescan
    /// invalidates the snapshot, or none of its sources can still be
    /// verified against the current listing. **Not an Undo slot:** restoring
    /// replaces marks and touches no file, so a frontend must not present it
    /// as undoing the copy.
    ///
    /// Written by `quickthorn_core::dispatch`'s tab snapshot from
    /// `quickthorn_core::Workspace::can_restore_previous_selection`.
    #[serde(default)]
    pub restore_previous_available: bool,
    /// UX-31: the tab is locked — it refuses to close, and navigating it
    /// opens the destination in a new tab beside it. Defaulted (additive).
    #[serde(default)]
    pub locked: bool,
    /// Bounded cached flag: external Git quick actions are available for this tab's directory.
    #[serde(default)]
    pub git_quick_actions_available: bool,
    /// Bounded cached flag: external SVN quick actions are available for this tab's directory.
    #[serde(default)]
    pub svn_quick_actions_available: bool,
    /// Details or Thumbnails (`view.thumbnails_toggle`). Defaulted (additive).
    #[serde(default)]
    pub view_mode: PaneViewMode,
    /// Active column set (`view.column_set`). Defaulted (additive).
    #[serde(default)]
    pub column_set: ColumnSetId,
    /// Grid columns last reported with `view.grid_columns`; `Up`/`Down` step
    /// by this many entries in Thumbnails mode.
    #[serde(default = "default_grid_columns")]
    pub grid_columns: u32,
}

fn default_grid_columns() -> u32 {
    4
}

/// One pane column's tab strip — answers part of [`Query::Workspace`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PaneSnapshot {
    pub side: PaneSide,
    /// Every open tab in this column, in strip order.
    pub tabs: Vec<TabSnapshot>,
    /// Identity of this column's active tab — always present in `tabs`.
    pub active_tab: TabId,
}

/// Non-fatal post-create editor notice surfaced on [`WorkspaceSnapshot`].
///
/// Monotonic `seq` lets frontends display each notice once without losing it
/// across polling queries (ADR-0004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditorNoticeSnapshot {
    pub seq: u64,
    pub error: ApiError,
}

/// The workspace's whole pane/tab structure — answers [`Query::Workspace`].
///
/// Bounded by tab count, never by directory size (ADR-0002): however large
/// either tab's directory is, this carries exactly two [`PaneSnapshot`]s,
/// each with as many [`TabSnapshot`]s as that column has open tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSnapshot {
    pub active_side: PaneSide,
    /// Whether Ctrl+Q quick-view is enabled — core-owned workspace state,
    /// so frontends derive quick-view rendering from the snapshot rather
    /// than a local flag.
    #[serde(default)]
    pub quick_view_enabled: bool,
    pub left: PaneSnapshot,
    pub right: PaneSnapshot,
    /// Most recent non-fatal post-create editor notice (e.g.
    /// [`ApiErrorKind::EditorPathUnsupported`] when `file.create` with
    /// `open_in_editor` succeeded on a non-local provider).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_notice: Option<EditorNoticeSnapshot>,
    /// Most recent non-fatal Directory Compare notice (e.g. comparing a Git
    /// revision against a disk folder, explaining that content comparison needs
    /// Directory Sync).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_notice: Option<String>,
}

/// One registered command's wire-facing summary — answers part of
/// [`Query::Commands`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CommandInfo {
    pub id: String,
    pub title: String,
    /// One sentence about what running this command actually does, when the
    /// title cannot carry it — `quickthorn_core::CommandMeta::description`. `None`
    /// for the commands whose title says everything, so this is additive for
    /// every existing client.
    pub description: Option<String>,
    pub category: Category,
    /// EVERY chord this command is currently bound at in the active
    /// keymap — not a single representative chord. Several commands are
    /// bound at more than one chord (`nav.parent` is both `Backspace` and
    /// `Ctrl+PgUp`); reporting only one would let a command palette render
    /// a shortcut that looks unbound even though it works, which is worse
    /// than reporting nothing (it teaches the wrong muscle memory). Empty
    /// (never a one-element vector holding an empty string) when the
    /// command is unbound. Populated from the loaded keymap actually in
    /// effect (`quickthorn_core::Keymap::bindings`), never from
    /// `quickthorn_core::CommandMeta::default_binding` — that field is a single
    /// catalog-authored representative chord by construction, so deriving
    /// this from it would reproduce exactly the single-binding gap this
    /// field exists to close. Sorted lexicographically (byte-wise, by the
    /// chord's canonical `Display` string) for a deterministic wire order
    /// — a `HashMap`-backed keymap has no ordering of its own.
    pub bindings: Vec<String>,
    /// One argument and target observation per legacy chord, in the same order.
    #[serde(default)]
    pub binding_details: Vec<CommandBindingDetail>,
    /// JSON Schema for this command's argument type, rendered as plain
    /// JSON (a `schemars`-generated document, the same one
    /// `quickthorn_core::CommandMeta::args_schema` computes at registration
    /// time) — without this, a frontend can learn a command's id and title
    /// but not what shape of `args` `Command::Execute` expects it to send,
    /// which defeats `Query::Commands`' purpose of driving a generic
    /// command palette. A no-argument command's schema describes `null`
    /// (see `quickthorn_core::NoArgs`).
    pub args_schema: serde_json::Value,
    /// Binding-safe non-null argument schema; absent means null-only bindings.
    #[serde(default)]
    pub binding_args_schema: Option<serde_json::Value>,
    /// Why this command cannot run. Absent means the catalog does not mark it
    /// unavailable. Suggestion commands carry this until a store is attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable_reason: Option<String>,
    /// True when `null` arguments fail this command's argument check, so a
    /// generic palette that sends no arguments cannot run it. Frontends hide
    /// such commands unless they own a prompt that supplies the arguments.
    /// Absent (false) for every command that runs without arguments.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_arguments: bool,
    /// Plumbing a frontend runs on the user's behalf (a context menu's
    /// selection token, a connection attempt's stage) — not a user action on
    /// its own, so palettes hide it. Absent (false) for user commands.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
    /// Only the import preview command supplies these five platform checks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = 5))]
    pub favorites_import_sources: Vec<FavoritesImportSourceAvailability>,
}

/// One named hotlist shortcut — answers part of [`Query::Hotlist`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HotlistEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<FavoriteHealthObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<FavoriteIdentityStatus>,
    /// For pairs this matches the left compatibility target; each side has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<DynamicTargetObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_token: Option<AliasTokenObservation>,
    pub id: String,
    pub name: String,
    /// Display only. Activation uses the stable ID or exact typed target.
    pub path: VPathRepr,
    pub target: FavoriteTarget,
    pub group_id: Option<String>,
    pub alias: Option<String>,
    pub quick_key: Option<u8>,
    /// Live exact-ID shortcuts from the caller's effective keymap.
    #[serde(default)]
    pub bindings: Vec<String>,
    /// Current cache-only observation for this emitted page row. A legacy core
    /// may omit it; callers must refuse destination actions until paired.
    /// Always absent for a pair, which has no single destination.
    #[serde(default)]
    pub destination: Option<FolderTransferDestination>,
    /// Record kind. For a pair, `target` and `path` repeat the left side only
    /// so decoders that predate pairs still decode; read `pair` instead, and
    /// activate or edit a pair by its ID and full place, never as a folder.
    /// Omitted for a folder, so folder rows keep their earlier bytes.
    #[serde(default, skip_serializing_if = "FavoriteRecordKind::is_folder")]
    pub kind: FavoriteRecordKind,
    /// A single-folder record's arrival preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<FavoriteViewPreset>,
    /// A pair's two sides with their presets; present exactly when `kind` is
    /// `pair`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<FavoritePairSides>,
}

/// Versioned provider identity exposed across the frontend API boundary.
///
/// Unlike the evolving VFS-layer enum, this transport enum is exhaustive. A
/// future wire variant is therefore an explicit schema-version change rather
/// than something old clients silently accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ProviderKind {
    Ftp,
    Ftps,
    WebDav,
    Unknown,
    System,
    Local,
    Network,
    Sftp,
    Archive,
    GitRevision,
    Virtual,
}

/// One cumulative, core-built breadcrumb in [`PaneChromeSnapshot`].
///
/// `label` is presentation text. `target` is the typed logical path a caller
/// echoes into navigation; frontends must not reconstruct it by parsing labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BreadcrumbItem {
    pub label: String,
    pub target: VPathRepr,
}

/// Complete raw capacity for the mounted location serving a pane path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PaneCapacity {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

/// Cached saved-folder annotation for one durable typed folder target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedFolderState {
    Saved {
        id: String,
        name: String,
        group: Option<String>,
        /// At most three further names, in global saved-record order.
        #[schemars(length(max = 3))]
        other_names: Vec<String>,
        /// All further matches, including the names sampled above.
        other_count: u64,
    },
    Unavailable {
        diagnostic: String,
    },
}

/// Bounded core-owned chrome for one opaque tab.
///
/// This projection is bounded by logical path depth. Listing rows, totals, and
/// lifecycle deliberately remain in the exact [`WindowResult`] being rendered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PaneChromeSnapshot {
    /// Listing/find source identity paired with WindowResult.source_id.
    /// Absent only in legacy projections; never a listing generation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    /// Full logical path, not a provider-relative listing-session path. In
    /// [`ListingKind::FindResults`] mode this stays the tab's real directory
    /// (the listing underneath the overlay).
    pub path: VPathRepr,
    /// Breadcrumbs first choose the deepest cached Location covering the path.
    /// If that winner is Network or Remote, they begin at its label and full
    /// root target; if it is Local or System, or no Location covers the path,
    /// they begin at `/`. Every later target is the full cumulative logical
    /// path. In find-results mode these still target the real directory — a
    /// breadcrumb navigation exits the overlay back to it.
    pub breadcrumbs: Vec<BreadcrumbItem>,
    pub provider_kind: ProviderKind,
    pub provider_label: String,
    /// Capacity from the same cached typed Location match as provider identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<PaneCapacity>,
    pub sort_key: SortKey,
    pub sort_direction: SortDirection,
    /// Committed core filter; frontend edit drafts do not appear here.
    pub filter: Option<String>,
    /// Whether the pane shows its directory listing or fed find results.
    #[serde(default)]
    pub listing_kind: ListingKind,
    /// Find-query summary for the badge, present exactly when
    /// [`Self::listing_kind`] is [`ListingKind::FindResults`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_results: Option<FindResultsInfo>,
    /// None for an unsaved or nondurable route. Store failures are explicit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_folder: Option<SavedFolderState>,
    /// Core-owned header metadata when this tab displays a pinned Git revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_revision: Option<GitRevisionHeader>,
}

/// Bounded whole-selection aggregates for one opaque tab.
///
/// This is the footer/status contract: exact selected and hidden-selected
/// counts, known bytes, and how many selected items still lack a size.
/// It never carries names, ids, or listing rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectionSummary {
    pub selected_count: u64,
    pub hidden_selected_count: u64,
    pub known_bytes: u64,
    pub unknown_size_count: u64,
    /// Coherent revision of the tab's selection set. Unchanged across
    /// viewport queries that do not mutate marks.
    pub revision: u64,
}

/// Captured context-menu action scope returned by `select.context_prepare`.
///
/// Bounded: a count, the prepared row's name, and an opaque token later
/// given to `select.context_validate`. Never a selected-entry list.
/// Preparing a scope preserves the pane's marks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContextScope {
    /// Number of targets. An unmarked pointer row counts as one. A keyboard
    /// scope or a marked pointer row counts the marks, or one for the cursor
    /// row when nothing is marked. A parent-only scope counts as zero, and a
    /// background folder scope counts as one.
    pub count: u64,
    /// Name of the prepared row or background folder.
    pub name: String,
    /// Opaque token for `select.context_validate` and `select.context_release`.
    /// Release ends the current scope and its row target while preserving marks
    /// and cursor. A stale or unknown token has no effect.
    pub token: u64,
    /// Selection revision captured with the token.
    pub revision: u64,
    /// Synthetic parent rows expose only navigation/folder actions.
    pub parent_only: bool,
    /// Present for a background (`folder: true`) scope: the captured folder
    /// every folder action targets. Absent for row scopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<FolderTarget>,
}

/// Coarse classification of a browsable location root — wire mirror of
/// `quickthorn_core::LocationKind` (kept distinct so the wire crate does not
/// depend on core; see [`SortKey`]'s doc comment).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum LocationKind {
    /// OS system volume (`/` on Unix, `%SystemDrive%` on Windows).
    System,
    /// Ordinary local mount or drive.
    Local,
    /// Network filesystem mount (NFS/CIFS/SMB, mapped/UNC, …).
    Network,
    /// In-app remote connection (SFTP, …) mounted on the workspace MountTable.
    Remote,
    /// Active Managed Folders root or its Quarantine folder.
    Managed,
    /// Git worktree of the active repository.
    GitWorktree,
}

/// Non-secret authoritative identity of an OS-mounted SMB share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SmbIdentity {
    pub host: String,
    pub share: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    #[default]
    Symlink,
    Hardlink,
    Junction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LinkTargetForm {
    Absolute,
    Relative,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateLinkArgs {
    #[serde(default)]
    pub kind: LinkKind,
    pub target_form: Option<LinkTargetForm>,
    pub name: Option<String>,
    pub on_conflict: Option<ConflictPolicy>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LinkAvailability {
    Available,
    Unavailable { reason: String },
    Partial { incompatible_count: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LinkOptions {
    pub symlink: LinkAvailability,
    pub hardlink: LinkAvailability,
    pub junction: LinkAvailability,
    pub checked_items: u32,
    pub count: u64,
    pub destination: String,
    pub name: Option<String>,
    pub absolute: Option<String>,
    pub relative: Option<String>,
    pub preferred: LinkKind,
}

/// Provider capabilities at a location or path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationCapabilities {
    #[serde(default)]
    pub create_symlink: bool,
    #[serde(default)]
    pub create_hardlink: bool,
    #[serde(default)]
    pub create_junction: bool,
    /// Whether modification and access timestamps (`mtime` / `atime`) can be changed.
    pub set_mtime: bool,
    /// Whether Windows file attribute flags (`read_only`, `hidden`, `archive`) can be changed.
    pub set_windows_attrs: bool,
    /// Whether POSIX permission and special mode bits (`posix_mode`) can be changed.
    pub set_posix_mode: bool,
}

/// Optional integrity manifest written alongside split parts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitManifestKind {
    #[default]
    None,
    /// Total Commander-compatible `.crc` file (`filename=`, `size=`, `crc32=`).
    Crc,
    /// Standard `.sha256` file (`<64-hex> *<basename>`).
    Sha256,
}

/// Arguments for `file.change_attributes`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeAttributesArgs {
    /// Explicit targets to modify; empty means the active tab's chosen entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<VPathRepr>,
    /// Recurse into selected real directories (symlinks are never followed).
    #[serde(default)]
    pub recursive: bool,
    /// Modification time in Unix epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<i64>,
    /// Access time in Unix epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atime: Option<i64>,
    /// Set modification time to the current wall-clock time.
    #[serde(default)]
    pub set_now: bool,
    /// Copy modification time from another existing entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_path: Option<VPathRepr>,
    /// Windows read-only attribute flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Windows hidden attribute flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Windows archive attribute flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<bool>,
    /// POSIX permission and special mode bits (`0o0000..=0o7777`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posix_mode: Option<u32>,
}

/// Arguments for `file.unpack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct UnpackArgs {
    /// Destination directory. When omitted, use the inactive pane's directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dest: Option<VPathRepr>,
    /// Create a separate folder named for each archive.
    pub each_to_separate_subdir: bool,
    /// Retain the member directory structure. Defaults to true.
    pub preserve_paths: bool,
    /// Optional wildcard matching archive members.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// How to handle existing destinations. Defaults to Ask.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_policy: Option<ConflictPolicy>,
}

impl Default for UnpackArgs {
    fn default() -> Self {
        Self {
            dest: None,
            each_to_separate_subdir: false,
            preserve_paths: true,
            filter: None,
            conflict_policy: None,
        }
    }
}

/// `file.archive_test` verifies the active selection or cursor entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArchiveTestArgs;

/// Bounded integrity results for the archives verified so far in a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArchiveTestSummary {
    /// Number of members checked.
    pub checked: u64,
    /// Number of members that passed verification.
    pub ok: u64,
    /// Up to 64 member or container failures.
    #[schemars(length(max = 64))]
    pub failures: Vec<ArchiveTestFailure>,
    /// Number of additional failures omitted from the report.
    pub overflow: u64,
}

/// A member or container that could not be verified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArchiveTestFailure {
    pub archive: String,
    /// Absent for errors encountered before or between members.
    pub member: Option<String>,
    pub failure: ArchiveTestFailureKind,
}

/// Reason an archive integrity check failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ArchiveTestFailureKind {
    Corrupt(String),
    Encrypted,
    Unsupported(String),
    Unreadable(String),
}

/// Arguments for `file.split`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitFileArgs {
    /// Explicit regular file to split; omitted means the active tab's single chosen entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VPathRepr>,
    /// Target directory for parts and manifest; omitted means the inactive pane's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_dir: Option<VPathRepr>,
    /// Size of each part in bytes (minimum 64 KiB).
    pub part_size_bytes: u64,
    /// Optional companion integrity manifest (`none`, `crc`, `sha256`).
    #[serde(default)]
    pub manifest: SplitManifestKind,
}

fn default_verify_manifest() -> bool {
    true
}

/// Arguments for `file.combine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CombineFilesArgs {
    /// Starter `.001` part path for automatic contiguous part discovery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<VPathRepr>,
    /// Explicit ordered list of part paths to concatenate.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<VPathRepr>,
    /// Destination file path; omitted derives `<inactive_pane_dir>/<stem>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<VPathRepr>,
    /// Verify a companion `.crc` or `.sha256` manifest before publishing (default `true`).
    #[serde(default = "default_verify_manifest")]
    pub verify_manifest: bool,
}

impl Default for CombineFilesArgs {
    fn default() -> Self {
        Self {
            starter: None,
            parts: Vec::new(),
            destination: None,
            verify_manifest: default_verify_manifest(),
        }
    }
}

/// One browsable location root — answers part of [`Query::Locations`].
///
/// Bounded fields only (id, label, kind, root path, cached availability, and
/// optional raw capacity); never a directory listing (ADR-0002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationInfo {
    #[serde(flatten)]
    pub transport: RemoteFields,
    pub id: String,
    pub label: String,
    pub kind: LocationKind,
    pub root: VPathRepr,
    /// Cached reachability only; never an instruction to open or connect.
    pub availability: LocationAvailability,
    /// Raw total capacity reported by the platform, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    /// Raw caller-available capacity reported by the platform, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub available_bytes: Option<u64>,
    /// Absent when the OS mount source cannot identify an SMB endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smb_identity: Option<SmbIdentity>,
    /// Provider attribute-mutation capabilities at this location's root, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<LocationCapabilities>,
}

/// Product-facing action classification for one LAN discovery candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum DiscoveredKind {
    Smb,
    Sftp,
    #[serde(rename = "os_mount")]
    OsMount,
    External,
}

/// One non-secret service candidate returned by [`Query::DiscoveredLocations`].
/// Candidates are hints only; discovery does not register them as Locations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredLocationCandidate {
    pub instance_name: String,
    pub service_type: String,
    pub host: String,
    pub port: u16,
    pub kind: DiscoveredKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location_id: Option<String>,
    pub hint: String,
}

/// One typed partial browse failure. Successful candidates remain available
/// beside these errors in the same [`DiscoveredLocations`] snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveryError {
    pub service_type: String,
    pub reason: String,
}

/// Latest bounded result written by `locations.discover` and read by
/// [`Query::DiscoveredLocations`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredLocations {
    pub candidates: Vec<DiscoveredLocationCandidate>,
    pub errors: Vec<DiscoveryError>,
}

/// Exact, non-secret input for [`Query::SmbMountAssistance`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SmbMountAssistanceRequest {
    /// SMB server hostname or IP address.
    pub host: String,
    /// Explicit share name on that server.
    pub share: String,
}

/// Bounded, non-secret OS handoff prepared for an explicit SMB host/share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SmbMountAssistance {
    /// Stable platform label used by CLI and frontend presentation.
    pub os: String,
    /// Validated canonical SMB URL handed to the OS default handler.
    pub url: String,
    /// Exact platform command text offered for copying; Quickthorn never executes it.
    pub command: String,
}

/// Bounded back/forward directory history for the active tab of the active
/// pane — answers [`Query::TabHistory`].
///
/// Both stacks are oldest-first: `back.last()` / `forward.last()` are what
/// `nav.history_back` / `nav.history_forward` would open next. Paths only —
/// never directory listings (ADR-0002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TabHistory {
    pub back: Vec<PaneRoute>,
    pub forward: Vec<PaneRoute>,
}

// ------------------------------------------------------------------ jobs ---
//
// The operation queue's wire surface. `JobId` is defined above, beside
// `TabId`, because a caller names a job exactly the way it names a tab.
//
// The enums below are shared with `quickthorn-ops` rather than mirrored: they carry
// no engine internals, only the choices a caller makes and the states a caller
// reads, and duplicating them would mean a conversion at the boundary whose
// only job is to rename five variants. `SortKey` is mirrored instead because
// it is genuinely `quickthorn-core`'s type — the difference is whether the engine
// would have to take a serde dependency to be queried, and `quickthorn-ops` already
// has one for its journal.

/// Whether the top step of the workspace-global undo stack, or of the redo
/// stack beside it, can run now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum UndoState {
    /// The stack holds no step, including one already spent.
    #[default]
    Empty,
    /// Another mutating job prevents the step from running now.
    Busy,
    /// The top step has a safe inverse (or forward replay) and can run now.
    Ready,
    /// The top step cannot be safely undone (or redone) in Quickthorn.
    Unavailable,
}

/// The most entries [`UndoInfo::undo_stack`] and [`UndoInfo::redo_stack`]
/// list, newest first. The full sizes are [`UndoInfo::undo_depth`] and
/// [`UndoInfo::redo_depth`]; the undo stack itself holds at most
/// `ops.undo_max_steps` (up to 1,000) entries.
pub const MAX_UNDO_STACK_SUMMARY: usize = 20;

/// Bounded, frontend-neutral status for the workspace-global undo and redo
/// actions. The first four fields describe the top of the undo stack; the
/// `redo_*` fields describe the top of the redo stack the same way. Every
/// field after `disabled_reason` is additive: older payloads omit them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UndoInfo {
    pub state: UndoState,
    /// Job that owns the current undo descriptor, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_job_id: Option<JobId>,
    /// Short source-operation label, such as `"copy"`, when a slot exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_label: Option<String>,
    /// Short explanation shown when [`Self::state`] is not [`UndoState::Ready`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
    /// Whether `file.redo` can run now.
    #[serde(default)]
    pub redo_state: UndoState,
    /// Job whose undone step `file.redo` would apply again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redo_source_job_id: Option<JobId>,
    /// Short label of the undone operation, such as `"rename"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redo_operation_label: Option<String>,
    /// Short explanation shown when [`Self::redo_state`] is not [`UndoState::Ready`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redo_disabled_reason: Option<String>,
    /// Entries on the undo stack, including unavailable barriers.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub undo_depth: u32,
    /// Entries on the redo stack.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub redo_depth: u32,
    /// Up to [`MAX_UNDO_STACK_SUMMARY`] undo entries, newest (next to undo) first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo_stack: Vec<UndoStackEntry>,
    /// Up to [`MAX_UNDO_STACK_SUMMARY`] redo entries, newest (next to redo) first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redo_stack: Vec<UndoStackEntry>,
}

/// One undo or redo stack entry, as [`UndoInfo`] lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UndoStackEntry {
    /// Job the entry reverses (undo) or applies again (redo).
    pub source_job_id: JobId,
    /// Short source-operation label, such as `"copy"`.
    pub operation_label: String,
    /// Whether the entry can run once it reaches the top. An unavailable
    /// undo entry is a barrier: undo stops there.
    pub available: bool,
    /// Why an unavailable entry cannot run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// What to do when a destination already exists.
///
/// No `Default`: `ARCHITECTURE.md` §5.4 requires that a job never silently
/// overwrites, and a default is how that erodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ConflictPolicy {
    /// Park the job and wait for a decision.
    Ask,
    /// Replace the existing destination.
    Overwrite,
    /// Replace a regular file only when the destination is strictly older.
    OverwriteOlder,
    /// Leave it alone and record the item as skipped.
    Skip,
    /// Write beside it under a deterministically derived name.
    Rename,
    /// Record the item as failed and touch nothing.
    Fail,
}

/// What a caller answers a parked job with.
///
/// Deliberately not [`ConflictPolicy`]: `Ask` is not an answer, and a type
/// that could carry it would let a frontend resolve a parked job by parking it
/// again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ConflictDecision {
    Overwrite,
    OverwriteOlder,
    Skip,
    Rename,
    Fail,
}

/// Answer one unfinished non-conflict failure. Retry remains subject to the
/// engine's evidence for that exact attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FailureDecision {
    RetryElevated,
    Retry,
    Skip,
    SkipAll,
    Abort,
}

/// Answer to a read-only item met by a permanent delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ReadOnlyDecision {
    /// Clear the read-only flag and delete the item.
    Delete,
    /// Leave the item in place.
    Skip,
}

/// Whether an answer is meaningful for this exact parked item. Available
/// does not promise storage success; the worker still checks at write time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum DecisionAvailability {
    Available,
    Unavailable { reason: String },
}

/// Supported answers to the current collision. A supplied name is one-shot
/// and remains separate from the ordinary policy-compatible decisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConflictDecisions {
    pub overwrite: DecisionAvailability,
    /// Absent from older observations, which cannot offer this decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite_older: Option<DecisionAvailability>,
    pub skip: DecisionAvailability,
    pub rename: DecisionAvailability,
    pub fail: DecisionAvailability,
    pub supplied_name: DecisionAvailability,
}

/// Supported answers to the exact failed attempt, using durable stage evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FailureDecisions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_elevated: Option<ElevationEligibility>,
    pub retry: DecisionAvailability,
    pub skip: DecisionAvailability,
    pub skip_all: DecisionAvailability,
    pub abort: DecisionAvailability,
}

/// Supported answers to the current read-only item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadOnlyDecisions {
    pub delete: DecisionAvailability,
    pub skip: DecisionAvailability,
}

/// A permanent delete parked on a read-only item: which item, whether it is a
/// folder, and which answers apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ReadOnlyQuestion {
    pub path: VPathRepr,
    pub is_dir: bool,
    pub decisions: ReadOnlyDecisions,
}

/// Password accepted from the transport and redacted in Debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivePasswordInput(zeroize::Zeroizing<String>);

impl ArchivePasswordInput {
    pub fn new(password: String) -> Self {
        Self(zeroize::Zeroizing::new(password))
    }

    pub fn expose_secret(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for ArchivePasswordInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<'de> Deserialize<'de> for ArchivePasswordInput {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)
            .map(Self::new)
            .map_err(|_| serde::de::Error::custom("password must be a string"))
    }
}

/// Arguments for the registered `archive.unlock` command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArchiveUnlockArgs {
    pub archive: VPathRepr,
    #[serde(skip_serializing)]
    #[schemars(with = "String")]
    pub password: ArchivePasswordInput,
}

/// Arguments for `file.pack`. The chosen files are packed to the other pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackArgs {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption: Option<PackEncryption>,
    #[serde(default, skip_serializing)]
    #[schemars(with = "Option<String>")]
    pub password: Option<ArchivePasswordInput>,
    /// Store the files without compressing them (ZIP and TAR only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_compression: bool,
}

/// Encryption requested when creating a ZIP or 7z archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackEncryption {
    pub method: PackEncryptionMethod,
    #[serde(default)]
    pub encrypt_names: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackEncryptionMethod {
    Aes256,
}

/// Index observation for a mounted archive. ISO providers browse directory
/// records on demand and report zero indexed members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ArchiveIndexStatus {
    Building {
        compressed_read: u64,
        compressed_total: u64,
        members: usize,
    },
    Ready {
        members: usize,
        udf_present: bool,
    },
    Failed {
        kind: ApiErrorKind,
    },
    NotIndexed,
}

/// Which records in the archive require a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ArchivePasswordScope {
    Headers,
    Members,
}

/// Why the operation needs an archive password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ArchivePasswordPurpose {
    Read,
    Create,
}

/// The archive's encryption method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ArchivePasswordMethod {
    ZipCrypto,
    ZipAes,
    SevenZAes,
}

/// An unanswered archive password request. Contains no password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArchivePasswordQuestion {
    pub archive: VPathRepr,
    pub method: ArchivePasswordMethod,
    pub attempt: u64,
    pub purpose: ArchivePasswordPurpose,
}

/// Answer to an archive password request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ArchivePasswordDecision {
    Retry,
    SkipEncrypted,
    Cancel,
}

/// The question kind determines its answer set; an unchosen available answer
/// is distinct from an unavailable answer and from the absence of a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ParkedDecisions {
    Collision(ConflictDecisions),
    Failure(FailureDecisions),
    ArchivePassword(ArchivePasswordQuestion),
    ReadOnly(ReadOnlyQuestion),
}

/// Resolve one parked collision with a caller-supplied destination name.
///
/// Kept separate from [`ConflictDecision`] and [`ConflictPolicy`] so a supplied
/// name cannot apply to the rest of a job or become a submit-time policy. The
/// existing [`Command::ResolveConflict`] contract remains unchanged. Carried by
/// [`Command::ResolveConflictNamed`].
///
/// A supplied name cannot carry apply-to-all:
///
/// ```compile_fail
/// use quickthorn_api::{JobId, NamedConflictResolution};
/// let resolution = NamedConflictResolution {
///     job: JobId::new(7),
///     name: "report-v2.docx".to_owned(),
///     expected_generation: None,
///     apply_to_all: true,
/// };
/// ```
///
/// Unlike an ordinary conflict decision, it has no policy conversion:
///
/// ```compile_fail
/// use quickthorn_api::{JobId, NamedConflictResolution};
/// let resolution = NamedConflictResolution {
///     job: JobId::new(7),
///     name: "report-v2.docx".to_owned(),
///     expected_generation: None,
/// };
/// let policy = resolution.as_policy();
/// ```
///
/// Nor can it be converted into a submit-time policy through `Into`:
///
/// ```compile_fail
/// use quickthorn_api::{ConflictPolicy, JobId, NamedConflictResolution};
/// let resolution = NamedConflictResolution {
///     job: JobId::new(7),
///     name: "report-v2.docx".to_owned(),
///     expected_generation: None,
/// };
/// let policy: ConflictPolicy = resolution.into();
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NamedConflictResolution {
    /// Job whose current parked collision is being answered.
    pub job: JobId,
    /// Caller-supplied destination name for this item only.
    pub name: String,
    /// Generation actually observed by the caller, or `None` for the current item.
    #[serde(default)]
    pub expected_generation: Option<u64>,
}

/// What to do when an item fails for a reason that is not a conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum ErrorPolicy {
    /// Record the failure and carry on with the remaining items.
    #[default]
    Continue,
    /// Stop the job at the first failure.
    Stop,
    /// Wait for a caller decision on a non-conflict failure.
    Ask,
}

/// What a permanent delete does with a read-only item. Independent of
/// [`ErrorPolicy`], the way [`ConflictPolicy`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum ReadOnlyPolicy {
    /// Park the job and wait for a [`Command::ResolveReadOnly`] answer.
    Ask,
    /// Clear the read-only flag and delete the item.
    Delete,
    /// Leave the item in place and carry on.
    Skip,
    /// Record the item as failed, as before read-only handling existed.
    #[default]
    Fail,
}

impl ReadOnlyPolicy {
    fn is_fail(&self) -> bool {
        *self == Self::Fail
    }
}

/// Where a job is in its life.
///
/// The two completed variants are separate on purpose: a caller that cannot
/// tell "finished" from "finished, having skipped four files it could not
/// read" will report success for both, and the second is the one a user needs
/// to hear about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum JobState {
    Queued,
    Running,
    Paused,
    AwaitingDecision,
    Completed,
    CompletedWithErrors,
    Failed,
    Cancelled,
}

impl JobState {
    /// True once the job will not change state again on its own.
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::CompletedWithErrors | Self::Failed | Self::Cancelled
        )
    }

    /// True for the one terminal state that means "nothing went wrong".
    ///
    /// The single place the clean/not-clean question is answered, so a caller
    /// cannot get it right for `Completed` and wrong for
    /// [`Self::CompletedWithErrors`] by writing the match itself.
    ///
    /// This is the question about the *state alone*. A caller deciding whether
    /// to raise an alarm usually wants [`JobInfo::is_clean_outcome`] instead,
    /// which distinguishes a job that skipped items the caller asked it to
    /// skip from one that actually failed something — see that method for why
    /// both exist.
    pub fn is_clean_success(self) -> bool {
        matches!(self, Self::Completed)
    }
}

impl ConflictDecision {
    /// The policy that behaves the way this decision says.
    pub fn as_policy(self) -> ConflictPolicy {
        match self {
            Self::Overwrite => ConflictPolicy::Overwrite,
            Self::OverwriteOlder => ConflictPolicy::OverwriteOlder,
            Self::Skip => ConflictPolicy::Skip,
            Self::Rename => ConflictPolicy::Rename,
            Self::Fail => ConflictPolicy::Fail,
        }
    }
}

/// Optional overrides for a copy or move.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<TransferFilter>,
    /// None uses the saved default. Some(false) explicitly disables verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<bool>,
    /// Bytes per second. None means no per-job limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_limit: Option<u64>,
    /// None uses the saved `performance.write_mode` default. Some(true) enables
    /// direct new-file writes (ADR-0197); Some(false) forces staged safe writes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fast_write: Option<bool>,
}

impl TransferOptions {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

// Caps and pattern rules are enforced at submission (engine admission), which
// answers a typed `InvalidTransferPattern { field, index }`, not a decode error.
/// Three bounded lists of basename patterns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferFilter {
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub include: Vec<String>,
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub exclude_files: Vec<String>,
    #[serde(default)]
    #[schemars(length(max = 64))]
    pub exclude_folders: Vec<String>,
    #[serde(default)]
    pub match_case: bool,
}

impl TransferFilter {
    /// Whether the transfer requests any basename patterns.
    pub fn is_active(&self) -> bool {
        !(self.include.is_empty()
            && self.exclude_files.is_empty()
            && self.exclude_folders.is_empty())
    }
}

/// Filter counts report scan decisions, separately from skipped work and failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FilterCounts {
    pub files_excluded: u64,
    pub folders_pruned: u64,
    pub folders_not_created: u64,
}

impl FilterCounts {
    /// Whether the scan excluded any part of the selection.
    pub fn has_omissions(self) -> bool {
        self.files_excluded != 0 || self.folders_pruned != 0 || self.folders_not_created != 0
    }
}

/// Bounded transfer facts for queue entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<TransferFilter>,
    #[serde(default)]
    pub filter_matched_nothing: bool,
    #[serde(flatten)]
    pub progress: TransferCounts,
}

/// Copy and move outcomes available while running and after settlement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferCounts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_counts: Option<FilterCounts>,
    #[serde(default)]
    pub source_folders_kept: u64,
    #[serde(default)]
    pub verified_files: u64,
    #[serde(default)]
    pub verify_failed_files: u64,
}

/// What a caller is asking the queue to do.
///
/// One variant per thing a person can mean. A move's destination is a
/// *directory* to move into; a rename's is the new path itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum JobSubmission {
    CreateLinks {
        targets: Vec<VPathRepr>,
        destination: VPathRepr,
        args: CreateLinkArgs,
    },
    Copy {
        sources: Vec<VPathRepr>,
        destination: VPathRepr,
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
    },
    Move {
        sources: Vec<VPathRepr>,
        destination: VPathRepr,
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
    },
    /// Pack sources to an exact archive path.
    Pack {
        sources: Vec<VPathRepr>,
        destination: VPathRepr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encryption: Option<PackEncryption>,
        #[serde(default, skip_serializing)]
        #[schemars(with = "Option<String>")]
        password: Option<ArchivePasswordInput>,
        /// Store the files without compressing them (ZIP and TAR only).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_compression: bool,
    },
    /// Extract archives named by explicit paths.
    Unpack {
        sources: Vec<VPathRepr>,
        destination: VPathRepr,
        #[serde(default)]
        each_to_separate_subdir: bool,
        #[serde(default = "default_preserve_archive_paths")]
        preserve_paths: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<String>,
        /// None uses the saved `performance.write_mode` default; Some(true/false) overrides for this job.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fast_write: Option<bool>,
    },
    /// Verify the integrity of archives named by explicit paths.
    TestArchive {
        sources: Vec<VPathRepr>,
    },
    /// Copy one source to this exact path, with strict no-replace publication.
    CopyTo {
        source: VPathRepr,
        target: VPathRepr,
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
    },
    /// Move one source to this exact path, retaining the move operation kind.
    MoveTo {
        source: VPathRepr,
        target: VPathRepr,
        #[serde(default, skip_serializing_if = "TransferOptions::is_default")]
        options: TransferOptions,
    },
    Delete {
        targets: Vec<VPathRepr>,
        recursive: bool,
        /// Omitted means [`ReadOnlyPolicy::Fail`].
        #[serde(default, skip_serializing_if = "ReadOnlyPolicy::is_fail")]
        read_only: ReadOnlyPolicy,
    },
    Trash {
        targets: Vec<VPathRepr>,
    },
    Rename {
        from: VPathRepr,
        to: VPathRepr,
    },
    Mkdir {
        path: VPathRepr,
    },
    CreateFile {
        path: VPathRepr,
    },
}

const fn default_preserve_archive_paths() -> bool {
    true
}

/// How far a job has got. Four counters, no derived percentage: a frontend
/// that wants one can divide, and a wire that carried one would have to decide
/// what to report when the total is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct JobProgress {
    pub items_done: u64,
    pub items_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Planned byte work resolved by skipping; None for unavailable legacy facts.
    #[serde(default)]
    pub bytes_skipped: Option<u64>,
}

/// Facts captured for one side of a collision. None means unavailable.
/// Size describes a regular file's payload, never a directory tree or link target.
/// Modification time is signed Unix epoch seconds, as reported by the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CollisionFacts {
    pub kind: FileInformationKind,
    pub size: Option<u64>,
    pub modified: Option<i64>,
}

/// The collision a job is parked on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobConflict {
    /// The plan item's source path, when the action has one (copy/move).
    /// Absent for mkdir-style parks that have no source.
    pub source: Option<VPathRepr>,
    /// Where the job wanted to write.
    pub target: VPathRepr,
    /// Whether what is in the way is a directory — replacing a file and
    /// replacing a directory are not the same decision.
    pub existing_is_dir: bool,
    /// Its size, so a frontend can show what is about to be lost.
    pub existing_size: u64,
    /// Incoming item facts: source metadata, or known output facts for creation/pack.
    /// Absent on old records.
    #[serde(default)]
    pub incoming: Option<CollisionFacts>,
    /// Observed destination facts. Old records retain known regular-file size,
    /// with modification time unavailable.
    #[serde(default)]
    pub existing: Option<CollisionFacts>,
}

/// Everything a caller can learn about one job in a bounded payload.
///
/// Bounded is the point (ADR-0002): a job over a hundred thousand entries
/// answers this query with the same number of bytes as a job over one. The
/// failures themselves come through [`Query::JobErrors`], which is windowed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<ElevationAudit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferSummary>,
    pub id: JobId,
    /// A short label — `"copy"`, `"move"` — for a queue listing.
    pub verb: String,
    pub state: JobState,
    pub progress: JobProgress,
    /// Monotonic, bumped on every observable change. A consumer compares it
    /// with the last one it saw to know whether its view is stale — which is
    /// what makes a missed [`Event::JobUpdated`] recoverable.
    pub generation: u64,
    pub failure_count: u64,
    pub skipped: u64,
    pub parked_on: Option<JobConflict>,
    /// Current non-conflict question, distinct from the collision-only field.
    #[serde(default)]
    pub parked_failure: Option<JobFailure>,
    /// Producer-owned availability for the current question; None means no question.
    #[serde(default)]
    pub decisions: Option<ParkedDecisions>,
    /// Unanswered attempts are not finalized failures.
    #[serde(default)]
    pub pending_failure_count: u64,
    /// True when the job reopened from a journal and still needs
    /// [`Command::ResumeRecovered`] before a worker may start it.
    pub awaiting_resume: bool,
    /// Wall-clock milliseconds since the Unix epoch when this job settled —
    /// wire mirror of `quickthorn_ops::JobSummary::finish_time`. `None` for a job
    /// not yet terminal, and — the honest case History exists to render as
    /// "Time unavailable" rather than a guess — for a job recovered from a
    /// journal written before this field existed, which has no real finish
    /// moment to report.
    pub finish_time: Option<u64>,
    /// Missing parent directories recreated during a trash-restore job (bounded).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recreated_parents: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<OpKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PathDisplay>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<JobId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retried_as: Option<JobId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<RetryAvailability>,
}

/// Operation groups used by the History filter and job rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OpKind {
    Copy,
    Move,
    DeleteAndTrash,
    Rename,
    NewFolder,
    CreateLinks,
    Attributes,
    Archive,
    Other,
}

/// The first displayed path and the number of sources it represents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PathDisplay {
    pub path: String,
    pub count: u64,
}

/// Whether the engine has enough information to retry a job's failures.
///
/// For a multi-rename, `covered` is an upper bound until a dry run or retry
/// checks where each file is now: pairs whose file is gone are left out then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RetryAvailability {
    Available { covered: u64, total: u64 },
    Unavailable { reason: RetryRefusal },
}

/// Why the engine cannot retry the failed work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RetryRefusal {
    NotFinished,
    NotInHistory,
    NothingToRetry,
    DetailsUnavailable,
    Unsupported,
}

/// Which path of a finished job [`Command::RevealJobPath`] shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RevealWhich {
    /// The first source, in its folder.
    Source,
    /// The first source's counterpart in the folder the operation wrote to.
    Destination,
}

/// One input path or source/target pair that a retry would submit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RetryItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<VPathRepr>,
    pub target: VPathRepr,
}

/// Result of attempting to retry recorded failed work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RetryOutcome {
    Submitted {
        job: JobId,
        covered: u64,
        total: u64,
    },
    /// The rebuilt inputs, bounded by the journal's per-job failure cap.
    DryRun {
        items: Vec<RetryItem>,
        /// How many recorded failures the items cover — the count a
        /// submission would report. Fewer than `items` for a multi-rename
        /// that also finishes cycle partners no failure names.
        #[serde(default)]
        covered: u64,
    },
    Refused(RetryRefusal),
}

/// Display facts for a parked failure. Internal retry proofs and mutation
/// receipts remain in the engine and never grant frontend authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobFailure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<FailureElevation>,
    pub source: Option<VPathRepr>,
    pub target: VPathRepr,
    pub reason: String,
    pub origin: FailureOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ItemFailureKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FailureOrigin {
    Scan,
    Item,
}

/// A fresh confirmation probe and its accepted job, absent on typed refusal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferConfirmation {
    pub validation: TransferValidation,
    pub job: Option<JobId>,
}

impl JobInfo {
    /// True when this job finished and **nothing failed** — the question a
    /// frontend asks to decide between reporting success and reporting a
    /// problem.
    ///
    /// Deliberately distinct from [`JobState::is_clean_success`], and the two
    /// differ by one state on purpose. A job that only ever *skipped* items
    /// reports [`JobState::CompletedWithErrors`], because the engine refuses
    /// to let a caller confuse "finished" with "finished, having skipped four
    /// files it could not read". That is the right default for a job whose
    /// skips nobody asked for — but when the caller *chose* the
    /// [`ConflictPolicy::Skip`] policy, the skipping is the instruction, and
    /// treating it as a problem makes the policy unusable (`cp -n` does not
    /// fail either).
    ///
    /// So this asks "did anything **fail**", which the engine answers
    /// separately from "did anything skip" — [`Self::failure_count`] beside
    /// [`Self::skipped`] — precisely because they are different facts. A
    /// caller that wants to mention the skips reads `skipped`; a caller that
    /// wants to know whether to raise the alarm reads this.
    ///
    /// An inherent method, so it adds nothing to the serialized shape and no
    /// schema version moves. It lives here rather than in a frontend because
    /// `quickthorn-cli`'s foreground exit status and Phase 3B's queue UI ask the
    /// identical question, and a question answered twice is answered
    /// differently sooner or later — the same reasoning that put
    /// `is_clean_success` here.
    pub fn is_clean_outcome(&self) -> bool {
        StatusGroup::for_job(self.state, self.failure_count) == Some(StatusGroup::Completed)
    }
}

/// One item that did not succeed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobError {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elevation: Option<FailureElevation>,
    pub path: VPathRepr,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ItemFailureKind>,
}

/// Typed per-item failures reported alongside the human-readable reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ItemFailureKind {
    PrivilegeRequired,
    StaleLink,
    KindMismatch,
    LinkUnsupported,
    VerifyMismatch,
    VerifyUnreadable,
    MissingOrSpent,
    CrossVolume,
    OriginalVolumeUnavailable,
    Refused,
}

/// A bounded window over a job's recorded failures, with the total beside it
/// so a caller can page and still show a count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobErrorWindow {
    pub errors: Vec<JobError>,
    pub total: u64,
}

// ------------------------------------------------------- observation ---

/// Largest number of rows a single [`Query::QueueWindow`] or
/// [`Query::FileOutcomeWindow`] request may ask for. Mirrors
/// `quickthorn_ops::MAX_FILE_OUTCOME_WINDOW` (`quickthorn-core`'s dispatch tests assert
/// the two stay equal) — `quickthorn-api` depends on nothing internal (P2), so this
/// is a second constant rather than a re-export.
///
/// frontend-api spec: "Row windows SHALL require an explicit length capped
/// at 128 [and] reject oversize requests with typed errors" — the API layer
/// refuses a request over this bound before the engine is ever asked, rather
/// than silently clamping it down to what the engine would have returned
/// anyway ([`ApiErrorKind::WindowLenExceeded`]).
pub const MAX_ROW_WINDOW_LEN: u32 = 128;

/// Which paged queue view a caller wants from [`Query::QueueWindow`] — wire
/// mirror of `quickthorn_ops::QueueView`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum QueueView {
    /// Every non-terminal job.
    Active,
    /// Every terminal job.
    History,
}

/// Criteria for History, applied together. An empty kind set matches every kind.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct HistoryFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<OpKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum StatusGroup {
    Problems,
    Completed,
    Cancelled,
}

impl StatusGroup {
    /// Classify a queue row. Skipped items alone are a clean finish.
    pub fn for_job(state: JobState, failure_count: u64) -> Option<Self> {
        match state {
            JobState::Failed => Some(Self::Problems),
            JobState::CompletedWithErrors if failure_count != 0 => Some(Self::Problems),
            JobState::Completed | JobState::CompletedWithErrors => Some(Self::Completed),
            JobState::Cancelled => Some(Self::Cancelled),
            JobState::Queued
            | JobState::Running
            | JobState::Paused
            | JobState::AwaitingDecision => None,
        }
    }
}

/// Status counts for the current kind and path filters, before applying status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct HistoryCounts {
    pub problems: u64,
    pub completed: u64,
    pub cancelled: u64,
}

/// One page of a [`QueueView`] — wire mirror of `quickthorn_ops::QueueWindow`.
/// Answers [`Query::QueueWindow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QueueWindow {
    pub jobs: Vec<JobInfo>,
    /// This view's own total — never the other view's, never a blended
    /// figure.
    pub total: u64,
    /// Snapshot of the same ordering counter [`QueueSummary::order_generation`]
    /// reports; a caller comparing the two knows whether its page and its
    /// summary describe the same membership/order.
    pub order_generation: u64,
    /// Present for History, including an empty History window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<HistoryCounts>,
}

/// One count per [`JobState`] variant, across every job the engine holds —
/// wire mirror of `quickthorn_ops::QueueStateCounts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct QueueStateCounts {
    pub queued: u64,
    pub running: u64,
    pub paused: u64,
    pub awaiting_decision: u64,
    pub completed: u64,
    pub completed_with_errors: u64,
    pub failed: u64,
    pub cancelled: u64,
}

/// A fixed-size digest of the whole queue — wire mirror of
/// `quickthorn_ops::QueueSummary`. Answers [`Query::QueueSummary`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QueueSummary {
    pub counts: QueueStateCounts,
    pub active_total: u64,
    pub history_total: u64,
    /// At most two job ids that need a look. See `quickthorn_ops::QueueSummary`'s
    /// doc comment for the exact priority.
    pub featured: Vec<JobId>,
    /// Every terminal job with unreviewed issues, unbounded by `featured`'s
    /// two-id cap — wire mirror of `quickthorn_ops::QueueSummary::unreviewed_issue_total`.
    /// The header's attention count is this plus `counts.awaiting_decision`;
    /// `featured` alone undercounts past two.
    pub unreviewed_issue_total: u64,
    pub order_generation: u64,
}

/// A bounded description of how many paths a request named, plus one
/// representative — wire mirror of `quickthorn_ops::SourceSummary`. Never the
/// whole source list (frontend-api spec: "Payloads SHALL not contain whole
/// plans, recursive file trees or credentials"). No `Default`, unlike
/// `quickthorn_ops::SourceSummary` — `representative` is a [`VPathRepr`] here, not
/// a bare `String`, and there is no meaningful default path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SourceSummary {
    pub count: u64,
    pub representative: VPathRepr,
}

/// What an accepted operation *is* — wire mirror of `quickthorn_ops::RouteSummary`.
/// Paths are [`VPathRepr`], exactly like every other wire path (`Command`'s
/// `Navigate`/`SubmitJob` and this crate's other typed paths).
///
/// `VPath::display()` cannot leak a credential here: a virtual path is a
/// plain segment list with no scheme/host/credential fields of its own.
/// SFTP mounts a caller-chosen root that embeds the *username* only (never
/// the password — see `quickthorn_core::locations::sftp_mount_root`), already sent
/// unredacted through `Query::Locations`' `LocationInfo::root`/`id` today, so
/// carrying it here too introduces nothing new; the password itself lives
/// only in `SftpConnectOptions`, which `Debug`-redacts it and never touches a
/// `VPath` at all. OS-mounted SMB shares (GVfs) resolve to a local share
/// directory named from the share label, with credentials handled by the
/// platform keyring off-path. Existing location-identity rules, not a new
/// redaction scheme (`design.md` decision 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum RouteSummary {
    /// `Copy`, `Move`, `Pack`.
    Transfer {
        sources: SourceSummary,
        destination: VPathRepr,
    },
    /// `Rename`.
    Rename { from: VPathRepr, to: VPathRepr },
    /// `MultiRename`.
    MultiRename {
        pairs: SourceSummary,
        representative_to: VPathRepr,
    },
    /// `Delete`, `Trash`.
    Remove { targets: SourceSummary },
    /// `ChangeAttributes`.
    Modify { targets: SourceSummary },
    /// `Mkdir`, `CreateFile`.
    Create { path: VPathRepr },
    /// `Undo`.
    Undo { source_job: JobId },
    /// `Redo`: applies the undone step of `source_job` again.
    Redo { source_job: JobId },
}

/// Execution's sub-phases — wire mirror of `quickthorn_ops::Phase`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Phase {
    AwaitingApproval,
    Preparing,
    Transferring,
    Finalizing,
    Settled,
}

/// Whether a job's progress counts bytes or items — wire mirror of
/// `quickthorn_ops::WorkUnit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WorkUnit {
    Bytes,
    Items,
}

/// Where a provider-owned recovery attempt is right now — wire mirror of
/// `quickthorn_vfs::ProviderRecoveryStage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProviderRecoveryStage {
    Reconnecting,
    Waiting,
}

/// Bounded, read-only reference to a live provider retry a job's execution
/// is genuinely blocked on — wire mirror of `quickthorn_vfs::ProviderRecoveryRef`.
/// Carries only an id, a generation, a stage and a duration: never a host,
/// credential or any other secret (`frontend-api` spec: "omit secrets").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProviderRecoveryRef {
    pub attempt_id: u64,
    pub generation: u64,
    pub stage: ProviderRecoveryStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_retry_in_ms: Option<u64>,
}

/// A total that can be honestly unknown — wire mirror of
/// `quickthorn_ops::WorkTotal`. `Unknown` is not zero (see that type's own doc
/// comment); this is exactly why it is its own variant rather than an
/// `Option<u64>` that could be misread as "zero total known".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum WorkTotal {
    Known(u64),
    Unknown,
}

/// Identity, size and transfer progress of the item a job is executing right
/// now — wire mirror of `quickthorn_ops::CurrentItem`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CurrentItem {
    pub path: VPathRepr,
    pub total: WorkTotal,
    pub transferred: WorkTotal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<VerificationProgress>,
}

/// Bytes read back from the staged destination during verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VerificationProgress {
    pub bytes_read: u64,
    pub total_bytes: u64,
}

/// File outcomes, counted separately from plan-item counters — wire mirror
/// of `quickthorn_ops::FileOutcomes`.
///
/// # Only safe to read alongside [`Observation::total`] and [`Observation::phase`]
/// This type is never served on its own — [`Query::TransferDetail`] answers
/// with the whole [`Observation`], never a bare `FileOutcomes`, so this
/// coupling holds by construction (see `quickthorn_ops::FileOutcomes`'s own doc
/// comment for why reading it apart from `total`/`phase` is unsafe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct FileOutcomes {
    pub succeeded: u64,
    pub skipped: u64,
    pub failed: u64,
    pub pending: u64,
    /// Whether `succeeded`/`skipped`/`failed` are a real split, or an
    /// honest zero standing in for "unknown" — see
    /// `quickthorn_ops::FileOutcomes::split_known`'s own doc comment. A bare `0`
    /// here would read as "no files succeeded", which is exactly the
    /// fabricated success/failure state this field exists to prevent.
    pub split_known: bool,
}

/// Elapsed time since a job's execution first started in this process — wire
/// mirror of `quickthorn_ops::ElapsedTime`.
///
/// `std::time::Duration` derives an awkward `{"secs": u64, "nanos": u32}`
/// object through `schemars` (checked against this workspace's pinned
/// `schemars 0.8.22`: `json_schema_impls::time::impl JsonSchema for
/// Duration`) — two required fields instead of one plain number, ambiguous
/// for a TypeScript consumer expecting a duration. This carries a plain
/// millisecond count instead, with the unit named directly in the variant
/// rather than left to be inferred from a bare integer field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ElapsedTime {
    /// Not yet known — e.g. a job recovered from the journal that has not
    /// resumed running in this process yet. Not a fabricated zero.
    Unavailable,
    KnownMs(u64),
}

/// Elapsed/rate/ETA facts computed at read time — wire mirror of
/// `quickthorn_ops::Timing`. `eta_ms` is milliseconds for the same reason
/// [`ElapsedTime`] avoids `Duration` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Timing {
    pub elapsed: ElapsedTime,
    pub rate_bytes_per_sec: Option<u64>,
    pub eta_ms: Option<u64>,
    #[serde(default)]
    pub rate_files_per_sec: Option<u64>,
}

/// The engine-owned observation snapshot: route, phase and work-total facts
/// about one job — wire mirror of `quickthorn_ops::Observation`. Answers
/// [`Query::TransferDetail`].
///
/// An unknown job is refused with [`ApiErrorKind::UnknownJob`] rather than
/// answered here as `None`/absent: unlike [`Query::Job`] (whose
/// [`QueryResult::Job`] is an `Option` because "gone since I last looked" is
/// an ordinary, expected outcome of polling), a caller only ever asks this
/// query about a job it already knows exists — from [`Query::QueueWindow`]/
/// [`Query::QueueSummary`]/[`Query::Jobs`] — so a job this cannot find means
/// the caller's own state is stale, which is a refusal to re-anchor from,
/// not a fact to render.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Observation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferCounts>,
    /// Integrity results for a `TestArchive` job. During verification these
    /// counts cover the archives completed so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_test: Option<ArchiveTestSummary>,
    /// Configured and effective transfer budgets, in bytes per second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_speed_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_speed_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_speed_limit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_for_speed_limit: Option<bool>,
    pub route: RouteSummary,
    pub phase: Phase,
    pub unit: WorkUnit,
    pub total: WorkTotal,
    pub current_item: Option<CurrentItem>,
    pub file_outcomes: FileOutcomes,
    pub timing: Timing,
    /// A bounded reference to the provider-owned recovery attempt this
    /// job's execution is genuinely blocked on right now — wire mirror of
    /// `quickthorn_ops::Observation::waiting`. `None` whenever `phase` is not
    /// [`Phase::Transferring`] or the provider is not currently retrying;
    /// never fabricated, never set by a timer (`operation-engine` spec:
    /// "Operations SHALL expose bounded references to a provider-owned
    /// recovery attempt when their execution is actually waiting on it").
    /// Additive field (task 3.5, `workspace-network-recovery`): existing
    /// consumers that do not read it are unaffected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<ProviderRecoveryRef>,
    /// The same authoritative counter [`JobInfo::generation`] reports for
    /// this job, sourced from `quickthorn_ops::Observation::generation` — the
    /// identical field `JobSummary::generation` (which `JobInfo::generation`
    /// mirrors) is read from, at the same moment. A caller reading both a
    /// queue row and this snapshot for the same job compares the two
    /// generations to know whether they describe the same state, and
    /// discards a reply whose generation is older than one it already holds
    /// instead of mixing an out-of-order snapshot into a newer view (task
    /// 3.2, `workspace-operations-redesign`).
    pub generation: u64,
}

/// How one settled file-shaped item's row came out — wire mirror of
/// `quickthorn_ops::FileOutcomeResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileOutcomeResult {
    Succeeded,
    Skipped,
    SkippedEncrypted,
    Failed,
    #[serde(rename = "verified")]
    Verified,
    #[serde(rename = "verify_failed")]
    VerifyFailed,
}

/// One row of a [`FileOutcomeWindow`] — wire mirror of
/// `quickthorn_ops::FileOutcomeRow`. `Expired` is a deliberate third state: a
/// position whose detail is no longer retained is never relabeled as
/// `Pending` or a fabricated `Settled` result (frontend-api spec: "Missing
/// history remains distinguishable").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FileOutcomeRow {
    /// Not yet reached. `total` is the item's own plan-time size — wire
    /// mirror of `quickthorn_ops::FileOutcomeRow::Pending`'s own doc comment
    /// (task 9.3, `workspace-operations-redesign`), including its
    /// [`WorkTotal::Unknown`] case: an item whose size the plan never learned
    /// (a trash item, whose scan keeps no size) reports unknown rather than a
    /// `0` that would state a real file is empty. Never the live
    /// [`CurrentItem`] value either, not even for the one pending row that
    /// happens to be in flight right now — that is a separate field on
    /// [`Observation`], read alongside this row by path, not folded into it.
    Pending { path: VPathRepr, total: WorkTotal },
    /// Settled, with its retained detail, including what this row's own
    /// item actually transferred and its total — wire mirror of
    /// `quickthorn_ops::FileOutcomeRow::Settled`'s own doc comment, which carries
    /// the full reasoning. `transferred` is only ever a measured amount, so
    /// it is [`WorkTotal::Unknown`] wherever no measurement of *this row's*
    /// item exists: a failed item (bytes may have streamed, but a failed
    /// publish is atomic, so nothing was transferred), an action with no byte
    /// stream at all (rename, delete, trash), and a multi-member pack row
    /// (the sink reports one aggregate across the batch and never splits it
    /// per member). A skipped row's `Known(0)` is the one real zero: it was
    /// never attempted.
    Settled {
        path: VPathRepr,
        result: FileOutcomeResult,
        transferred: WorkTotal,
        total: WorkTotal,
    },
    /// The staged destination is being read back before publication.
    #[serde(rename = "verifying")]
    Verifying {
        path: VPathRepr,
        readback: VerificationProgress,
    },
    /// A settled position whose row detail is no longer retained — evicted,
    /// or (for a job recovered from the journal) never captured in this
    /// process at all. Carries no bytes either: an evicted row has no
    /// retained detail to report.
    Expired,
}

/// A bounded page over one job's file outcomes — wire mirror of
/// `quickthorn_ops::FileOutcomeWindow`. Answers [`Query::FileOutcomeWindow`].
/// `len` is capped at [`MAX_ROW_WINDOW_LEN`], same as [`QueueWindow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileOutcomeWindow {
    pub rows: Vec<FileOutcomeRow>,
    /// Every file-shaped item this job knows about, settled or pending.
    pub total: u64,
    /// The first file-index position this call could answer with settled
    /// detail rather than [`FileOutcomeRow::Expired`].
    pub retained_from: u64,
    pub generation: u64,
}

// -------------------------------------------------------------- settings ---

/// Theme selection carried by [`UiSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::ThemeChoice` — see [`SortKey`]'s doc
/// comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`system`, `dark`,
/// `light`, `night-quickthorn`), so the wire and a hand-edited `settings.toml`
/// agree on the vocabulary.
///
/// [`Command::UpdateSettings`] deliberately carries the theme as a plain
/// `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    /// Follow the OS light/dark preference.
    System,
    /// Always dark.
    Dark,
    /// Always light.
    Light,
    /// Quickthorn's signature near-black theme.
    NightQuickthorn,
}

/// The `[ui]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UiSettingsSnapshot {
    /// Which folder tree panels are shown beside the panes.
    #[serde(default)]
    pub folder_tree: FolderTreeLayout,
    /// Which menu opens on a plain right-click in the desktop file panes
    /// (`quickthorn` = Quickthorn's menu, `system` = Windows Explorer menu with Quickthorn items).
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub context_menu: ContextMenuMode,
    /// Where the mouse's back button goes in the desktop panes (`previous` =
    /// the folder shown before, `parent` = one folder up).
    #[serde(default)]
    pub mouse_back_button: MouseBackButton,
    /// Right-click marks files and holding the button opens the menu, as in
    /// Total Commander (desktop panes only).
    #[serde(default)]
    pub right_click_selects: bool,
    /// Show file sizes in full bytes instead of rounded KB/MB/GB (desktop panes only).
    #[serde(default)]
    pub exact_sizes: bool,
    /// How dates look: `standard`, or a pattern such as `DD.MM.YYYY`.
    #[serde(default = "default_date_format")]
    pub date_format: String,
    /// The clock used for every time of day; default `24h`.
    #[serde(default)]
    pub time_format: TimeFormat,
    /// Show folder names in square brackets (desktop panes only).
    #[serde(default)]
    pub folder_brackets: bool,
    /// Ask before dropped files are copied or moved (desktop panes only).
    #[serde(default)]
    pub confirm_drop: bool,
    /// Escape and a click on empty space keep the marked files (desktop panes only).
    #[serde(default)]
    pub keep_marks: bool,
    /// Renaming in the list starts with the extension selected too (desktop panes only).
    #[serde(default)]
    pub rename_selects_extension: bool,
    /// Whether the command dock is shown by default.
    #[serde(default = "default_command_dock_visibility")]
    pub command_dock: bool,
    pub theme: ThemeChoice,
    /// Workspace style, Standard or Modern. Default `standard`.
    #[serde(default)]
    pub background: BackgroundChoice,
    /// Accent color: a preset name or a lowercase `#rrggbb`; default `brass`.
    #[serde(default = "default_accent")]
    pub accent: String,
    /// The theme `system` uses on a dark device; default `dark`.
    #[serde(default)]
    pub system_dark_theme: SystemDarkTheme,
    /// The stored accent resolved for the stored background, per theme.
    /// Absent only in snapshots from before accents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_colors: Option<AccentPalettes>,
    /// Set once the first-run keymap intro has been dismissed.
    pub first_run_seen: bool,
    /// Left pane's share of the dual-pane layout (25..=75).
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default = "default_pane_split_percent")]
    pub pane_split_percent: u8,
    /// Hide the bottom function-key bar; default `false` (bar visible).
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub fn_bar_hidden: bool,
    /// Row-density selection; default `default` (the shipped 33px grid).
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub density: DensityChoice,
    /// Row-icon size; default `medium`. Independent of [`Self::density`].
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub icon_size: IconSizeChoice,
    /// Active row indicator (cursor) style; default `outline`.
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub cursor_style: CursorStyleChoice,
    /// Selected row visual style; default `fill`.
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default)]
    pub selection_style: SelectionStyleChoice,
    /// Selected row fill opacity in percent (`15..=100`); default `100`.
    ///
    /// Defaulting this additive field keeps older serialized snapshots valid
    /// input while every newly produced snapshot still carries the value.
    #[serde(default = "default_selection_opacity")]
    pub selection_opacity: u8,
    /// Highlight the file row under the mouse pointer; default `true`.
    #[serde(default = "default_enabled")]
    pub row_hover: bool,
    /// Tint colour for hovered file rows when `row_hover` is `true`; default `subtle`.
    #[serde(default)]
    pub row_hover_color: RowHoverColorChoice,
    /// File and folder artwork in desktop panes.
    #[serde(default)]
    pub file_icon_set: IconSet,
    /// Desktop toolbar artwork.
    #[serde(default)]
    pub toolbar_icon_set: IconSet,
    /// Empty for the set default, otherwise a six-digit RGB color.
    #[serde(default)]
    pub folder_color: String,
    /// Keep eligible local application icons.
    #[serde(default = "default_enabled")]
    pub native_app_icons: bool,
    /// Imported file role to bounded SVG path data.
    #[serde(default)]
    pub icon_pack: std::collections::BTreeMap<String, String>,
    /// Listing column widths the user dragged; absent until the first resize
    /// (frontend defaults apply). Additive and defaulted like the fields above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_widths: Option<ColumnWidths>,
    /// Ordered list of pinned command / user-command IDs on the toolbar (`[ui] pinned_commands`).
    #[serde(default)]
    pub pinned_commands: Vec<String>,
    /// Choose folder layouts by name on navigation. Off by default.
    #[serde(default)]
    pub auto_view: bool,
    /// Thumbnail edge preset for Thumbnails view; default `medium`.
    #[serde(default)]
    pub thumbnail_size: ThumbnailSize,
    /// In-memory thumbnail cache cap in MiB (`8..=1024`); default `64`.
    #[serde(default = "default_thumbnail_cache_max_mb")]
    pub thumbnail_cache_max_mb: u32,
    /// Column set a new tab starts with; default `default`.
    #[serde(default)]
    pub default_column_set: ColumnSetId,
}

fn default_thumbnail_cache_max_mb() -> u32 {
    64
}

/// Desktop artwork family. Imported packs cover file roles only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum IconSet {
    #[default]
    Outline,
    Linea,
    Offset,
    Prism,
    Solid,
    System,
    Imported,
}

impl IconSet {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Linea => "linea",
            Self::Offset => "offset",
            Self::Prism => "prism",
            Self::Solid => "solid",
            Self::System => "system",
            Self::Imported => "imported",
        }
    }
}

/// Tint colour for hovered file rows in the desktop panes (`[ui] row_hover_color`).
///
/// Every choice stays visually distinct from both the active cursor row (brass)
/// and marked rows (blue).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RowHoverColorChoice {
    /// Quiet neutral surface lift (default).
    #[default]
    Subtle,
    /// Soft teal tint.
    Teal,
    /// Soft green tint.
    Green,
    /// Soft purple tint.
    Purple,
    /// Soft rose tint.
    Rose,
}

impl RowHoverColorChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subtle => "subtle",
            Self::Teal => "teal",
            Self::Green => "green",
            Self::Purple => "purple",
            Self::Rose => "rose",
        }
    }
}

/// The workspace style (`[ui] background`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundChoice {
    /// Original theme family (default).
    #[default]
    Standard,
    /// Porcelain, Carbon and Harbor.
    #[serde(alias = "soft")]
    Modern,
}

impl BackgroundChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Modern => "modern",
        }
    }
}

/// The clock used for times of day (`[ui] time_format`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum TimeFormat {
    #[default]
    #[serde(rename = "24h")]
    Hours24,
    #[serde(rename = "12h")]
    Hours12,
}

impl TimeFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hours24 => "24h",
            Self::Hours12 => "12h",
        }
    }
}

/// The theme System uses when the device is dark (`[ui] system_dark_theme`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SystemDarkTheme {
    #[default]
    Dark,
    NightQuickthorn,
}

impl SystemDarkTheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::NightQuickthorn => "night-quickthorn",
        }
    }
}

/// How core changed a custom accent to keep it readable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AccentAdjustment {
    #[default]
    None,
    Lighter,
    Darker,
}

/// An accent resolved for one theme and background. Colors are `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccentRoles {
    /// The accent as text or a fill.
    pub accent: String,
    pub accent_hover: String,
    /// Text on an accent fill.
    pub accent_ink: String,
    /// The edge of the active pane and tab.
    pub accent_edge: String,
    pub cursor_outline: String,
    /// The fill of the current row.
    pub cursor_bg: String,
    pub adjustment: AccentAdjustment,
    /// The markers may be hard to tell from the selection color.
    pub close_to_selection: bool,
    /// The markers may be read as a warning or an error.
    pub close_to_warning: bool,
}

/// One accent resolved for each explicit theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AccentPalettes {
    pub light: AccentRoles,
    pub dark: AccentRoles,
    pub night_quickthorn: AccentRoles,
}

fn default_accent() -> String {
    "brass".to_owned()
}

fn default_date_format() -> String {
    "standard".to_owned()
}

/// Which menu opens on a plain right-click in the desktop file panes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContextMenuMode {
    /// Quickthorn's own fast context menu (default). Shift+Right-click opens Explorer on Windows.
    #[default]
    Quickthorn,
    /// Windows Explorer's native context menu with quick Quickthorn actions at the top.
    /// Shift+Right-click opens Quickthorn's menu. Ignored on macOS/Linux (Quickthorn's menu is used).
    System,
}

impl ContextMenuMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quickthorn => "quickthorn",
            Self::System => "system",
        }
    }
}

/// Where the back button on the side of the mouse goes in the desktop panes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MouseBackButton {
    /// The folder shown before this one (`nav.history_back`, default).
    #[default]
    Previous,
    /// One folder up (`nav.parent`).
    Parent,
}

impl MouseBackButton {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Previous => "previous",
            Self::Parent => "parent",
        }
    }
}

/// Placement of the persistent folder tree panels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FolderTreeLayout {
    #[default]
    Off,
    Shared,
    PerPane,
}

impl FolderTreeLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Shared => "shared",
            Self::PerPane => "per_pane",
        }
    }
}

fn default_command_dock_visibility() -> bool {
    true
}

fn default_pane_split_percent() -> u8 {
    50
}

fn default_selection_opacity() -> u8 {
    100
}

fn default_enabled() -> bool {
    true
}

/// The listing's resizable column widths, in CSS pixels (UX-23).
///
/// Name takes whatever the row has left, so it has no stored width. One
/// set of widths serves both panes, as one `pane_split_percent` serves the
/// pair. Absent from [`UiSettingsSnapshot`] until the user first resizes a
/// column: until then the frontend keeps its own width-adaptive defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnWidths {
    /// Ext column width.
    pub ext: u16,
    /// Size column width.
    pub size: u16,
    /// Modified column width.
    pub modified: u16,
}

/// Row-density selection carried by [`UiSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::DensityChoice` — see [`SortKey`]'s doc
/// comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`compact`, `default`,
/// `comfortable`).
///
/// [`Command::UpdateSettings`] deliberately carries the density as a plain
/// `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DensityChoice {
    /// 27px rows — the most listing per screen.
    Compact,
    /// The shipped 33px row grid.
    #[default]
    Default,
    /// 39px rows — touchpads, presentations, tired eyes.
    Comfortable,
}

/// Row-icon size carried by [`UiSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::IconSizeChoice` — see [`SortKey`]'s doc
/// comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`small`, `medium`,
/// `large`).
///
/// [`Command::UpdateSettings`] deliberately carries the icon size as a plain
/// `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum IconSizeChoice {
    /// The smallest legible mark — the most listing per screen.
    Small,
    /// The shipped size, matching what the default row density has always
    /// drawn.
    #[default]
    Medium,
    /// A large icon, clamped by the row box on compact rows.
    Large,
}

/// Active row indicator (cursor) style carried by [`UiSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::CursorStyleChoice` — see [`SortKey`]'s doc
/// comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`outline`, `thin`, `bar`,
/// `underline`).
///
/// [`Command::UpdateSettings`] deliberately carries the cursor style as a plain
/// `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CursorStyleChoice {
    /// The shipped 2px full-row outline.
    #[default]
    Outline,
    /// A lighter 1px full-row outline.
    Thin,
    /// A left-edge accent bar with a subtle row tint when unselected.
    Bar,
    /// A minimal bottom accent underline.
    Underline,
}

/// Selected row visual style carried by [`UiSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::SelectionStyleChoice` — see [`SortKey`]'s
/// doc comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`fill`, `square`, `bar`,
/// `minimal`).
///
/// [`Command::UpdateSettings`] deliberately carries the selection style as a
/// plain `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionStyleChoice {
    /// Rounded block fill with joined corners across adjacent selected rows.
    #[default]
    Fill,
    /// Crisp square-cornered block fill with no rounding.
    Square,
    /// Soft tinted fill with a left-edge selection accent bar.
    Bar,
    /// Minimal highlighted text and checked box without a background fill.
    Minimal,
}

/// Keymap preset selection carried by [`KeymapSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::KeymapPreset` — see [`SortKey`]'s doc
/// comment for why this is a distinct type rather than a shared one.
/// Serialized with the settings file's own spelling (`quickthorn-default`,
/// `vanilla-tc`).
///
/// [`Command::UpdateSettings`] deliberately carries `preset` as a plain
/// `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeymapPreset {
    /// Quickthorn's own default bindings.
    QuickthornDefault,
    /// Total-Commander-style bindings.
    VanillaTc,
}

/// The `[keymap]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KeymapSettingsSnapshot {
    pub preset: KeymapPreset,
    #[serde(default)]
    pub quick_search: QuickSearchMode,
}

/// Which typing gesture starts filename quick search in a file list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuickSearchMode {
    #[default]
    Typing,
    CtrlAlt,
    Off,
    /// Plain typing goes to the command line, as in Total Commander.
    CommandLine,
}

/// One file tab's filename-search feedback. Prefixes contain at most 256 bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct QuickSearchStatus {
    pub prefix: String,
    pub matched: bool,
}

/// Core revisions acknowledge input; these facts never authorize a file action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectionWindowContext {
    pub revision: u64,
    pub context_revision: u64,
    pub range: Option<SelectionRangeWindow>,
}

/// The active keyboard gesture's original baseline, aligned with WindowResult.rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectionRangeWindow {
    pub anchor_index: u64,
    pub additive: bool,
    pub baseline_selected: Vec<bool>,
}

/// Editing and match cycling for `cursor.quick_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuickSearchArgs {
    pub action: QuickSearchAction,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub pane: Option<PaneSide>,
    #[serde(default)]
    pub tab: Option<TabId>,
    #[serde(default)]
    pub source_id: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuickSearchAction {
    Text,
    Backspace,
    Clear,
    Next,
    Previous,
}

/// One per-extension F4 editor rule under `[[tools.editor_rules]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditorRuleSnapshot {
    /// Normalized lowercase extensions without leading dots (e.g. `["rs", "toml"]`).
    pub extensions: Vec<String>,
    /// External editor command (executable path/name plus optional fixed arguments).
    pub editor: String,
}

/// Boxed fields of `UpdateSettings`, flattened into the command on the wire.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SettingsUpdateExtras {
    /// Default right-click context menu (`quickthorn` or `system`). Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_menu: Option<String>,
    /// Where the mouse's back button goes (`previous` or `parent`). Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse_back_button: Option<String>,
    /// Right-click marks files and holding the button opens the menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_click_selects: Option<bool>,
    /// Show file sizes in full bytes instead of rounded KB/MB/GB (desktop panes only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact_sizes: Option<bool>,
    /// `[ui] date_format` — `standard` or a pattern such as `DD.MM.YYYY`. Core validates the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_format: Option<String>,
    /// `[ui] time_format` — `24h | 12h`. Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_format: Option<String>,
    /// Show folder names in square brackets (desktop panes only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_brackets: Option<bool>,
    /// Ask before dropped files are copied or moved (desktop panes only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_drop: Option<bool>,
    /// Escape and a click on empty space keep the marked files (desktop panes only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_marks: Option<bool>,
    /// Renaming in the list starts with the extension selected too (desktop panes only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rename_selects_extension: Option<bool>,
    /// Enable or disable external VCS quick actions (`[vcs] quick_actions`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcs_quick_actions: Option<bool>,
    /// Show or hide the mouse hover highlight on file rows (`[ui] row_hover`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_hover: Option<bool>,
    /// Tint colour for hovered file rows (`subtle | teal | green | purple | rose`). Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_hover_color: Option<String>,
    /// `[ui] background` — `standard | modern`. Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// `[ui] accent` — a preset name or `#rrggbb`. Core validates the value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// `[ui] system_dark_theme` — `dark | night-quickthorn`. Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_dark_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_icon_set: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolbar_icon_set: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_app_icons: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_pack: Option<std::collections::BTreeMap<String, String>>,
    /// Use automatic folder layouts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_view: Option<bool>,
    /// `[ui] thumbnail_size` — `small | medium | large`. Core validates the choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_size: Option<String>,
    /// `[ui] thumbnail_cache_max_mb` — `8..=1024`. Signed so out-of-range
    /// values earn a typed range error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_cache_max_mb: Option<i64>,
    /// `[ui] default_column_set` — `default | media | permissions | git`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_column_set: Option<String>,
    /// Archive password retention. Core validates the input and names the allowed choices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_passwords: Option<String>,
    /// `[performance]` speed-vs-reliability choices (ADR-0197).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<PerformanceSettingsUpdate>,
    /// `[clipboard]` privacy choices for what the desktop app copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<ClipboardSettingsUpdate>,
    /// `[updates]` news about new versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updates: Option<UpdatesSettingsUpdate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferSettingsUpdate>,
    /// `[ops]` undo stack limits. Lowering one drops the oldest undo steps
    /// at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ops: Option<OpsSettingsUpdate>,
    #[serde(flatten)]
    pub cmdline: CmdlineSettingsUpdate,
    /// Omit to keep the current template, send null to clear it.
    #[serde(
        default,
        deserialize_with = "present_editor_line_args",
        skip_serializing_if = "Option::is_none"
    )]
    pub editor_line_args: Option<Option<Vec<String>>>,
    /// Omit to keep the current mode. Core validates `prompt` or `auto`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_edit_sync_mode: Option<String>,
    /// Omit to keep the current byte cap. Signed so core can reject non-positive values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_edit_max_bytes: Option<i64>,
}

fn present_editor_line_args<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<Vec<String>>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

/// A partial update to the transfer defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferSettingsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<bool>,
    /// Omit to keep the current value, send null to turn the limit off.
    #[serde(
        default,
        deserialize_with = "present_transfer_speed_limit",
        skip_serializing_if = "Option::is_none"
    )]
    pub speed_limit: Option<Option<u64>>,
}

fn present_transfer_speed_limit<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<u64>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

/// When to write a changed remote or archive file back to its source.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RemoteEditSyncMode {
    /// Ask for confirmation before writing back.
    #[default]
    Prompt,
    /// Write back automatically when the source has not changed.
    Auto,
}

/// Default maximum size of a file staged for remote or archive editing (64 MiB).
pub const DEFAULT_REMOTE_EDIT_MAX_BYTES: u64 = 64 * 1024 * 1024;

fn default_remote_edit_max_bytes() -> u64 {
    DEFAULT_REMOTE_EDIT_MAX_BYTES
}

/// The `[tools]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ToolsSettingsSnapshot {
    /// Shell program path or name. Absent means automatic resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// External terminal executable path or name. Absent means automatic resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    /// External editor executable path/name plus optional fixed arguments; empty
    /// means automatic resolution through `VISUAL`, `EDITOR`, then the
    /// supported platform default.
    pub editor: String,
    /// Ordered per-extension overrides evaluated before the default `editor`.
    #[serde(default)]
    pub editor_rules: Vec<EditorRuleSnapshot>,
    /// Argument templates for opening a file at a known line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_line_args: Option<Vec<String>>,
    /// Launch the resolved F4 external editor automatically after `file.create`
    /// publishes cleanly (default `false`).
    #[serde(default)]
    pub open_created_file_in_editor: bool,
    /// When to ask before writing back a remote or archive edit (default `prompt`).
    #[serde(default)]
    pub remote_edit_sync_mode: RemoteEditSyncMode,
    /// Maximum size of one staged file, in bytes (default 64 MiB).
    #[serde(default = "default_remote_edit_max_bytes")]
    pub remote_edit_max_bytes: u64,
}

/// Which configuration layer supplied a resolved external editor command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditorResolutionSource {
    Configured,
    Visual,
    Editor,
    PlatformDefault,
    None,
}

/// Status of validating an external editor command without spawning it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditorValidationStatus {
    Valid,
    Missing,
    Invalid,
    Unconfigured,
}

/// Validation result for one external editor command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditorValidationSnapshot {
    pub source: EditorResolutionSource,
    pub status: EditorValidationStatus,
    pub program: Option<String>,
    pub resolved_path: Option<String>,
    pub args: Vec<String>,
    pub message: String,
}

/// One installed editor discovered on this host via stat/`PATH` inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DetectedEditorSnapshot {
    pub id: String,
    pub name: String,
    pub command: String,
    pub program: String,
    pub args: Vec<String>,
}

/// Answers [`Query::EditorDiagnostics`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditorDiagnosticsSnapshot {
    pub detected: Vec<DetectedEditorSnapshot>,
    pub validation: EditorValidationSnapshot,
    #[serde(default)]
    pub rule_validations: Vec<EditorValidationSnapshot>,
}

/// Default file-viewer mode carried by [`ViewerSettingsSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::ViewerDefaultMode` — see [`SortKey`]'s
/// doc comment for why this is a distinct type rather than a shared one.
/// Deliberately narrower than the viewer's own runtime mode: an `Image`
/// variant exists there but not here — image is a detection outcome per
/// file, not a settable default.
///
/// [`Command::UpdateSettings`] deliberately carries `default_mode` as a
/// plain `String` instead — see that variant's doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ViewerDefaultMode {
    /// Detect text vs. binary/image per file.
    Auto,
    /// Always open as text.
    Text,
    /// Always open as hex.
    Hex,
}

/// The `[viewer]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewerSettingsSnapshot {
    pub default_mode: ViewerDefaultMode,
    pub wrap_f3: bool,
    pub wrap_quick_view: bool,
    pub maximized_f3: bool,
}

/// Where version-control status badges appear in a file pane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VcsBadgePosition {
    /// Own column on the far right (after Modified).
    #[default]
    Right,
    /// Fixed slot on the left, before the entry icon and name.
    Left,
}

impl VcsBadgePosition {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
        }
    }
}

/// External VCS provider targeted by a quick action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VcsQuickActionProvider {
    Git,
    Svn,
}

impl VcsQuickActionProvider {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Svn => "svn",
        }
    }
}

/// Supported external VCS quick actions (TortoiseGit / TortoiseSVN on Windows in Phase 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VcsQuickActionKind {
    Commit,
    Pull,
    Push,
    Update,
    Log,
    Diff,
    Revert,
    Fetch,
    Add,
    Lock,
    Unlock,
}

impl VcsQuickActionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Pull => "pull",
            Self::Push => "push",
            Self::Update => "update",
            Self::Log => "log",
            Self::Diff => "diff",
            Self::Revert => "revert",
            Self::Fetch => "fetch",
            Self::Add => "add",
            Self::Lock => "lock",
            Self::Unlock => "unlock",
        }
    }
}

/// Request payload for [`Command::RunVcsQuickAction`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VcsQuickActionRequest {
    pub provider: VcsQuickActionProvider,
    pub action: VcsQuickActionKind,
    /// Optional captured desktop context scope (row or folder background).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ContextScope>,
    /// Optional explicit native paths (used by `quickthorn-cli vcs run`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// When `true`, validate and return the resolved launch plan without spawning a process.
    #[serde(default)]
    pub dry_run: bool,
}

/// Resolved external VCS quick-action launch plan (returned on dry-run and after launch).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VcsQuickActionPlan {
    pub provider: VcsQuickActionProvider,
    pub action: VcsQuickActionKind,
    pub client: String,
    pub executable: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub targets: Vec<String>,
    pub uses_path_file: bool,
    pub dry_run: bool,
}

/// External VCS quick-actions setting and cached client detection state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VcsQuickActionsSettings {
    pub enabled: bool,
    pub git_client_installed: bool,
    pub svn_client_installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_unavailable_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub svn_unavailable_reason: Option<String>,
}

/// Working directory strategy for a user command (`commands.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UserCommandCwd {
    /// Run in the active pane's local OS directory (default).
    #[default]
    ActiveDir,
    /// Run in the inactive pane's local OS directory.
    InactiveDir,
    /// Run in a fixed explicit OS directory path.
    Explicit { path: String },
}

/// Execution mode for a user command (`commands.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserCommandRunMode {
    /// Spawn detached without a shell and without waiting for exit.
    #[default]
    Detached,
    /// Hand off to the user's configured external terminal (`TerminalLauncher`).
    Terminal,
    /// Spawn shell-free with captured stdout/stderr routed into the Command Dock run drawer.
    Capture,
}

impl UserCommandRunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Detached => "detached",
            Self::Terminal => "terminal",
            Self::Capture => "capture",
        }
    }
}

/// One user-owned command definition persisted in `commands.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UserCommandDefinition {
    pub id: String,
    pub title: String,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: UserCommandCwd,
    #[serde(default)]
    pub run_mode: UserCommandRunMode,
    #[serde(default)]
    pub confirm: bool,
}

/// Public snapshot of one saved user command (includes whether it is pinned on the toolbar).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UserCommandSnapshot {
    pub id: String,
    pub title: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: UserCommandCwd,
    pub run_mode: UserCommandRunMode,
    pub confirm: bool,
    pub pinned: bool,
}

/// Snapshot returned by `Query::UserCommands` and `Command::SaveUserCommands`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UserCommandsSnapshot {
    pub commands: Vec<UserCommandSnapshot>,
    /// Path to the user-owned `commands.toml` file when a config store is attached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Typed load diagnostic if `commands.toml` failed to parse or validate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_error: Option<String>,
}

/// Request payload for `Command::RunUserCommand`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UserCommandRunRequest {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ContextScope>,
    /// When `true`, resolve and validate without spawning any process or writing temp files.
    #[serde(default)]
    pub dry_run: bool,
    /// Must be `true` to execute a command whose definition sets `confirm = true`.
    #[serde(default)]
    pub confirmed: bool,
}

/// Resolved shell-free invocation plan for a user command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UserCommandRunPlan {
    pub id: String,
    pub title: String,
    pub program: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    pub run_mode: UserCommandRunMode,
    pub target_count: usize,
    pub uses_list_file: bool,
    pub dry_run: bool,
}

/// Typed outcome of `Command::RunUserCommand` / `user_command.run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UserCommandRunOutcome {
    /// Resolved without executing (`dry_run = true`).
    DryRun { plan: UserCommandRunPlan },
    /// `confirm = true` and `confirmed = false`: caller must show preview and re-submit with `confirmed = true`.
    ConfirmationRequired { plan: UserCommandRunPlan },
    /// Launched detached (`run_mode = "detached"`).
    LaunchedDetached { plan: UserCommandRunPlan },
    /// Handed off to the configured external terminal (`run_mode = "terminal"`).
    LaunchedTerminal { plan: UserCommandRunPlan },
    /// Spawned shell-free with captured output registered in Command Dock (`run_mode = "capture"`).
    StartedCapture {
        plan: UserCommandRunPlan,
        run_id: CmdlineRunId,
    },
}

/// The `[panel]` settings section, on the wire — part of [`SettingsSnapshot`].
///
/// `sort_key`/`sort_direction` reuse [`SortKey`]/[`SortDirection`] (the same
/// types [`Command::SetSort`] and [`WorkspaceSnapshot`]'s `TabSnapshot` use)
/// rather than introducing a third wire-level sort pair.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PanelSettingsSnapshot {
    pub show_hidden: bool,
    pub sort_key: SortKey,
    pub sort_direction: SortDirection,
}

/// The `[safety]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SafetySettingsSnapshot {
    /// Ask for confirmation before a permanent (non-trash) delete.
    pub confirm_permanent_delete: bool,
    /// Ask for confirmation before `file.trash`, governed independently of
    /// `confirm_permanent_delete`.
    pub confirm_trash: bool,
    #[serde(default = "offer_elevated_retry_default")]
    pub offer_elevated_retry: bool,
}

fn offer_elevated_retry_default() -> bool {
    true
}

/// The current user settings — answers [`Query::Settings`]. Bounded by the
/// settings schema size, never by anything on disk (ADR-0002). Unlike
/// [`Command::UpdateSettings`], every enumerated field here is typed
/// ([`ThemeChoice`], [`KeymapPreset`], [`ViewerDefaultMode`], [`SortKey`],
/// [`SortDirection`]) — a value being read back has already been validated
/// by the settings store, so there is no invalid-value case to preserve.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SettingsSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<TransferSettingsSnapshot>,
    #[serde(default)]
    pub favorites: FavoritesSettingsSnapshot,
    #[serde(default)]
    pub navigation: NavigationSettingsSnapshot,
    pub ui: UiSettingsSnapshot,
    pub keymap: KeymapSettingsSnapshot,
    pub tools: ToolsSettingsSnapshot,
    pub viewer: ViewerSettingsSnapshot,
    pub panel: PanelSettingsSnapshot,
    pub safety: SafetySettingsSnapshot,
    /// `[find]` section. Defaulting this additive field keeps older
    /// serialized snapshots valid input while every newly produced snapshot
    /// still carries it.
    #[serde(default)]
    pub find: FindSettingsSnapshot,
    /// History retention. Older snapshots deserialize with the shipped defaults.
    #[serde(default)]
    pub history: HistorySettingsSnapshot,
    /// Undo stack limits. Older snapshots deserialize with the shipped defaults.
    #[serde(default)]
    pub ops: OpsSettingsSnapshot,
    /// Session-only archive password retention. Older snapshots use the default.
    #[serde(default)]
    pub archive: ArchiveSettings,
    /// Performance speed-vs-reliability choices (ADR-0197). Older snapshots use safe defaults.
    #[serde(default)]
    pub performance: PerformanceSettings,
    /// Clipboard privacy choices. Older snapshots keep both off.
    #[serde(default)]
    pub clipboard: ClipboardSettings,
    /// News about new versions. Older snapshots keep it on.
    #[serde(default)]
    pub updates: UpdatesSettings,
}

/// The `[updates]` settings section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct UpdatesSettings {
    /// Whether the desktop app asks GitHub once a day for the latest version
    /// and says when there is a newer one (default on). Nothing is installed.
    pub check: bool,
}

impl Default for UpdatesSettings {
    fn default() -> Self {
        Self { check: true }
    }
}

/// Patch for the `[updates]` settings section inside `Command::UpdateSettings`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdatesSettingsUpdate {
    /// Omit to keep the current setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<bool>,
}

/// The `[clipboard]` settings section: privacy choices for what the desktop
/// app copies. Neither touches what other applications copy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ClipboardSettings {
    /// How long a copy made in the desktop app stays on the clipboard.
    pub clear_after: ClipboardClearAfter,
    /// Mark copies so clipboard histories that honor the mark do not keep them.
    pub skip_history: bool,
}

/// How long a copy made in the desktop app stays on the clipboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum ClipboardClearAfter {
    /// Until something else replaces it (default).
    #[default]
    #[serde(rename = "off")]
    Off,
    /// 30 seconds.
    #[serde(rename = "30s")]
    ThirtySeconds,
    /// One minute.
    #[serde(rename = "1m")]
    OneMinute,
    /// Five minutes.
    #[serde(rename = "5m")]
    FiveMinutes,
}

impl ClipboardClearAfter {
    /// Every choice, in the order frontends list them.
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::ThirtySeconds,
        Self::OneMinute,
        Self::FiveMinutes,
    ];

    /// The spelling used in settings files and the CLI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ThirtySeconds => "30s",
            Self::OneMinute => "1m",
            Self::FiveMinutes => "5m",
        }
    }

    /// The wait before clearing, or `None` when copies are left alone.
    pub const fn delay(self) -> Option<std::time::Duration> {
        match self {
            Self::Off => None,
            Self::ThirtySeconds => Some(std::time::Duration::from_secs(30)),
            Self::OneMinute => Some(std::time::Duration::from_secs(60)),
            Self::FiveMinutes => Some(std::time::Duration::from_secs(300)),
        }
    }
}

/// Patch for the `[clipboard]` settings section inside `Command::UpdateSettings`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClipboardSettingsUpdate {
    /// Omit to keep the current choice. Core validates `off`, `30s`, `1m` or `5m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_after: Option<String>,
    /// Omit to keep the current setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_history: Option<bool>,
}

/// The `[performance]` settings section (ADR-0197).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct PerformanceSettings {
    /// How Quickthorn writes brand-new files during copy and archive extraction.
    pub write_mode: WriteMode,
    /// Allow elevated Windows NTFS MFT/USN volume scans for space usage (ADR-0196).
    pub ntfs_mft_scan: bool,
}

/// Reliability-vs-speed mode for writing brand-new files during copy and unpack (ADR-0197).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WriteMode {
    /// Stage into a hidden temporary file, rename atomically, and capture per-file undo proofs.
    #[default]
    Safe,
    /// Write brand-new unverified files directly without staging or per-file undo proofs; overwrites stay atomic.
    Fast,
}

impl WriteMode {
    /// The spelling used in settings files and the CLI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Fast => "fast",
        }
    }
}

/// Patch for the `[performance]` settings section inside `Command::UpdateSettings`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PerformanceSettingsUpdate {
    /// Omit to keep the current mode. Core validates `safe` or `fast`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write_mode: Option<String>,
    /// Omit to keep the current setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ntfs_mft_scan: Option<bool>,
}

/// The `[archive]` settings section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ArchiveSettings {
    pub remember_passwords: ArchivePasswordRetention,
}

/// How long a workspace remembers archive passwords in memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArchivePasswordRetention {
    /// Forget a password when the archive is no longer mounted or used by a job.
    #[default]
    WhileOpen,
    /// Keep a password in session memory across mounts.
    UntilExit,
}

impl ArchivePasswordRetention {
    /// The spelling used in settings files and the CLI.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WhileOpen => "while_open",
            Self::UntilExit => "until_exit",
        }
    }
}

/// The `[ops]` settings section: how much file-operation undo Quickthorn keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct OpsSettingsSnapshot {
    /// Most undo steps kept, 1 through 1,000. Older steps are dropped first.
    pub undo_max_steps: u32,
    /// Most MiB of replaced-file backups undo keeps, 1 through 1,048,576.
    pub undo_backup_max_mb: u32,
}

impl Default for OpsSettingsSnapshot {
    fn default() -> Self {
        Self {
            undo_max_steps: 20,
            undo_backup_max_mb: 512,
        }
    }
}

/// A partial update to the `[ops]` undo stack limits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpsSettingsUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_max_steps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_backup_max_mb: Option<u32>,
}

/// The settings that bound finished jobs in History.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct HistorySettingsSnapshot {
    /// Days to keep. Zero disables the age limit.
    pub keep_days: u32,
    /// Maximum finished jobs to keep.
    pub keep_jobs: u32,
}

impl Default for HistorySettingsSnapshot {
    fn default() -> Self {
        Self {
            keep_days: 90,
            keep_jobs: 1_000,
        }
    }
}

/// The effect of applying or previewing a History settings change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistorySettingsUpdate {
    /// Finished jobs removed, or the number that would be removed in a dry run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
    /// The saved retention policy will take effect the next time History opens.
    #[serde(default, skip_serializing_if = "is_false")]
    pub apply_on_next_open: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// Saved copy and move defaults.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TransferSettingsSnapshot {
    #[serde(default)]
    pub verify: bool,
    pub speed_limit: Option<u64>,
}

/// Favorite health recording, additive in settings schema version 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FavoritesSettingsSnapshot {
    #[serde(default = "default_record_health")]
    pub record_health: bool,
}
fn default_record_health() -> bool {
    true
}
impl Default for FavoritesSettingsSnapshot {
    fn default() -> Self {
        Self {
            record_health: true,
        }
    }
}

/// The `[find]` settings section, on the wire — part of [`SettingsSnapshot`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FindSettingsSnapshot {
    /// Record successfully submitted find criteria in the recent-searches
    /// history ([`Query::RecentSearches`]). Default `false`: criteria can
    /// hold private content text, so history is opt-in. Turning it off
    /// through [`Command::UpdateSettings`] also clears the history.
    pub record_recent_searches: bool,
    /// Default method for Find submissions without an index override.
    #[serde(default)]
    pub use_system_index: FindIndexSetting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NavigationSettingsSnapshot {
    pub record_recent_folders: bool,
    /// Resolved `folder_suggestions`. Old payloads omit it and read as false,
    /// which matches the compiled default until the gate passes.
    #[serde(default)]
    pub folder_suggestions: bool,
    #[serde(default)]
    pub suggest_network_folders: bool,
    #[serde(default)]
    pub suggest_removable_folders: bool,
    #[serde(default)]
    pub suggestion_exclusions: Vec<String>,
    /// Local `.quickthorn/places.toml` discovery. An absent value stays enabled.
    #[serde(default = "default_project_places")]
    pub project_places: bool,
}

fn default_project_places() -> bool {
    true
}

impl Default for NavigationSettingsSnapshot {
    fn default() -> Self {
        Self {
            record_recent_folders: true,
            folder_suggestions: false,
            suggest_network_folders: false,
            suggest_removable_folders: false,
            suggestion_exclusions: Vec::new(),
            project_places: true,
        }
    }
}

// --------------------------------------------------------------- session ---

/// One persisted tab within a pane — part of [`SessionSnapshot`].
///
/// Wire-level mirror of `quickthorn_core::TabSession`. Typed destinations as [`PaneRoute`];
/// cursor and selection as basenames (not entry ids). Never carries listing
/// rows (ADR-0002).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionTabSnapshot {
    pub route: PaneRoute,
    /// Cursor basename within the listing, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_name: Option<String>,
    /// Selected entry basenames.
    #[serde(default)]
    pub selected_names: Vec<String>,
    /// Paths behind the current directory in history (oldest → newest).
    #[serde(default)]
    pub history_back: Vec<PaneRoute>,
    /// Paths ahead of the current directory in history (nearest → farthest).
    #[serde(default)]
    pub history_forward: Vec<PaneRoute>,
}

/// One pane's ordered tabs and active-tab index — part of [`SessionSnapshot`].
///
/// `active_tab` is an index into [`Self::tabs`] (the session-store schema),
/// not a live [`TabId`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionPaneSnapshot {
    pub active_tab: u64,
    pub tabs: Vec<SessionTabSnapshot>,
}

/// The current workspace session — answers [`Query::Session`].
///
/// Bounded by tab count, never by directory size (ADR-0002). Wire-level
/// mirror of `quickthorn_core::Session` / the `session.toml` v1 fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionSnapshot {
    pub active_side: PaneSide,
    /// Persisted quick-view enablement (absent in older stores = disabled).
    #[serde(default)]
    pub quick_view_enabled: bool,
    pub left: SessionPaneSnapshot,
    pub right: SessionPaneSnapshot,
}

/// Arguments for placing the cursor at a rendered active-view index.
///
/// `generation` is optional so existing index-only callers keep working. A
/// caller that rendered a [`WindowResult`] can echo its generation to make
/// core refuse the command if that index may now name another row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CursorToArgs {
    pub index: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
}

/// The SSH host key a server actually presented, exactly as a trust prompt
/// needs it: endpoint, key algorithm, and the complete fingerprint.
///
/// Boxed inside the [`ApiErrorKind`] host-key variants so `ApiError` stays small
/// enough to return by value (clippy's `result_large_err`). Serde's
/// externally-tagged enums flatten a newtype variant around a struct, so the
/// wire/schema shape is still `{"HostKeyUntrusted":{"host":…,"port":…,
/// "algorithm":…,"fingerprint":…}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct PresentedHostKey {
    /// Hostname or IP that presented the key.
    pub host: String,
    /// TCP port of the SSH connection.
    pub port: u16,
    /// SSH public-key algorithm of the presented key (`ssh-ed25519`, …), the
    /// key-type column a TOFU prompt shows beside the fingerprint.
    pub algorithm: String,
    /// Complete SHA256 fingerprint of the presented key — real trust evidence,
    /// never a shortened or synthetic substitute.
    pub fingerprint: String,
}

/// Why the single-line transfer filter could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferFilterProblem {
    ExtraSeparator,
    UnclosedQuote,
}

/// Machine-readable classification of an [`ApiError`].
///
/// Maps 1:1 onto `quickthorn_core::CoreError`'s variants (see that crate's
/// `impl From<CoreError> for ApiError`) — a frontend can branch on `kind`
/// without parsing `reason`, per this project's rule against collapsing
/// every failure into one stringly-typed variant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum ApiErrorKind {
    #[serde(rename = "archive_password_required")]
    ArchivePasswordRequired {
        archive: VPathRepr,
        scope: ArchivePasswordScope,
        method: ArchivePasswordMethod,
    },
    #[serde(rename = "archive_password_rejected")]
    ArchivePasswordRejected {
        archive: VPathRepr,
    },
    #[serde(rename = "archive_encryption_unsupported")]
    ArchiveEncryptionUnsupported {
        method: String,
    },
    #[serde(rename = "archive_index_limit")]
    ArchiveIndexLimit {
        limit: String,
    },
    #[serde(rename = "archive_needs_local_file")]
    ArchiveNeedsLocalFile {
        size: u64,
        cap: u64,
    },
    InvalidTransferPattern {
        field: String,
        index: usize,
    },
    /// The text parser could not interpret this item.
    InvalidTransferFilter {
        index: usize,
        problem: TransferFilterProblem,
    },
    InvalidTransferSpeedLimit {
        limit: u64,
        min: u64,
        max: u64,
    },
    TerminalTransferSpeedLimit {
        job: JobId,
    },
    NotTransferJob {
        job: JobId,
    },
    #[serde(rename = "verify_unavailable")]
    VerifyUnavailable,
    FileColorRuleInvalid {
        issue: Box<FileColorValidationIssue>,
    },
    FileColorRulesConflict {
        expected: Box<str>,
        actual: Box<str>,
    },
    FileColorRulesReplaceRequired,
    FileColorRulesIo,
    /// Requires explicit confirmation to run outside Quickthorn Undo.
    CmdlineConfirmationRequired {
        pattern: String,
    },
    /// The addressed folder has no local path. Use a local Location.
    CmdlineNoLocalFolder,
    /// No usable shell resolved. Check [tools] shell or QUICKTHORN_SHELL.
    CmdlineShellNotFound,
    /// A resolved shell could not be started. Check [tools] shell or QUICKTHORN_SHELL.
    CmdlineShellStartFailed,
    /// All five retained runs are still active.
    CmdlineTooManyRuns,
    /// The navigation target in the error's target field does not exist.
    CmdlineNotFound,
    /// No retained run has this id.
    CmdlineRunNotFound {
        run: CmdlineRunId,
    },
    CmdlineInsertUnavailable {
        cause: CmdlineInsertProblem,
    },
    FavoritesInterchange {
        error: Box<FavoritesInterchangeError>,
    },
    ProjectPlaceLinkRefused {
        segment: String,
    },
    ProjectPlaceStale,
    ProjectPlacesDisabled,
    ProjectPlacesUnsupportedRoute,
    /// Alias-specific refusal; never reinterpret the raw entry as an ordinary path.
    AliasPath {
        error: Box<AliasPathError>,
    },
    /// A file-only operation targeted a catalogue route.
    NotFileRoute,
    /// A file-only operation or listing query targeted a
    /// [`PaneRoute::Unavailable`] route — distinct from [`Self::NotFileRoute`]
    /// (a catalogue route, never remote): this route names a genuine remote
    /// destination that cannot currently be listed, so nothing resolves
    /// against stale or unrelated local data. `cause` carries why (remote-
    /// recovery spec, "Recovery actions follow the actual cause and
    /// provider").
    UnavailableRoute {
        /// Why the destination is currently unavailable.
        cause: UnavailableCause,
    },
    /// The VFS provider itself failed (I/O, permission, not found, …).
    Vfs,
    /// SSH host key is unknown (first-seen / TOFU decision point) — distinct
    /// from [`Self::Vfs`] so a frontend can prompt and re-dispatch with
    /// accept-new rather than treating it as a generic provider failure.
    HostKeyUntrusted(Box<PresentedHostKey>),
    /// SSH host key changed relative to known_hosts — a hard refusal, not a
    /// TOFU prompt ([`Self::HostKeyUntrusted`]).
    HostKeyMismatch(Box<PresentedHostKey>),
    /// A wire-level path failed to parse.
    InvalidPath,
    /// A `Query`/`Command`'s `TabId` names no tab currently open.
    UnknownTab,
    /// `Command::Execute` named an id with no registered metadata.
    UnknownCommand,
    /// The id is registered but has no handler attached yet.
    CommandNotWired,
    /// The given `args` didn't fit the command's registered argument type.
    InvalidArguments,
    ManagedSetting,
    ManagedOperation,
    /// Catalog construction registered the same id twice.
    DuplicateCommand,
    /// A key chord string failed to parse.
    InvalidChord,
    /// A keymap TOML document itself was invalid.
    KeymapSyntax,
    /// A keymap binding's chord failed to parse.
    KeymapChord,
    /// A keymap binding named an unregistered command id.
    KeymapUnknownCommand,
    /// Refused to close the last remaining tab in a pane column.
    LastTabInColumn,
    /// Refused to close a locked tab (UX-31); unlock it first.
    TabLocked,
    /// A tab index named no tab currently open in that column.
    TabIndexOutOfRange,
    /// `hotlist.go` named an entry that was never added.
    UnknownHotlistEntry,
    /// Hotlist TOML could not be parsed or failed schema validation.
    HotlistSyntax,
    /// The hotlist file declares a schema version this build does not support.
    HotlistUnsupportedVersion,
    /// Reading or writing the hotlist failed, or no store is attached.
    HotlistIo,
    FavoriteBusy,
    FavoriteConflict,
    FavoriteLimit {
        field: String,
        max: u64,
    },
    FavoriteValidation {
        field: String,
    },
    FavoriteNotFound,
    FavoriteAmbiguous,
    DynamicTarget {
        error: Box<DynamicTargetError>,
    },
    FolderTargetStale,
    /// Pair activation refused before any pane changed: each listed side
    /// failed its synchronous checks. `reason` carries each side's cause.
    PairSideInvalid {
        sides: Vec<PairSide>,
        #[serde(default, skip_serializing_if = "dynamic_pair_errors_empty")]
        dynamic_errors: Box<[DynamicPairSideError]>,
    },
    PairResolutionChanged {
        resolutions: Box<DynamicPairResolutions>,
    },
    /// Pick-only resolution of a pair without `side`; both display forms
    /// let the caller ask which one. Boxed like the host-key kinds so
    /// `ApiError` stays small; the wire shape is still
    /// `{"PairSideRequired":{"left":…,"right":…}}`.
    PairSideRequired(Box<PairSideDisplays>),
    /// Open group as tabs without `accept_truncation` for a group with more
    /// eligible entries than `limit`. Nothing was opened.
    GroupExceedsTabLimit {
        eligible: u64,
        limit: u64,
    },
    /// The group has no single-folder favorite to open as tabs.
    GroupEmpty,
    /// Open group as tabs where no entry opened, was reused or was accepted;
    /// carries each attempted entry's cause (at most 16) and the counts.
    /// Nothing changed. Boxed so `ApiError` stays small; the wire shape is
    /// `{"GroupNothingOpened":{"eligible":…,"entries":[…],…}}`.
    GroupNothingOpened(Box<GroupNothingOpened>),
    /// Undo open without a receipt, or after it was used or replaced.
    NothingToUndoOpen,
    /// `locations.open` named an id not in the current locations registry.
    UnknownLocation,
    /// An open by host/share resolved to more than one mount instance, so the
    /// caller must choose one by `location_id` instead of core guessing.
    AmbiguousMount {
        /// Every listed mount instance of the requested endpoint.
        candidates: Vec<CatalogueMount>,
    },
    /// `locations.connect` had no password and no keychain entry.
    CredentialMissing,
    /// `cursor.to` named a row index outside the active view.
    CursorIndexOutOfRange,
    /// `cursor.to` carried a listing generation that is no longer active.
    CursorGenerationMismatch {
        /// Generation rendered by the caller.
        expected: u64,
        /// Generation active when core checked the command.
        actual: u64,
    },
    /// A context-menu scope token no longer matches the live listing or
    /// selection, or prepare named a replaced source identity.
    ContextScopeStale,
    TransferCaptureLimit {
        field: String,
        max: u64,
    },
    TransferCaptureBusy,
    TransferSourceInvalid {
        reason: String,
    },
    /// A workspace-scoped query (`Query::ListWindow`/`Workspace`/`Hotlist`/
    /// `Locations`/`TabHistory`) was dispatched with no live workspace —
    /// `Query::Commands`/`ResolveChord` need none, but the rest do.
    NoWorkspace,
    /// A job command or query arrived at a core with no operation engine.
    NoEngine,
    /// A file operation was dispatched with nothing chosen to act on.
    NothingChosen,
    /// The operation engine refused the request.
    Ops,
    /// A job-addressed observation query/command (`Query::TransferDetail`/
    /// `FileOutcomeWindow`, `Command::AcknowledgeIssues`) named a `JobId` no
    /// job currently holds.
    ///
    /// Distinct from `Query::JobErrors`'s existing untyped [`Self::Ops`]
    /// refusal for the same situation, which predates this variant and is
    /// kept byte-identical for compatibility (`JobErrorWindow` has no way to
    /// say "no such job", so it refuses; changing what it refuses *with* is
    /// still a wire-visible behavior change outside this task's scope).
    /// Every new job-addressed variant this task adds uses this typed
    /// refusal instead.
    ///
    /// **Read this before wiring a details dialog (task 3.2, carried finding
    /// A3):** `Query::JobErrors` is not the only pre-existing route that
    /// still answers a stale job id with untyped [`Self::Ops`] rather than
    /// this variant — the five execution-control commands
    /// (`Command::PauseJob`, `ResumeJob`, `ResumeRecovered`, `CancelJob`,
    /// `ResolveConflict`) do too, for the identical reason (each predates
    /// this task and changing what they refuse *with* would be its own
    /// wire-visible break). Their `reason` string is byte-identical to what
    /// this variant would carry — only `kind` differs. **A caller that calls
    /// both a new job-addressed route and `JobErrors`/an execution-control
    /// command for the same job — a details dialog is the obvious case —
    /// must handle both error shapes for the same underlying condition, not
    /// just this one.**
    UnknownJob,
    /// A reveal could not reach the folder that holds the item (provider
    /// failure or no mount). `target` names the folder; no pane changed.
    RevealUnavailable,
    /// A reveal asked for a side the job does not have: a delete, trash or
    /// undo wrote no destination, and an undo names no source.
    NothingToReveal,
    /// A bounded row window (`Query::QueueWindow`/`Query::FileOutcomeWindow`)
    /// asked for more rows than [`MAX_ROW_WINDOW_LEN`] allows. Refused
    /// outright rather than silently answered with fewer rows than asked —
    /// a caller must never mistake a truncated page for a complete one
    /// (frontend-api spec: "reject oversize requests with typed errors").
    WindowLenExceeded {
        /// The `len` the caller actually asked for.
        requested: u32,
        /// The largest `len` this window accepts ([`MAX_ROW_WINDOW_LEN`]).
        max: u32,
    },
    /// No global undo slot is armed, or the prior slot was already spent.
    UndoEmpty,
    /// Another mutating job prevents global undo from running now.
    UndoBusy,
    /// The latest operation has no complete safe inverse.
    UndoUnsupported,
    /// Filesystem state changed or collided with a recorded undo precondition.
    UndoStaleState,
    /// The redo stack is empty: nothing was undone, or a new operation
    /// cleared it.
    RedoEmpty,
    /// Another mutating job prevents global redo from running now.
    RedoBusy,
    /// The last undone operation has no safe forward replay.
    RedoUnsupported,
    /// Filesystem state changed or collided with a recorded redo precondition.
    RedoStaleState,
    /// Listing enumeration hit a first-batch or hard deadline.
    ListingTimeout,
    /// Connections TOML could not be parsed for the saved-connection schema.
    ConnectionsSyntax,
    /// A connections store nickname was not found.
    ConnectionsNotFound,
    /// A saved connection used an unsupported kind (MVP: `sftp` only).
    ConnectionsKind,
    /// Reading or writing the connections file failed.
    ConnectionsIo,
    /// `select.restore_previous` found nothing it could safely restore: this
    /// tab has no previous completed-copy selection, navigation or a rescan
    /// invalidated the one it had, or none of its captured sources can still
    /// be verified against the current listing.
    ///
    /// Distinct from [`Self::InvalidArguments`], which this borrowed while no
    /// dedicated kind existed: the command takes no arguments, so nothing
    /// about the caller's request was wrong. Also deliberately **not**
    /// [`Self::ContextScopeStale`], whose recovery is to re-prepare a
    /// context-menu scope. The recovery here is to re-check
    /// [`TabSnapshot::restore_previous_available`] — which a frontend should
    /// read *instead* of provoking this — or to re-select by hand.
    RestoreUnavailable,
    /// A find command ran with no active find session on the workspace.
    NoFindSession,
    /// A find query named a session (`Query::FindStatus { session }`) that a
    /// newer `find.start` has replaced — the answer would describe another
    /// search. Re-read the current session instead of reusing the old one.
    StaleFindSession {
        /// Session the caller named.
        expected: u64,
        /// Session active when core answered.
        actual: u64,
    },
    /// `find.jump` named a hit index outside the current results.
    FindHitOutOfRange,
    /// [`Query::FindResults`] pinned a view generation the find session's
    /// result view has moved past (a `find.refine`, or newly found hits
    /// absorbed by a live read) — the page would come from another order.
    /// Re-read the live view and page from its generation instead.
    StaleFindView {
        /// View generation the caller named.
        expected: u64,
        /// The view's generation when core answered.
        actual: u64,
    },
    /// `find.start` refused one criterion; nothing was started and a running
    /// search was left alone. `field` names the argument (`name_mode`,
    /// `roots[2].path`, `modified.timezone`, …) so a frontend can show the
    /// error where that criterion is edited.
    InvalidFindCriteria {
        /// The offending argument, as a path into `find.start`'s arguments.
        field: String,
        /// What is wrong with it.
        problem: FindCriteriaProblem,
    },
    /// An index-only Find could not use the index for this root.
    IndexUnavailable {
        root: Box<FindRoot>,
        reason: FindIndexFallbackReason,
    },
    /// A saved-search name was refused (`find.saved.save` /
    /// `find.saved.rename`); nothing was written.
    SavedSearchNameInvalid {
        /// What is wrong with the name.
        problem: SavedSearchNameProblem,
    },
    /// Another saved search already has this name (names compare trimmed and
    /// case-insensitively); nothing was written. `find.saved.save` replaces
    /// it only with `overwrite: true`.
    SavedSearchNameTaken,
    /// No saved search has this name.
    UnknownSavedSearch,
    /// The store already holds `max` saved searches; nothing was written.
    SavedSearchLimitReached {
        /// Most saved searches a store holds ([`SAVED_SEARCHES_MAX`]).
        max: u32,
    },
    /// The saved-searches file is not valid JSON or fails its schema
    /// (including criteria `find.start` would refuse). The file is left as
    /// it is and no mutation is applied until it is fixed. Also reported for
    /// its recent-searches sibling (the error target names which file).
    SavedSearchSyntax,
    /// The saved-searches file declares a schema version this build cannot
    /// read (e.g. written by a newer Quickthorn). The file is preserved: every
    /// mutation is refused rather than overwriting it. Also reported for
    /// its recent-searches sibling, which has its own version.
    SavedSearchUnsupportedVersion {
        /// Version the file declares.
        found: u64,
        /// Version this build reads and writes.
        supported: u32,
    },
    /// Reading or atomically writing the saved-searches file failed, or no
    /// store is attached. A failed write leaves the previous file intact.
    /// Also reported for its recent-searches sibling.
    SavedSearchIo,
    /// [`Query::RecentSearch`] named an index past the end of the
    /// recent-searches history.
    UnknownRecentSearch,
    /// A viewer command or query ran with no active viewer session.
    NoViewerSession,
    /// A diff query or cancellation ran before a comparison was opened.
    NoDiffSession,
    /// `Query::QuickView` (or a quick-view command) ran while quick-view
    /// mode is disabled — distinct from [`Self::NoViewerSession`] (enabled
    /// but no preview file, e.g. directory cursor).
    QuickViewDisabled,
    /// Quick View refused a file that a cloud service keeps online only:
    /// opening it would download it. `view.open` does that on request.
    OnlineOnly,
    /// A viewer search literal was empty or contained a line break.
    InvalidViewerSearchNeedle,
    /// A viewer regular expression is invalid or exceeds compilation limits.
    InvalidViewerRegex,
    /// The operating system refused to start the search worker.
    ViewerSearchWorkerStart,
    /// Search or goto-line was requested for a non-text viewer mode.
    UnsupportedViewerSearchMode,
    /// Next or previous search was requested before criteria existed.
    NoViewerSearchCriteria,
    /// A one-based goto-line target did not exist in the text file.
    ViewerLineOutOfRange,
    /// `file.edit` had no configured/environment override and the current
    /// platform has no supported default.
    EditorNotConfigured,
    /// `file.edit` targeted a path without a local OS mapping.
    EditorPathUnsupported,
    /// The external editor process could not be started.
    EditorLaunch,
    /// The original source changed before external edits could be synced.
    #[serde(rename = "edit_session_conflict")]
    EditSessionConflict,
    /// `shell.open_terminal` with neither `QUICKTHORN_TERMINAL` nor a platform default.
    TerminalNotConfigured,
    /// `shell.open_terminal` targeted a path without a local OS mapping.
    TerminalPathUnsupported,
    /// The external terminal process could not be started.
    TerminalLaunch,
    /// `file.open_system` targeted a path without a local OS mapping.
    SystemOpenPathUnsupported,
    /// `select.calculate_all_dir_sizes` targeted a non-local provider,
    /// find-results overlay, or unavailable/non-file route.
    SpaceUsageUnsupported,
    /// The platform system-open process could not be started.
    SystemOpenLaunch,
    /// `file.activate` classified a path as an unsupported runnable form.
    ExecutableUnsupported,
    /// The platform executable launcher could not start the process.
    ExecutableLaunch,
    /// `file.multi_rename.apply` refused because preview had Collision/Invalid.
    MultiRenameCollision,
    /// The named preset file or the rules being saved are invalid.
    MultiRenamePresetInvalid,
    /// A named preset does not exist in the store.
    MultiRenamePresetMissing,
    /// The preset store could not be read, locked or saved.
    MultiRenamePresetIo,
    /// Exporting, importing or using the editor's list is unavailable.
    MultiRenameEditUnavailable,
    /// The editor's names file could not be read or written.
    MultiRenameEditIo,
    /// The list has a different number of rows than the selected sources.
    MultiRenameNameCountMismatch,
    /// The preview is still reading image headers.
    MultiRenameMetadataPending,
    /// The preview's image reader could not be started.
    MultiRenameMetadataIo,
    /// `file.multi_rename.undo` with no armed undo slot (or empty slot).
    MultiRenameNoUndo,
    /// `file.multi_rename.undo` while the apply job has not completed cleanly.
    MultiRenameApplyIncomplete,
    /// Settings TOML could not be parsed for the settings schema.
    SettingsSyntax,
    /// The settings file declares a schema version this build doesn't support.
    SettingsUnsupportedVersion,
    /// `Command::UpdateSettings` (or the settings file) named a theme outside
    /// `system | dark | light | night-quickthorn`.
    SettingsUnknownTheme,
    /// `Command::UpdateSettings` (or the settings file) named a value
    /// outside an enumerated field's accepted set — `keymap.preset`,
    /// `viewer.default_mode`, `panel.sort_key`, `panel.sort_direction`.
    /// `ui.theme` keeps its own dedicated [`Self::SettingsUnknownTheme`]
    /// instead (it predates this variant).
    SettingsInvalidChoice,
    /// Reading or writing the settings file failed, or no settings store is
    /// configured on the workspace.
    SettingsIo,
    /// Session TOML could not be parsed for the session schema.
    SessionSyntax,
    /// The session file declares a schema version this build doesn't support.
    SessionUnsupportedVersion,
    /// The session file named an `active_side` outside `left | right`.
    SessionUnknownActiveSide,
    /// Reading or writing the session file failed, or no session store is
    /// configured on the workspace.
    SessionIo,
    /// Reading or writing the user keymap overrides file (`keymap.toml`)
    /// failed, or its default path could not be resolved.
    KeymapIo,
    /// `file.delete_permanent` or `file.trash` was dispatched without
    /// explicit confirmation while its governing setting —
    /// `[safety] confirm_permanent_delete` or `[safety] confirm_trash`
    /// respectively, each on by default — requires one. The two settings are
    /// independent (os-trash spec: "Trash confirmation is governed
    /// separately"), so either command can trip this on its own even with
    /// the other setting off. Nothing was deleted or trashed; `target` names
    /// what would have been.
    ConfirmationRequired,
    /// A connection-attempt admission was refused because every
    /// [`MAX_CONNECTION_ATTEMPT_PENDING`] slot is taken by work still in
    /// flight.
    ///
    /// Distinct from [`Self::UndoBusy`] (a different busy condition on the
    /// undo slot) and from [`Self::Ops`]/[`Self::InvalidArguments`], which is
    /// what this condition used to surface as — a string a caller could only
    /// parse. In-flight attempts are never evicted to make room, so the
    /// recovery is to wait for one to finish, and `limit` names the cap
    /// actually reached.
    Busy {
        /// The cap that was reached ([`MAX_CONNECTION_ATTEMPT_PENDING`]).
        limit: u32,
    },
    /// A different, incompatible mutation of one endpoint is already in
    /// flight, so this begin is refused rather than overlapped.
    ///
    /// Distinct from [`Self::Busy`]: the admission cap was **not** reached —
    /// `endpoint` names the identity already being mutated. The recovery is to
    /// wait for that attempt (or a `Query::ConnectionAttempts` read to see it),
    /// not to wait for a free slot.
    ConnectionAttemptEndpointBusy {
        /// The endpoint identity already being mutated.
        endpoint: String,
    },
    /// One connection attempt already serves
    /// [`MAX_CONNECTION_ATTEMPT_SUBSCRIBERS`] subscribers, so the next
    /// subscriber is refused rather than silently sharing the transport with
    /// an unbounded fan-out.
    ConnectionAttemptSubscriberLimit {
        /// The attempt that is full.
        attempt: u64,
        /// The cap that was reached.
        limit: u32,
    },
    /// An addressed connection attempt is neither pending nor retained.
    ///
    /// Its own kind rather than a bare [`Self::InvalidArguments`]: the caller's
    /// request shape was fine, the id simply names no live attempt — the
    /// recovery is to re-read [`Query::ConnectionAttempts`], not to fix
    /// arguments.
    ConnectionAttemptNotFound {
        /// The unknown attempt id.
        attempt: u64,
    },
    /// A suggestion path is not a local folder identity. Nothing was written.
    SuggestionsInvalidPath,
    /// An exclusion pattern was refused. `entry` names the pattern.
    SuggestionsInvalidPattern {
        /// The refused pattern, or its position in the list.
        entry: String,
    },
    /// The exclusion list is longer than the pattern cap. Nothing was written.
    SuggestionsExclusionLimit {
        /// Most patterns a list may hold.
        max: u32,
    },
    /// The suggestions store lock was not acquired within its wait.
    SuggestionsLockBusy,
    /// The suggestions store is not active, so nothing was read or written.
    SuggestionsStoreInactive,
    /// Reading or writing the suggestions file failed. The previous file is unchanged.
    SuggestionsIo,
    /// The operating system refused the connection-attempt worker thread.
    ///
    /// Separate from the attempt's own typed connect outcomes: nothing about
    /// the endpoint failed, so a frontend must not present it as an
    /// authentication or reachability problem.
    ConnectionAttemptWorkerSpawn,
    /// `file.trash` (`F8` / `Delete`) was dispatched on a Trash route; use
    /// `Shift+Delete` (`trash.purge`) for permanent deletion.
    AlreadyInTrash,
    /// A trash command carried a capture whose inventory generation or
    /// selection revision was superseded by a refresh or selection change.
    StaleInventory,
    /// `trash.empty` was refused because the Trash inventory is truncated at
    /// [`MAX_TRASH_RETAINED_ROWS`]; Quickthorn never empties items it did not list.
    InventoryTruncated,
    /// `trash.restore_to` targeted a destination that does not resolve to a
    /// local OS folder (for example an SFTP, SMB, or archive route).
    DestinationNotLocal,
    /// Trash browsing or trash actions are unsupported on this platform.
    Unsupported {
        /// Plain platform reason (for example, macOS requires Finder).
        reason: String,
    },
}

/// Display forms of both sides of a pair, for [`ApiErrorKind::PairSideRequired`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct PairSideDisplays {
    pub left: String,
    pub right: String,
}

/// A serde- and schema-derived error every core failure converts into
/// before crossing the frontend boundary (`docs/ARCHITECTURE.md` §8.5): what
/// failed (`kind`), on which target (`target`), why (`reason`), and what the
/// caller can do next (`action`). No failure reaches a frontend as an opaque
/// string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ApiError {
    pub kind: ApiErrorKind,
    /// What the error concerned — a path, tab id, command id, chord, … —
    /// rendered as a string so every `kind` shares one field shape. `None`
    /// when the failure isn't about one specific target (e.g. malformed
    /// keymap TOML as a whole).
    pub target: Option<String>,
    /// Human-readable explanation of why it failed.
    pub reason: String,
    /// What the caller can do next, when there is something actionable to
    /// suggest.
    pub action: Option<String>,
}

/// Aggregate of the public API surface for JSON Schema snapshotting (v2).
///
/// One field per [`QueryResult`] variant (`query_result_window`/
/// `_workspace`/`_commands`/`_hotlist`/`_locations`/`_chord_resolution`), each
/// populated with THAT variant in the round-trip test below — not one generic
/// `query_result` field holding only one variant's value. A single field
/// would still pull every variant's type definitions into the JSON Schema
/// (schemars derives a type's schema from its definition, independent of
/// which variant any test instance happens to hold), but the 7.7 round-trip
/// test needs a REAL populated value of each variant to actually flow
/// through serialize/deserialize/compare — otherwise a `#[serde(skip)]`ped
/// field buried inside, say, `TabSnapshot` (reachable only via
/// `QueryResult::Workspace`) would never be exercised at all if nothing in
/// this struct ever constructed one (independent-review fix-round finding).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PublicApiSurface {
    pub trash_commands: TrashCommandContracts,
    pub query_result_trash_window: QueryResult,
    pub event_trash_updated: Event,
    pub folder_tree_commands: FolderTreeCommandContracts,
    pub compare_files_args: CompareFilesArgs,
    pub change_attributes_args: ChangeAttributesArgs,
    /// Request schemas for registered archive commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_unlock_args: Option<ArchiveUnlockArgs>,
    pub pack_args: PackArgs,
    pub unpack_args: UnpackArgs,
    pub archive_test_args: ArchiveTestArgs,
    pub split_file_args: SplitFileArgs,
    pub combine_files_args: CombineFilesArgs,
    pub sync_start_args: SyncStartArgs,
    pub sync_set_action_args: SyncSetActionArgs,
    pub sync_apply_args: SyncApplyArgs,
    pub favorites_interchange: FavoritesInterchangeContracts,
    pub project_places_contracts: ProjectPlacesContracts,
    pub query_result_project_places: QueryResult,
    pub event_project_places: Event,
    pub query_result_favorite_target_resolution: QueryResult,
    pub query_result_missing_folder_creation: QueryResult,
    pub query_result_group_open_status: QueryResult,
    /// Schema inventory for the transient Find command argument owned by core.
    pub find_alias_expectation: FindAliasExpectation,
    pub favorite_binding_args: FavoriteBindingArgs,
    pub query_result_folder_quick_menu: QueryResult,
    pub query_result_binding_preview: QueryResult,
    pub favorite_commands: FavoriteCommandContracts,
    pub query_result_favorite_mutation: QueryResult,
    pub query_result_favorite_relocation: QueryResult,
    pub query_result_folder_search: QueryResult,
    pub query_result_folder_context: QueryResult,
    pub query_result_folder_destination: QueryResult,
    pub query_result_folder_open: QueryResult,
    pub query_result_pair_open: QueryResult,
    pub query_result_group_open: QueryResult,
    pub query_result_undo_open: QueryResult,
    pub query_result_place_availability: QueryResult,
    pub query_result_folder_completion: QueryResult,
    pub query_result_folder_favorite_draft: QueryResult,
    pub command: Command,
    pub query: Query,
    pub query_result_window: QueryResult,
    pub query_result_workspace: QueryResult,
    pub query_result_pane_chrome: QueryResult,
    pub query_result_selection_summary: QueryResult,
    pub query_result_context_scope: QueryResult,
    pub query_result_commands: QueryResult,
    pub query_result_hotlist: QueryResult,
    pub query_result_locations: QueryResult,
    pub query_result_location_capabilities: QueryResult,
    pub query_result_discovered_locations: QueryResult,
    pub query_result_smb_mount_assistance: QueryResult,
    pub query_result_tab_history: QueryResult,
    pub query_result_chord_resolution: QueryResult,
    pub query_result_jobs: QueryResult,
    pub query_result_job: QueryResult,
    pub query_result_job_errors: QueryResult,
    pub query_result_queue_window: QueryResult,
    pub query_result_queue_summary: QueryResult,
    pub query_result_transfer_detail: QueryResult,
    pub query_result_file_outcome_window: QueryResult,
    pub query_result_job_queued: QueryResult,
    pub query_result_settings: QueryResult,
    pub query_result_session: QueryResult,
    pub query_result_keymap_rebound: QueryResult,
    pub query_result_cursor_path: QueryResult,
    pub query_result_view: QueryResult,
    pub query_result_find: QueryResult,
    pub query_result_find_status: QueryResult,
    pub query_result_find_extension_groups: QueryResult,
    pub query_result_find_skipped: QueryResult,
    pub query_result_saved_searches: QueryResult,
    pub query_result_saved_search: QueryResult,
    pub query_result_file_color_rules: QueryResult,
    pub query_result_file_color_preview: QueryResult,
    pub query_result_file_color_rules_saved: QueryResult,
    pub query_result_recent_searches: QueryResult,
    pub query_result_recent_search: QueryResult,
    pub query_result_multi_rename_preview: QueryResult,
    pub query_result_multi_rename_presets: QueryResult,
    pub query_result_connections: QueryResult,
    pub query_result_connection_record: QueryResult,
    pub query_result_connection_attempts: QueryResult,
    pub query_result_connection_attempt: QueryResult,
    pub query_result_connection_attempt_subscribers: QueryResult,
    pub query_result_rename_target: QueryResult,
    pub event: Event,
    pub event_job: Event,
    pub job_submission: JobSubmission,
    pub window_result: WindowResult,
    pub row: Row,
    pub path: VPathRepr,
    pub provider_kind: ProviderKind,
    pub error: ApiError,
    pub cursor_to_args: CursorToArgs,
    pub quick_search_args: QuickSearchArgs,
    pub view_search_args: ViewSearchArgs,
    pub view_target_args: ViewTargetArgs,
    pub view_search_navigate_args: ViewSearchNavigateArgs,
    pub view_goto_line_args: ViewGotoLineArgs,
    pub view_pdf_page_args: ViewPdfPageArgs,
    /// Suggestion command arguments and outcomes, so the schema lists them
    /// before any command returns one.
    pub suggestion_contracts: FolderSuggestionContracts,
    /// `folders.forget_suggestion` result.
    pub query_result_forget_suggestion: QueryResult,
    /// `folders.clear_suggestions` result.
    pub query_result_clear_suggestions: QueryResult,
}

/// Cached network controls. Reading this never enumerates SMB shares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NetworkShares {
    pub servers: Vec<NetworkServer>,
    pub browse_supported: bool,
    pub browse_reason: Option<String>,
    pub truncated: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NetworkServer {
    pub truncated: bool,
    pub host: String,
    pub label: String,
    pub address: String,
    pub shares: Vec<NetworkShare>,
    pub browse: Option<ShareBrowseState>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NetworkShare {
    pub host: String,
    pub share: String,
    pub address: String,
    pub mounts: Vec<NetworkShareMount>,
    pub saved_nicknames: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NetworkShareMount {
    pub location_id: String,
    pub disconnect_supported: bool,
    pub disconnect_reason: Option<String>,
}
/// One finished asynchronous open, reported exactly once.
///
/// The OS mount wait runs off the workspace lock, so the command that started
/// it returns before the operating system answers. This is how that answer —
/// including a refusal the user must see — reaches a frontend: an address
/// (`pane`/`tab`/`host`/`share`) plus the outcome, read through
/// [`Query::OpenOutcomes`] after a `LocationsChanged` invalidation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenAttempt {
    /// SMB server the open addressed.
    pub host: String,
    /// Share name the open addressed.
    pub share: String,
    /// Pane the open was requested from, when it was asked to navigate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
    /// Tab the open was requested from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<TabId>,
    /// Location the endpoint resolved to, when it mounted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location_id: Option<String>,
    /// Whether the captured tab still matched and was navigated.
    pub navigated: bool,
    /// Why the open failed, in the same words the synchronous path used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The newest bounded request for a server, finished or still running.
///
/// UI abandonment is safe; match host/request_id. `pending` is true while the
/// bounded worker is still running, so a frontend can show the server as
/// browsing without inventing an empty successful listing — the shares and
/// `truncated` beside it remain the last **known** ones until it settles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ShareBrowseState {
    pub request_id: u64,
    pub error: Option<String>,
    pub truncated: bool,
    /// The bounded browse worker for `request_id` has not reported yet.
    #[serde(default)]
    pub pending: bool,
}

#[cfg(test)]
mod dynamic_target_contract_tests;

#[cfg(test)]
mod tests {
    fn favorite_entry(name: &str, path: &str) -> super::HotlistEntry {
        super::HotlistEntry {
            health: None,
            identity: None,
            dynamic: None,
            alias_token: None,
            id: format!("fixture-{name}"),
            name: name.into(),
            path: path.into(),
            target: super::FavoriteTarget::Local {
                segments: path
                    .split('/')
                    .filter(|part| !part.is_empty())
                    .map(|part| super::FavoritePathSegment::Text { value: part.into() })
                    .collect(),
            },
            group_id: None,
            alias: None,
            quick_key: None,
            bindings: Vec::new(),
            destination: None,
            kind: super::FavoriteRecordKind::Folder,
            view: None,
            pair: None,
        }
    }

    fn favorites_window(entries: Vec<super::HotlistEntry>) -> super::HotlistWindow {
        super::HotlistWindow {
            revision: "example:0".into(),
            offset: 0,
            total: entries.len() as u64,
            entries,
            groups: Vec::new(),
            diagnostic: None,
            mutations_available: true,
        }
    }
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn list_window_requires_explicit_len() {
        let missing_len = r#"{"ListWindow":{"tab":1,"offset":0}}"#;
        let err = serde_json::from_str::<Query>(missing_len)
            .expect_err("ListWindow without `len` must fail to deserialize");
        let msg = err.to_string();
        assert!(
            msg.contains("len") || msg.contains("missing field"),
            "expected missing-field error mentioning len, got: {msg}"
        );

        let with_len = Query::ListWindow {
            tab: TabId::new(1),
            offset: 0,
            len: 25,
        };
        let value = serde_json::to_value(&with_len).expect("ListWindow should serialize");
        assert_eq!(
            value.pointer("/ListWindow/len"),
            Some(&Value::from(25u32)),
            "serialized ListWindow must include explicit len"
        );
    }

    /// `Query::ListWindow` is addressed by opaque `TabId`, not path — this
    /// pins that the wire shape genuinely carries `tab`, not a
    /// re-introduced `path` field (the ambiguity Phase 2 exists to remove).
    #[test]
    fn list_window_is_addressed_by_tab_id_not_path() {
        let query = Query::ListWindow {
            tab: TabId::new(42),
            offset: 0,
            len: 10,
        };
        let value = serde_json::to_value(&query).expect("ListWindow should serialize");
        assert_eq!(value.pointer("/ListWindow/tab"), Some(&json!(42)));
        assert!(
            value.pointer("/ListWindow/path").is_none(),
            "ListWindow must not carry a path field any more"
        );
    }

    #[test]
    fn window_result_serializes() {
        let result = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: vec![Row {
                name: "readme.md".into(),
                size: 128,
                is_dir: false,
                is_symlink: false,
                is_hidden: false,
                mtime: Some(1_700_000_000),
                selected: false,
                pending_cut: false,
                dir_size_computed: false,
                dir_size_pending: false,
                is_parent: false,
                match_line: None,
                match_column: None,
                entry_token: Some("oid:0000000000000001".into()),
                file_color: None,
                content_identity: None,
                entry_kind: None,
            }],
            total: 1,
            generation: 7,
            cursor_index: Some(0),
            complete: true,
            enumeration_phase: EnumerationPhase::Complete,
            has_parent_entry: false,
            listing_error: None,
        };
        let value = serde_json::to_value(&result).expect("WindowResult should serialize");
        assert_eq!(value["total"], json!(1));
        assert_eq!(value["generation"], json!(7));
        assert_eq!(value["cursor_index"], json!(0));
        assert_eq!(value["complete"], json!(true));
        assert_eq!(value["enumeration_phase"], json!("Complete"));
        assert_eq!(value["listing_error"], json!(null));
        assert_eq!(value["rows"][0]["name"], json!("readme.md"));
        assert_eq!(value["rows"][0]["size"], json!(128));
        assert_eq!(value["rows"][0]["is_dir"], json!(false));
        assert_eq!(value["rows"][0]["is_symlink"], json!(false));
        assert_eq!(value["rows"][0]["is_hidden"], json!(false));
        assert_eq!(value["rows"][0]["mtime"], json!(1_700_000_000));
        assert_eq!(value["rows"][0]["selected"], json!(false));
    }

    #[test]
    fn window_result_cursor_index_absent_round_trips_as_none() {
        let result = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: Vec::new(),
            total: 0,
            generation: 1,
            cursor_index: None,
            complete: false,
            enumeration_phase: EnumerationPhase::Streaming,
            has_parent_entry: false,
            listing_error: None,
        };
        let value = serde_json::to_value(&result).expect("WindowResult should serialize");
        let round_tripped: WindowResult =
            serde_json::from_value(value).expect("WindowResult should deserialize");
        assert_eq!(round_tripped.cursor_index, None);
    }

    /// A still-streaming window (`complete: false`) must round-trip
    /// faithfully — the flag this test exists for is exactly what tells a
    /// remote frontend (no local `ListingSession` to poll) whether to
    /// expect the window to change on a later re-query.
    #[test]
    fn window_result_complete_flag_round_trips_both_ways() {
        for complete in [true, false] {
            let result = WindowResult {
                selection_context: None,
                quick_search: None,
                usage: None,
                svn: None,
                columns: None,
                view_mode: Default::default(),
                timeline: None,
                sections: None,
                thumbnails: None,
                git: None,
                initial_read_count: None,
                file_colors_recheck_at: None,
                source_id: 0,
                rows: Vec::new(),
                total: 0,
                generation: 1,
                cursor_index: None,
                complete,
                enumeration_phase: if complete {
                    EnumerationPhase::Complete
                } else {
                    EnumerationPhase::Streaming
                },
                has_parent_entry: false,
                listing_error: None,
            };
            let value = serde_json::to_value(&result).expect("WindowResult should serialize");
            assert_eq!(value["complete"], json!(complete));
            let round_tripped: WindowResult =
                serde_json::from_value(value).expect("WindowResult should deserialize");
            assert_eq!(round_tripped.complete, complete);
        }
    }

    /// Slow / Failed must be distinguishable on the wire from Streaming /
    /// Complete — `complete` alone collapses Failed into "done".
    #[test]
    fn window_result_enumeration_phase_and_listing_error_round_trip() {
        let slow = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: Vec::new(),
            total: 0,
            generation: 2,
            cursor_index: None,
            complete: false,
            enumeration_phase: EnumerationPhase::Slow,
            has_parent_entry: false,
            listing_error: None,
        };
        let value = serde_json::to_value(&slow).expect("serialize Slow");
        assert_eq!(value["enumeration_phase"], json!("Slow"));
        assert_eq!(value["listing_error"], json!(null));
        let back: WindowResult = serde_json::from_value(value).expect("deserialize Slow");
        assert_eq!(back.enumeration_phase, EnumerationPhase::Slow);
        assert!(back.listing_error.is_none());

        let failed = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: Vec::new(),
            total: 0,
            generation: 3,
            cursor_index: None,
            complete: true,
            enumeration_phase: EnumerationPhase::Failed,
            has_parent_entry: false,
            listing_error: Some(ApiError {
                kind: ApiErrorKind::ListingTimeout,
                target: None,
                reason: "listing timed out before enumeration finished".into(),
                action: Some("retry the navigation or check the mount".into()),
            }),
        };
        let value = serde_json::to_value(&failed).expect("serialize Failed");
        assert_eq!(value["enumeration_phase"], json!("Failed"));
        assert_eq!(value["complete"], json!(true));
        assert_eq!(
            value.pointer("/listing_error/kind"),
            Some(&json!("ListingTimeout"))
        );
        let back: WindowResult = serde_json::from_value(value).expect("deserialize Failed");
        assert_eq!(back.enumeration_phase, EnumerationPhase::Failed);
        assert_eq!(
            back.listing_error.as_ref().map(|e| e.kind.clone()),
            Some(ApiErrorKind::ListingTimeout)
        );
    }

    #[test]
    fn row_round_trips_symlink_hidden_and_selected_flags() {
        let row = Row {
            name: ".secret_link".into(),
            size: 0,
            is_dir: false,
            is_symlink: true,
            is_hidden: true,
            mtime: None,
            selected: true,
            pending_cut: true,
            dir_size_computed: false,
            dir_size_pending: false,
            is_parent: false,
            match_line: None,
            match_column: None,
            entry_token: Some("oid:0000000000000001".into()),
            file_color: None,
            content_identity: None,
            entry_kind: None,
        };
        let json = serde_json::to_string(&row).expect("Row should serialize");
        let round_tripped: Row = serde_json::from_str(&json).expect("Row should deserialize");
        assert_eq!(round_tripped, row);
        assert!(round_tripped.is_symlink);
        assert!(round_tripped.is_hidden);
        assert!(round_tripped.selected);
    }

    #[test]
    fn seeded_command_query_event_serialize() {
        let command = Command::Navigate {
            path: VPathRepr::from("/docs"),
        };
        let query = Query::ListWindow {
            tab: TabId::new(1),
            offset: 10,
            len: 50,
        };
        let event = Event::ListingInvalidated {
            pane: PaneSide::Left,
            tab: TabId::new(1),
        };

        serde_json::to_string(&command).expect("Command::Navigate should serialize");
        serde_json::to_string(&query).expect("Query::ListWindow should serialize");
        serde_json::to_string(&event).expect("Event::ListingInvalidated should serialize");
    }

    #[test]
    fn set_sort_round_trips_key_and_direction() {
        let command = Command::SetSort {
            key: SortKey::Size,
            direction: SortDirection::Desc,
        };
        let value = serde_json::to_value(&command).expect("SetSort should serialize");
        assert_eq!(
            value.pointer("/SetSort/key"),
            Some(&Value::from("Size")),
            "expected plain-enum serialization of SortKey"
        );
        assert_eq!(
            value.pointer("/SetSort/direction"),
            Some(&Value::from("Desc")),
            "expected plain-enum serialization of SortDirection"
        );
        let round_tripped: Command =
            serde_json::from_value(value).expect("SetSort should deserialize");
        assert_eq!(round_tripped, command);
    }

    #[test]
    fn set_filter_round_trips_pattern() {
        let command = Command::SetFilter {
            pattern: "*.rs".into(),
        };
        let json = serde_json::to_string(&command).expect("SetFilter should serialize");
        let round_tripped: Command =
            serde_json::from_str(&json).expect("SetFilter should deserialize");
        assert_eq!(round_tripped, command);
    }

    #[test]
    fn execute_round_trips_id_and_args() {
        let command = Command::Execute {
            binding_chord: None,
            id: "nav.parent".into(),
            args: json!({"pane": "left"}),
        };
        let value = serde_json::to_value(&command).expect("Execute should serialize");
        assert_eq!(value.pointer("/Execute/id"), Some(&json!("nav.parent")));
        let round_tripped: Command =
            serde_json::from_value(value).expect("Execute should deserialize");
        assert_eq!(round_tripped, command);
    }

    /// `args` is optional on the wire (omitted == `null`) — the shape a
    /// no-argument command (`quickthorn_core::NoArgs`) expects.
    #[test]
    fn execute_with_omitted_args_deserializes_as_null() {
        let raw = r#"{"Execute":{"id":"nav.parent"}}"#;
        let command: Command = serde_json::from_str(raw).expect("Execute must deserialize");
        assert_eq!(
            command,
            Command::Execute {
                binding_chord: None,
                id: "nav.parent".into(),
                args: Value::Null,
            }
        );
    }

    #[test]
    fn execute_binding_origin_round_trips_and_old_requests_omit_it() {
        let raw = json!({"Execute": {
            "id": "hotlist.go", "args": {"id": "saved"},
            "binding_chord": "Ctrl+K, Alt+J"
        }});
        let command: Command = serde_json::from_value(raw.clone()).expect("origin wire");
        assert_eq!(
            serde_json::to_value(command).expect("origin round trip"),
            raw
        );
        let old: Command =
            serde_json::from_value(json!({"Execute":{"id":"nav.parent"}})).expect("old request");
        assert_eq!(
            serde_json::to_value(old).expect("old wire"),
            json!({"Execute":{"id":"nav.parent","args":null}})
        );
    }

    #[test]
    fn listing_updated_event_carries_pane_and_tab_and_round_trips() {
        let event = Event::ListingUpdated {
            pane: PaneSide::Right,
            tab: TabId::new(3),
            generation: 42,
            total: 7,
        };
        let value = serde_json::to_value(&event).expect("ListingUpdated should serialize");
        assert_eq!(value.pointer("/ListingUpdated/pane"), Some(&json!("right")));
        assert_eq!(value.pointer("/ListingUpdated/tab"), Some(&json!(3)));
        assert_eq!(
            value.pointer("/ListingUpdated/generation"),
            Some(&json!(42))
        );
        assert_eq!(value.pointer("/ListingUpdated/total"), Some(&json!(7)));
        let round_tripped: Event =
            serde_json::from_value(value).expect("ListingUpdated should deserialize");
        assert_eq!(round_tripped, event);
    }

    #[test]
    fn locations_changed_event_is_a_global_query_address_and_round_trips() {
        let event = Event::LocationsChanged { generation: 23 };
        let value = serde_json::to_value(&event).expect("LocationsChanged should serialize");
        assert_eq!(
            value,
            json!({"LocationsChanged": {"generation": 23}}),
            "the event must carry only the discovery generation"
        );
        let round_tripped: Event =
            serde_json::from_value(value).expect("LocationsChanged should deserialize");
        assert_eq!(round_tripped, event);
    }

    #[test]
    fn query_workspace_is_unit_and_hotlist_is_a_bounded_page_request() {
        assert_eq!(
            serde_json::to_value(Query::Workspace).expect("serialize"),
            json!("Workspace")
        );
        assert_eq!(
            serde_json::to_value(Query::hotlist()).expect("serialize"),
            json!({"Hotlist": {"offset": 0, "len": 50, "expected_revision": null, "filter": null}})
        );
        assert_eq!(
            serde_json::to_value(Query::TabHistory).expect("serialize"),
            json!("TabHistory")
        );
        assert_eq!(
            serde_json::to_value(Query::Locations).expect("serialize"),
            json!("Locations")
        );
    }

    /// `Query::Commands` carries an optional fuzzy `query` — omitted (or
    /// `None`) must still deserialize (`#[serde(default)]`), and an
    /// explicit query round-trips.
    #[test]
    fn query_commands_carries_an_optional_fuzzy_query() {
        let omitted: Query = serde_json::from_str(r#"{"Commands":{}}"#).expect("must deserialize");
        assert_eq!(omitted, Query::Commands { query: None });

        let with_query = Query::Commands {
            query: Some("swppn".into()),
        };
        let value = serde_json::to_value(&with_query).expect("serialize");
        assert_eq!(value.pointer("/Commands/query"), Some(&json!("swppn")));
        let round_tripped: Query = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, with_query);
    }

    /// `Query::ResolveChord` and its three-way [`ChordResolution`] answer —
    /// pinned separately from `Pending`/`Unbound` so a future change can't
    /// silently collapse them into each other.
    #[test]
    fn resolve_chord_and_its_three_outcomes_round_trip() {
        let query = Query::ResolveChord {
            sequence: vec!["Ctrl+K".into(), "Ctrl+S".into()],
        };
        let value = serde_json::to_value(&query).expect("serialize");
        assert_eq!(
            value.pointer("/ResolveChord/sequence"),
            Some(&json!(["Ctrl+K", "Ctrl+S"]))
        );
        let round_tripped: Query = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, query);

        for resolution in [
            ChordResolution::Command {
                id: "nav.parent".into(),
                args: Value::Null,
            },
            ChordResolution::Pending,
            ChordResolution::Unbound,
        ] {
            let result = QueryResult::ChordResolution(resolution.clone());
            let value = serde_json::to_value(&result).expect("serialize");
            let round_tripped: QueryResult = serde_json::from_value(value).expect("deserialize");
            assert_eq!(round_tripped, QueryResult::ChordResolution(resolution));
        }
    }

    #[test]
    fn hotlist_entry_round_trips_with_bounded_list() {
        let entries = vec![
            favorite_entry("projects", "/home/me/projects"),
            favorite_entry("downloads", "/home/me/downloads"),
        ];
        let window = favorites_window(entries);
        let result = QueryResult::Hotlist(window.clone());
        let value = serde_json::to_value(&result).expect("QueryResult::Hotlist serializes");
        let round_tripped: QueryResult =
            serde_json::from_value(value).expect("QueryResult::Hotlist deserializes");
        assert_eq!(round_tripped, QueryResult::Hotlist(window));
    }

    /// `QueryResult::Locations` carries a bounded list of [`LocationInfo`]
    /// (id/label/kind/root/raw capacity) — never directory listings.
    #[test]
    fn location_info_round_trips_with_bounded_list() {
        let entries = vec![
            LocationInfo {
                transport: Default::default(),
                id: "loc:/".into(),
                label: "/".into(),
                kind: LocationKind::System,
                root: VPathRepr::from("/"),
                availability: LocationAvailability::Available,
                total_bytes: Some(8 * 1024 * 1024),
                available_bytes: Some(2 * 1024 * 1024),
                smb_identity: None,
                capabilities: Some(LocationCapabilities {
                    set_mtime: true,
                    set_windows_attrs: false,
                    create_symlink: false,
                    create_hardlink: false,
                    create_junction: false,
                    set_posix_mode: true,
                }),
            },
            LocationInfo {
                transport: Default::default(),
                id: "loc:/mnt/nas".into(),
                label: "nas".into(),
                kind: LocationKind::Network,
                root: VPathRepr::from("/mnt/nas"),
                availability: LocationAvailability::Unknown,
                total_bytes: None,
                available_bytes: None,
                smb_identity: None,
                capabilities: None,
            },
        ];
        let result = QueryResult::Locations(entries.clone());
        let value = serde_json::to_value(&result).expect("QueryResult::Locations serializes");
        assert_eq!(value.pointer("/Locations/0/kind"), Some(&json!("System")));
        assert_eq!(value.pointer("/Locations/1/root"), Some(&json!("/mnt/nas")));
        assert_eq!(
            value.pointer("/Locations/0/total_bytes"),
            Some(&json!(8 * 1024 * 1024))
        );
        assert_eq!(
            value.pointer("/Locations/0/available_bytes"),
            Some(&json!(2 * 1024 * 1024))
        );
        assert!(value.pointer("/Locations/1/total_bytes").is_none());
        assert!(value.pointer("/Locations/1/available_bytes").is_none());
        assert!(
            value.pointer("/Locations/0/rows").is_none(),
            "locations must not carry listing rows"
        );
        let round_tripped: QueryResult =
            serde_json::from_value(value).expect("QueryResult::Locations deserializes");
        assert_eq!(round_tripped, QueryResult::Locations(entries));
    }

    #[test]
    fn tab_history_result_round_trips_back_and_forward_stacks() {
        let history = TabHistory {
            back: vec![PaneRoute::file("/a"), PaneRoute::file("/b")],
            forward: vec![PaneRoute::file("/c")],
        };
        let result = QueryResult::TabHistory(history.clone());
        let value = serde_json::to_value(&result).expect("QueryResult::TabHistory serializes");
        assert_eq!(
            value.pointer("/TabHistory/back"),
            Some(&json!([{"kind":"file", "path":"/a"}, {"kind":"file", "path":"/b"}]))
        );
        assert_eq!(
            value.pointer("/TabHistory/forward"),
            Some(&json!([{"kind":"file", "path":"/c"}]))
        );
        let round_tripped: QueryResult =
            serde_json::from_value(value).expect("QueryResult::TabHistory deserializes");
        assert_eq!(round_tripped, QueryResult::TabHistory(history));
    }

    /// `args_schema` is what lets a generic palette discover what shape of
    /// `args` a command expects — round-tripping a schema with an actual
    /// required property (not just `{"type": "null"}`) pins that arbitrary
    /// schema JSON survives, not merely a degenerate one.
    #[test]
    fn command_info_args_schema_round_trips_a_populated_schema() {
        let info = CommandInfo {
            id: "hotlist.go".into(),
            title: "Go to Hotlist Entry".into(),
            description: None,
            category: Category::Hotlist,
            bindings: Vec::new(),
            binding_details: Vec::new(),
            binding_args_schema: None,
            args_schema: json!({
                "type": "object",
                "required": ["name"],
                "properties": {"name": {"type": "string"}}
            }),
            unavailable_reason: None,
            requires_arguments: true,
            internal: false,
            favorites_import_sources: Vec::new(),
        };
        let value = serde_json::to_value(&info).expect("CommandInfo should serialize");
        let round_tripped: CommandInfo =
            serde_json::from_value(value).expect("CommandInfo should deserialize");
        assert_eq!(round_tripped, info);
        assert_eq!(
            round_tripped.args_schema.pointer("/required/0"),
            Some(&json!("name"))
        );
    }

    #[test]
    fn workspace_snapshot_round_trips() {
        let snapshot = WorkspaceSnapshot {
            active_side: PaneSide::Left,
            quick_view_enabled: false,
            editor_notice: None,
            compare_notice: None,
            left: PaneSnapshot {
                side: PaneSide::Left,
                tabs: vec![TabSnapshot {
                    tab: TabId::new(1),
                    route: PaneRoute::file(VPathRepr::from("/a")),
                    path: Some(VPathRepr::from("/a")),
                    sort_key: Some(SortKey::Name),
                    sort_direction: Some(SortDirection::Asc),
                    filter: None,
                    total: Some(3),
                    listing_kind: Some(ListingKind::Directory),
                    restore_previous_available: true,
                    locked: false,
                    git_quick_actions_available: false,
                    svn_quick_actions_available: false,
                    view_mode: crate::PaneViewMode::Details,
                    column_set: crate::ColumnSetId::Default,
                    grid_columns: 4,
                }],
                active_tab: TabId::new(1),
            },
            right: PaneSnapshot {
                side: PaneSide::Right,
                tabs: vec![TabSnapshot {
                    tab: TabId::new(2),
                    route: PaneRoute::file(VPathRepr::from("/b")),
                    path: Some(VPathRepr::from("/b")),
                    sort_key: Some(SortKey::Size),
                    sort_direction: Some(SortDirection::Desc),
                    filter: Some("*.rs".into()),
                    total: Some(1),
                    listing_kind: Some(ListingKind::FindResults),
                    restore_previous_available: false,
                    locked: false,
                    git_quick_actions_available: false,
                    svn_quick_actions_available: false,
                    view_mode: crate::PaneViewMode::Details,
                    column_set: crate::ColumnSetId::Default,
                    grid_columns: 4,
                }],
                active_tab: TabId::new(2),
            },
        };
        let result = QueryResult::Workspace(snapshot.clone());
        let value = serde_json::to_value(&result).expect("QueryResult::Workspace serializes");
        let round_tripped: QueryResult =
            serde_json::from_value(value).expect("QueryResult::Workspace deserializes");
        assert_eq!(round_tripped, QueryResult::Workspace(snapshot));
    }

    #[test]
    fn command_info_round_trips_with_bounded_list() {
        let commands = vec![
            // A command bound at MORE THAN ONE chord — the shape this
            // field exists for (`nav.parent` is genuinely both of these in
            // the shipped keymap). A single-element list here would not
            // discriminate this from the old single-`binding` shape.
            CommandInfo {
                id: "nav.parent".into(),
                title: "Parent Directory".into(),
                description: None,
                category: Category::Navigation,
                bindings: vec!["Backspace".into(), "Ctrl+PgUp".into()],
                binding_details: Vec::new(),
                binding_args_schema: None,
                args_schema: json!({"type": "null"}),
                unavailable_reason: None,
                requires_arguments: false,
                internal: false,
                favorites_import_sources: Vec::new(),
            },
            // An unbound command: empty, not a one-element list holding an
            // empty string.
            CommandInfo {
                id: "hotlist.go".into(),
                title: "Go to Hotlist Entry".into(),
                description: None,
                category: Category::Hotlist,
                bindings: Vec::new(),
                binding_details: Vec::new(),
                binding_args_schema: None,
                args_schema: json!({
                    "type": "object",
                    "required": ["name"],
                    "properties": {"name": {"type": "string"}}
                }),
                unavailable_reason: None,
                requires_arguments: true,
                internal: false,
                favorites_import_sources: Vec::new(),
            },
        ];
        let result = QueryResult::Commands(commands.clone());
        let value = serde_json::to_value(&result).expect("QueryResult::Commands serializes");
        assert_eq!(
            value.pointer("/Commands/0/bindings"),
            Some(&json!(["Backspace", "Ctrl+PgUp"])),
            "a multi-chord binding must serialize as a plain array of every chord, not one"
        );
        assert_eq!(
            value.pointer("/Commands/1/bindings"),
            Some(&json!([])),
            "an unbound command must serialize as an empty array, not [\"\"] or null"
        );
        let round_tripped: QueryResult =
            serde_json::from_value(value).expect("QueryResult::Commands deserializes");
        assert_eq!(round_tripped, QueryResult::Commands(commands));
    }

    /// `ApiError` round-trips equal through JSON — the "errors are
    /// representable on the wire" requirement's serialization scenario.
    #[test]
    fn api_error_round_trips_equal() {
        let error = ApiError {
            kind: ApiErrorKind::CursorIndexOutOfRange,
            target: Some("99".into()),
            reason: "cursor index 99 is out of range for the active view (3 row(s))".into(),
            action: Some("choose an index within the current view".into()),
        };
        let value = serde_json::to_value(&error).expect("ApiError should serialize");
        let round_tripped: ApiError =
            serde_json::from_value(value).expect("ApiError should deserialize");
        assert_eq!(round_tripped, error);
    }

    #[test]
    fn api_error_with_no_target_or_action_round_trips() {
        let error = ApiError {
            kind: ApiErrorKind::KeymapSyntax,
            target: None,
            reason: "invalid TOML".into(),
            action: None,
        };
        let value = serde_json::to_value(&error).expect("ApiError should serialize");
        let round_tripped: ApiError =
            serde_json::from_value(value).expect("ApiError should deserialize");
        assert_eq!(round_tripped, error);
    }

    #[test]
    fn hotlist_error_kinds_round_trip_without_collapsing() {
        for kind in [
            ApiErrorKind::HotlistSyntax,
            ApiErrorKind::HotlistUnsupportedVersion,
            ApiErrorKind::HotlistIo,
        ] {
            let error = ApiError {
                kind,
                target: Some("/tmp/hotlist.toml".into()),
                reason: "hotlist failure".into(),
                action: Some("fix the hotlist file".into()),
            };
            let value = serde_json::to_value(&error).expect("ApiError should serialize");
            let round_tripped: ApiError =
                serde_json::from_value(value).expect("ApiError should deserialize");
            assert_eq!(round_tripped, error);
        }
    }

    /// A fully populated submitted-query summary for the surface fixtures.
    fn find_query_info_example() -> FindQueryInfo {
        FindQueryInfo {
            skip_git_ignored: false,
            root: FindQueryText::bounded("/home/me/projects"),
            name: FindQueryText::bounded("*.md"),
            content: Some(FindQueryText {
                text: "hel".into(),
                truncated: true,
            }),
            match_case: true,
            regex: false,
            whole_words: true,
            target: FindQueryTarget::Files,
            size_min: Some(1),
            size_max: Some(4096),
            modified_within_days: Some(7),
            max_depth: Some(2),
            scope: FindScope::Custom,
            roots: vec![
                FindQueryRoot {
                    source: FindSource::Walk,
                    fallback_reason: None,
                    path: FindQueryText::bounded("/home/me/projects"),
                    remote: None,
                },
                FindQueryRoot {
                    source: FindSource::Walk,
                    fallback_reason: None,
                    path: FindQueryText::bounded("/net/files/team"),
                    remote: Some(RemoteRouteIdentity::Sftp {
                        host: "files.example".into(),
                        port: 22,
                        username: "me".into(),
                        root: "/".into(),
                        relative_path: "team".into(),
                    }),
                },
            ],
            name_mode: FindNameMode::Text,
            name_target: FindNameTarget::RelativePath,
            index: FindIndexMode::Off,
            name_match_case: true,
            content_mode: FindContentMode::NotContains,
            content_match_case: false,
            content_whole_word: true,
            extension_groups: vec!["documents".into()],
            modified: Some(FindModified::Range {
                from: Some("2026-03-28".into()),
                to: Some("2026-03-30".into()),
                timezone: "Europe/Ljubljana".into(),
            }),
            hidden: FindHidden::Exclude,
            exclude_files: vec!["*.tmp".into()],
            exclude_folders: vec![".git".into(), "node_modules".into()],
            search_archives: true,
            max_archive_depth: 2,
        }
    }

    #[test]
    fn find_criteria_error_kind_round_trips_with_its_field() {
        for problem in [
            FindCriteriaProblem::InvalidValue,
            FindCriteriaProblem::InvalidRegex,
            FindCriteriaProblem::Missing,
            FindCriteriaProblem::TooMany { max: 16 },
            FindCriteriaProblem::TooLong { max_bytes: 255 },
            FindCriteriaProblem::Contradicts {
                with: "regex".into(),
            },
        ] {
            let error = ApiError {
                kind: ApiErrorKind::InvalidFindCriteria {
                    field: "name_mode".into(),
                    problem,
                },
                target: Some("name_mode".into()),
                reason: "bad criterion".into(),
                action: None,
            };
            let value = serde_json::to_value(&error).expect("ApiError should serialize");
            let round_tripped: ApiError =
                serde_json::from_value(value).expect("ApiError should deserialize");
            assert_eq!(round_tripped, error);
        }
    }

    fn sample_job_detail() -> QueryResult {
        QueryResult::TransferDetail(Observation {
            transfer: None,
            archive_test: Some(ArchiveTestSummary {
                checked: 1,
                ok: 0,
                failures: vec![ArchiveTestFailure {
                    archive: "/src/test.zip".into(),
                    member: Some("document.txt".into()),
                    failure: ArchiveTestFailureKind::Corrupt("checksum mismatch".into()),
                }],
                overflow: 0,
            }),
            job_speed_limit: None,
            global_speed_limit: None,
            effective_speed_limit: None,
            waiting_for_speed_limit: None,
            route: RouteSummary::Transfer {
                sources: SourceSummary {
                    count: 2,
                    representative: VPathRepr::from("/src/a.txt"),
                },
                destination: VPathRepr::from("/dst"),
            },
            phase: Phase::Transferring,
            unit: WorkUnit::Bytes,
            total: WorkTotal::Known(4096),
            current_item: Some(CurrentItem {
                verification: None,
                path: VPathRepr::from("/src/a.txt"),
                total: WorkTotal::Known(2048),
                transferred: WorkTotal::Known(512),
            }),
            file_outcomes: FileOutcomes {
                succeeded: 1,
                skipped: 0,
                failed: 0,
                pending: 1,
                split_known: true,
            },
            timing: Timing {
                elapsed: ElapsedTime::KnownMs(1_500),
                rate_bytes_per_sec: Some(2_048),
                rate_files_per_sec: None,
                eta_ms: Some(750),
            },
            waiting: None,
            generation: 5,
        })
    }

    /// Task 7.7 / risk R8 / ADR-0004: every public wire type must be plain
    /// serializable data — no handles, pointers, shared memory, or
    /// callbacks. Proven structurally: a fully populated instance of every
    /// public type (via `PublicApiSurface`) round-trips through JSON and
    /// compares equal. A `#[serde(skip)]`ped field, or a field that failed
    /// to implement `Serialize`/`Deserialize` at all, would fail this —
    /// asserting mere trait presence would not.
    #[test]
    fn public_api_surface_round_trips_through_json() {
        let recent_draft = FindCriteriaDraft {
            skip_git_ignored: false,
            index: None,
            scope: FindScope::Custom,
            roots: vec![FindRoot {
                path: "/remote/sftp/files.example/22/me/reports".to_owned(),
                remote: Some(RemoteRouteIdentity::Sftp {
                    host: "files.example".to_owned(),
                    port: 22,
                    username: "me".to_owned(),
                    root: "/".to_owned(),
                    relative_path: "reports".to_owned(),
                }),
            }],
            name: "*.log".to_owned(),
            name_mode: FindNameMode::Wildcard,
            name_target: FindNameTarget::Name,
            name_match_case: false,
            content: None,
            content_mode: FindContentMode::Contains,
            content_match_case: false,
            content_whole_word: false,
            target: FindQueryTarget::All,
            extension_groups: Vec::new(),
            size_min: None,
            size_max: None,
            modified: None,
            hidden: FindHidden::Include,
            max_depth: None,
            exclude_files: Vec::new(),
            exclude_folders: Vec::new(),
            search_archives: false,
            max_archive_depth: FIND_ARCHIVE_DEPTH_DEFAULT,
        };
        let context = FolderOpenContext {
            source: CapturedFolderPane {
                pane: PaneSide::Left,
                tab: TabId::new(1),
                route_generation: 2,
            },
            other: CapturedFolderPane {
                pane: PaneSide::Right,
                tab: TabId::new(2),
                route_generation: 3,
            },
        };
        let destination = FolderResolveArgs {
            project: None,
            dynamic_resolution: None,
            favorite_id: Some("favorite-projects".into()),
            target: None,
            path: None,
            source: FolderSearchSource::Favorites,
            context: Some(context.clone()),
            side: Some(PairSide::Right),
        };
        let resolved_destination = ResolvedFolderDestination {
            project: None,
            alias: None,
            target: favorite_entry("reports", "/home/me/reports/2027").target,
            path: "/home/me/reports/2027".into(),
            source: FolderSearchSource::Favorites,
        };
        let dynamic_resolution = DynamicTargetResolution {
            intent: "preview-reports".into(),
            generation: 2,
            store_revision: "1:content".into(),
            source: DynamicResolveSource::Favorite {
                id: "reports".into(),
                side: None,
            },
            canonical_target: Some(FavoriteTarget::Template {
                template: "{home}/reports/{yyyy}".into(),
            }),
            canonical_template: Some("{home}/reports/{yyyy}".into()),
            class: Some(DynamicTargetClass::NoIo),
            status: DynamicResolutionStatus::Complete,
            progress: DynamicResolutionProgress::Normal,
            outcome: Some(DynamicResolutionOutcome::Resolved {
                destination: Box::new(resolved_destination.clone()),
            }),
            facts: DynamicResolutionFacts {
                local_date: Some("2027-01-01".into()),
                known_folders: vec![KnownFolder::Home],
                ..Default::default()
            },
            warnings: Vec::new(),
        };
        let missing_plan = MissingFolderPlan {
            resolved: resolved_destination.clone(),
            existing_ancestor: Some(favorite_entry("home", "/home/me").target),
            missing: vec![
                FavoritePathSegment::Text {
                    value: "reports".into(),
                },
                FavoritePathSegment::Text {
                    value: "2027".into(),
                },
            ],
            base: Some(favorite_entry("home", "/home/me").target),
            creatable: true,
            blocked_by: None,
        };
        let missing_error = ApiError {
            kind: ApiErrorKind::DynamicTarget {
                error: Box::new(DynamicTargetError::MissingFolder {
                    plan: Box::new(missing_plan.clone()),
                }),
            },
            target: Some("reports".into()),
            reason: "The resolved folder is missing".into(),
            action: Some("Create missing folders".into()),
        };
        let missing_creation = MissingFolderCreationResult {
            intent: "missing-reports".into(),
            status: MissingFolderCreationStatus::Failed,
            plan: missing_plan,
            created: vec![CreatedMissingFolder {
                segment: FavoritePathSegment::Text {
                    value: "reports".into(),
                },
                target: favorite_entry("reports", "/home/me/reports").target,
                job: JobId::new(7),
            }],
            current_job: Some(JobId::new(8)),
            error: Some(ApiError {
                kind: ApiErrorKind::Vfs,
                target: Some("/home/me/reports/2027".into()),
                reason: "Permission denied".into(),
                action: None,
            }),
            open: None,
            pair_open: None,
            resolution: Some(DynamicTargetResolution {
                outcome: Some(DynamicResolutionOutcome::Error {
                    error: missing_error,
                }),
                ..dynamic_resolution.clone()
            }),
        };
        let group_open_status = GroupOpenStatus {
            intent: "group-work-1".into(),
            generation: 3,
            status: DynamicResolutionStatus::Complete,
            progress: DynamicResolutionProgress::Normal,
            result: Some(Box::new(GroupOpenResult {
                group_id: "work".into(),
                pane: PaneSide::Left,
                eligible: 1,
                entries: vec![GroupEntryOutcome {
                    id: "reports".into(),
                    resolution: None,
                    outcome: PlaceOpenOutcome::Opened { tab: TabId::new(9) },
                }],
                not_attempted: 0,
                skipped_pair_ids: Vec::new(),
                skipped_pairs: 0,
                undo_available: true,
            })),
            error: None,
        };
        let file_color_rule: FileColorRule = serde_json::from_value(serde_json::json!({
            "id": "archives", "name": "Archives", "color": "orange", "extensions": ["zip"]
        }))
        .expect("file colour rule");
        let file_color_rules = FileColorRulesResult {
            rules: vec![],
            revision: "broken-revision".into(),
            status: FileColorLoadState::LoadFailed {
                path: "file-colors.toml".into(),
                message: "expected a rule table".into(),
            },
            limits: FileColorLimits {
                max_file_bytes: 64 * 1024,
                max_rules: 128,
                max_name_patterns: 256,
                max_pattern_chars: 255,
                max_preview_rows: 200,
            },
        };
        let surface = PublicApiSurface {
            trash_commands: TrashCommandContracts {
                open: TrashOpenArgs {
                    pane: Some(PaneSide::Left),
                },
                restore: TrashRestoreArgs {
                    capture: TrashCapture {
                        pane: PaneSide::Left,
                        tab: TabId::new(1),
                        inventory_generation: 1,
                        selection_revision: 1,
                    },
                    conflict_policy: Some(ConflictPolicy::Ask),
                },
                restore_to: TrashRestoreToArgs {
                    capture: TrashCapture {
                        pane: PaneSide::Left,
                        tab: TabId::new(1),
                        inventory_generation: 1,
                        selection_revision: 1,
                    },
                    destination: Some(VPathRepr::from("/recovered")),
                    conflict_policy: Some(ConflictPolicy::Rename),
                },
                purge: TrashPurgeArgs {
                    capture: TrashCapture {
                        pane: PaneSide::Left,
                        tab: TabId::new(1),
                        inventory_generation: 1,
                        selection_revision: 1,
                    },
                    confirmed: true,
                },
                empty: TrashEmptyArgs {
                    capture: TrashCapture {
                        pane: PaneSide::Left,
                        tab: TabId::new(1),
                        inventory_generation: 1,
                        selection_revision: 1,
                    },
                    confirmed: true,
                },
            },
            query_result_trash_window: QueryResult::TrashWindow(TrashWindow {
                pane: PaneSide::Left,
                tab: TabId::new(1),
                generation: 1,
                selection_revision: 1,
                total: 1,
                filtered_total: 1,
                truncated: false,
                total_seen: 1,
                loading: false,
                sort: TrashSort::default(),
                filter: String::new(),
                cursor: Some("v1:fake:1".into()),
                selected_count: 0,
                sources: vec![TrashSourceStatus {
                    id: "home".into(),
                    label: "Trash".into(),
                    state: TrashSourceState::Complete,
                    detail: None,
                    orphan_info_count: 0,
                    malformed_count: 0,
                }],
                support: TrashPlatformSupport::Supported,
                rows: vec![TrashRow {
                    key: "v1:fake:1".into(),
                    name: "report.txt".into(),
                    original_location: Some("/docs/report.txt".into()),
                    deleted_at_secs: Some(1_700_000_000),
                    size_bytes: Some(12),
                    kind: TrashItemKind::File,
                    source_id: "home".into(),
                    source_label: "Trash".into(),
                    can_restore_original: true,
                    selected: false,
                }],
            }),
            event_trash_updated: Event::TrashUpdated {
                pane: PaneSide::Left,
                tab: TabId::new(1),
                generation: 1,
            },
            query_result_file_color_rules: QueryResult::FileColorRules(file_color_rules.clone()),
            query_result_file_color_preview: QueryResult::FileColorPreview(Box::new(
                FileColorPreviewResult {
                    window: None,
                    issues: vec![FileColorValidationIssue {
                        path: "file-colors.toml".into(),
                        rule_index: Some(1),
                        rule_id: Some("archives".into()),
                        field: "min_size/max_size".into(),
                        message: "size range is empty".into(),
                        fix: "make min_size smaller".into(),
                    }],
                },
            )),
            query_result_file_color_rules_saved: QueryResult::FileColorRulesSaved(
                FileColorSaveResult {
                    revision: "draft-revision".into(),
                    rules: vec![file_color_rule],
                    stored: Some(file_color_rules),
                },
            ),
            folder_tree_commands: FolderTreeCommandContracts {
                node: TreeNodeArgs::default(),
                cursor: TreeCursorArgs {
                    view: Some("left".into()),
                    movement: TreeCursorMove::Down,
                    rows: None,
                },
                open: TreeOpenArgs {
                    node: TreeNodeArgs {
                        path: Some("/work".into()),
                        ..TreeNodeArgs::default()
                    },
                    target: TreeOpenTarget::Other,
                },
            },
            compare_files_args: CompareFilesArgs::default(),
            archive_unlock_args: None,
            pack_args: PackArgs {
                name: "fixture.zip".into(),
                encryption: None,
                password: None,
                no_compression: false,
            },
            unpack_args: UnpackArgs {
                dest: Some(VPathRepr::from("/out")),
                each_to_separate_subdir: true,
                preserve_paths: false,
                filter: Some("*.txt".into()),
                conflict_policy: Some(ConflictPolicy::Skip),
            },
            archive_test_args: ArchiveTestArgs,
            change_attributes_args: ChangeAttributesArgs {
                targets: vec![VPathRepr::from("/home/me/projects/readme.md")],
                recursive: false,
                mtime: Some(1_700_000_000),
                atime: None,
                set_now: false,
                reference_path: None,
                read_only: Some(false),
                hidden: None,
                archive: Some(true),
                posix_mode: Some(0o644),
            },
            split_file_args: SplitFileArgs {
                source: Some(VPathRepr::from("/home/me/projects/movie.bin")),
                destination_dir: Some(VPathRepr::from("/home/me/parts")),
                part_size_bytes: 102_400,
                manifest: SplitManifestKind::Sha256,
            },
            combine_files_args: CombineFilesArgs {
                starter: Some(VPathRepr::from("/home/me/parts/movie.bin.001")),
                parts: Vec::new(),
                destination: Some(VPathRepr::from("/home/me/rebuilt.bin")),
                verify_manifest: true,
            },
            sync_start_args: SyncStartArgs::default(),
            sync_set_action_args: SyncSetActionArgs { relative_path: "a.txt".into(), action: SyncAction::Skip },
            sync_apply_args: SyncApplyArgs { plan_digest: "reviewed".into() },
            favorites_interchange: FavoritesInterchangeContracts {
                preview: FavoritesImportPreviewArgs {
                    source: FavoritesImportSource::TotalCommander,
                    path: Some("/imports/wincmd.ini".into()),
                    options: FavoritesImportOptions::default(),
                },
                apply: FavoritesImportApplyArgs {
                    preview: "preview-1".into(),
                    expected_revision: "r1".into(),
                    select: None,
                    select_all: false,
                    exclude: Vec::new(),
                },
                cancel: FavoritesImportCancelArgs {
                    preview: "preview-1".into(),
                },
                export: FavoritesExportArgs {
                    format: FavoritesExportFormat::Quickthorn,
                    path: "/exports/favorites.toml".into(),
                    overwrite: false,
                },
            },
            query_result_project_places: QueryResult::ProjectPlaces(ProjectPlacesSnapshot {
                state: ProjectPlacesState {
                    status: ProjectPlacesStatus::Active,
                    root: Some("/work/quickthorn".into()),
                    file: Some("/work/quickthorn/.quickthorn/places.toml".into()),
                    revision: "project-7".into(),
                    diagnostics: Vec::new(),
                },
                entries: vec![ProjectPlaceEntry {
                    id: ProjectPlaceIdentity("project-docs".into()),
                    label: "Docs".into(), group: Some("Build".into()),
                    relative_target: "docs".into(), destination: "/work/quickthorn/docs".into(),
                }],
            }),
            event_project_places: Event::ProjectPlacesChanged {
                pane: PaneSide::Left, revision: "project-7".into(),
            },
            project_places_contracts: ProjectPlacesContracts {
                document: ProjectPlacesDocument {
                    version: PROJECT_PLACES_VERSION,
                    place: vec![ProjectPlaceDefinition {
                        label: "Docs".into(), target: "docs".into(), group: Some("Build".into()),
                    }],
                },
                show_file: ProjectPlacesShowFileArgs { context: context.source.clone() },
                add_favorite: ProjectPlaceAddFavoriteArgs {
                    context: context.source.clone(), id: ProjectPlaceIdentity("project-docs".into()),
                },
            },
            query_result_favorite_target_resolution: QueryResult::FavoriteTargetResolution(dynamic_resolution),
            query_result_missing_folder_creation: QueryResult::MissingFolderCreation(Box::new(missing_creation)),
            query_result_group_open_status: QueryResult::GroupOpenStatus(Box::new(group_open_status)),
            find_alias_expectation: FindAliasExpectation {
                root_index: 0,
                expectation: AliasPathExpectation { dynamic_resolution: None,
                    text: "@projects/".into(),
                    store_revision: "1:content".into(),
                    target: favorite_entry("projects", "/home/me/projects").target,
                    directory_intent: true,
                    bare: true,
                },
            },
            favorite_binding_args: FavoriteBindingArgs {
                id: "favorite-projects".into(),
            },
            query_result_folder_quick_menu: QueryResult::FolderQuickMenu(FolderQuickMenu {
                project: None,
                store_revision: "1:content".into(),
                store: FavoriteStoreState::Loaded,
                bindings: FolderPickerBindings::default(),
                sections: vec![FolderQuickMenuSection::Group {
                    id: "work".into(),
                    name: "Work".into(),
                    rows: vec![FolderQuickMenuRow {
                        health: None,
                        identity: None,
                        project: None,
                        group: None,
                        dynamic: None,
                        id: "favorite-projects".into(),
                        name: "Projects".into(),
                        path: "/home/me/projects".into(),
                        target: favorite_entry("projects", "/home/me/projects").target,
                        favorite_id: Some("favorite-projects".into()),
                        source: FolderSearchSource::Favorites,
                        quick_key: Some(1),
                        bindings: vec!["Meta+H".into()],
                        availability: FolderAvailability::Ready,
                    }],
                }],
                quick_keys: vec![FavoriteQuickKey {
                    slot: 1,
                    id: "favorite-projects".into(),
                    name: "Projects".into(),
                }],
                favorites_total: 1,
                favorites_shown: 1,
                favorites_omitted: 0,
            }),
            query_result_binding_preview: QueryResult::BindingPreview(BindingPreview {
                chord: "Meta+Space".into(),
                command: "hotlist.go".into(),
                args: json!({"id":"favorite-projects"}),
                target: Some(FavoriteBindingTarget::Favorite {
                    id: "favorite-projects".into(),
                    name: "Projects".into(),
                }),
                compositions: [
                    BindingPreviewComposition::Desktop,
                    BindingPreviewComposition::Terminal,
                ]
                .into_iter()
                .map(|composition| BindingPreviewMap {
                    composition,
                    displaced_bindings: vec![DisplacedCommandBinding {
                        command: "hotlist.go".into(),
                        binding: CommandBindingDetail {
                            chord: "Meta+Space".into(),
                            args: json!({"id":"old"}),
                            target: Some(FavoriteBindingTarget::Missing { id: "old".into() }),
                        },
                    }],
                    shadowing_prefix: None,
                    quick_key_overlap: None,
                })
                .collect(),
                host_warnings: vec![BindingHostWarning {
                    host: BindingPreviewHost::Macos,
                    chord: "Meta+Space".into(),
                    reason: "The host documents this shortcut to open Spotlight or the configured input-source action; it may intercept it before Quickthorn.".into(),
                    documentation: "https://support.apple.com/en-ie/102650".into(),
                }],
            }),
            favorite_commands: FavoriteCommandContracts {
                relocate: HotlistRelocateArgs {
                    id: "favorite-projects".into(),
                    token: "0123456789abcdef0123456789abcdef".into(),
                    choice: FavoriteRelocationChoice::UpdateAndOpen,
                    expected_revision: "7:0123456789abcdef".into(),
                },
                create_missing_folder: HotlistCreateMissingFolderArgs {
                    id: "reports".into(),
                    expected: resolved_destination.target,
                    capture: context.clone(),
                    intent: "missing-reports".into(),
                    confirmed: true,
                    mode: FolderOpenMode::Current,
                    side: None,
                    pair_mode: None,
                    swap: false,
                },
                add: HotlistAddArgs::Fields(Box::new(HotlistAddFields {
                    native_variables: NativeVariablePolicy::default(),
                    dropped_folder: None,
                    saved_connection_id: None,
                    folder_context: None,
                    source: Some(context.source.clone()),
                    record: None,
                    both_panes: Some(context.clone()),
                    expected_revision: Some("1:content".into()),
                })),
                go: HotlistGoCommandArgs::Fields(Box::new(HotlistGoArgs {
                    expected: None,
                    expected_pair: None,
                    intent: None,
                    generation: 0,
                    id: Some("favorite-projects".into()),
                    name: None,
                    context: Some(context.clone()),
                    mode: FolderOpenMode::Other,
                    pair_mode: Some(PairOpenMode::CurrentTabs),
                    swap: true,
                    side: None,
                })),
                open_group: HotlistOpenGroupArgs {
                    intent: None,
                    generation: 0,
                    group_id: "group-work".into(),
                    context: Some(context.clone()),
                    accept_truncation: true,
                },
                fold_groups: HotlistFoldGroupsArgs {
                    folded: true,
                    group_ids: vec!["group-work".into()],
                    all: false,
                },
                mutate: FavoriteMutationArgs {
                    native_variables: NativeVariablePolicy::default(),
                    expected_revision: "1:content".into(),
                    mutation: FavoriteMutation::Edit {
                        record: FavoriteRecord {
                            id: "favorite-projects".into(),
                            name: "Projects".into(),
                            place: FavoritePlace::Pair {
                                left: FavoritePlaceTarget {
                                    target: favorite_entry("projects", "/home/me/projects")
                                        .target,
                                    view: Some(FavoriteViewPreset {
                                        sort: Some(FavoriteViewSort {
                                            key: FavoriteSortKey::Mtime,
                                            direction: FavoriteSortDirection::Desc,
                                        }),
                                        filter: Some(".log".into()),
                                        hidden: Some(FavoriteHiddenEntries::Show),
                                        landing: Some(FavoriteLanding::NewestFile),
                                    }),
                                },
                                right: FavoriteTarget::SavedConnection {
                                    connection_id: "conn-b".into(),
                                    relative_path: "reports".into(),
                                }
                                .into(),
                            },
                            group_id: None,
                            alias: Some("proj".into()),
                            quick_key: Some(1),
                        },
                    },
                },
                resolve: destination.clone(),
                complete: FolderCompletionArgs { dynamic_resolution: None,
                    intent: "complete-projects".into(),
                    generation: 1,
                    text: "/home/me/pro".into(),
                    context: context.clone(),
                    len: 50,
                },
                cancel: FolderCancelArgs {
                    intent: "complete-projects".into(),
                },
                open: FolderOpenArgs {
                    expected: None,
                    generation: 0,
                    alias_expectation: None,
                    destination,
                    context: context.clone(),
                    mode: FolderOpenMode::OtherNewTab,
                    existing_tab: None,
                    intent: "open-projects-1".into(),
                },
            },
            query_result_favorite_mutation: QueryResult::FavoriteMutation(FavoriteMutationResult {
                revision: "2:content".into(),
                record_id: Some("favorite-projects".into()),
                changed: true,
                undo_token: Some("undo-1".into()),
            }),
            query_result_favorite_relocation: QueryResult::FavoriteRelocation(Box::new(
                HotlistRelocateResult::Updated {
                    mutation: FavoriteMutationResult {
                        revision: "3:0123456789abcdef".into(),
                        record_id: Some("favorite-projects".into()),
                        changed: true,
                        undo_token: Some("undo-relocation-3".into()),
                    },
                    open: FolderOpenResult {
                        relocation: None,
                        resolution: None,
                        intent: "relocated-projects-1".into(),
                        status: FolderWorkStatus::Pending,
                        tab: Some(TabId::new(3)),
                        error: None,
                        connection_attempt: Some(9),
                        offer_forget: false,
                    },
                },
            )),
            query_result_folder_destination: QueryResult::FolderDestination(
                ResolvedFolderDestination {
                    project: None,
                    alias: None,
                    target: favorite_entry("projects", "/home/me/projects").target,
                    path: "/home/me/projects".into(),
                    source: FolderSearchSource::Favorites,
                },
            ),
            query_result_folder_favorite_draft: QueryResult::FolderFavoriteDraft(
                FolderFavoriteDraft {
                    source: context.source.clone(),
                    name: "deep".into(),
                    saved_id: None,
                    target: None,
                    connection: Some(FolderRemoteDraft {
                        transport: Default::default(),
                        kind: ConnectionKind::Sftp,
                        host: "fixture.local".into(),
                        port: Some(22),
                        username: Some("quickthorn".into()),
                        remote_root: Some("/base".into()),
                        share: None,
                        relative_path: "deep".into(),
                    }),
                },
            ),
            query_result_folder_open: QueryResult::FolderOpen(FolderOpenResult {
                relocation: None,
                resolution: None,
                intent: "open-projects-1".into(),
                status: FolderWorkStatus::Pending,
                tab: None,
                error: None,
                connection_attempt: None,
                offer_forget: false,
            }),
            query_result_pair_open: QueryResult::PairOpen(PairOpenResult {
                resolutions: None,
                id: "favorite-projects".into(),
                mode: PairOpenMode::NewTabs,
                swapped: false,
                left: PairSideOutcome {
                    pane: PaneSide::Left,
                    outcome: PlaceOpenOutcome::Reused { tab: TabId::new(3) },
                },
                right: PairSideOutcome {
                    pane: PaneSide::Right,
                    outcome: PlaceOpenOutcome::PendingConnection {
                        intent: "pair-right-1".into(),
                        tab: Some(TabId::new(4)),
                        connection_attempt: Some(9),
                    },
                },
                undo_available: true,
            }),
            query_result_group_open: QueryResult::GroupOpen(GroupOpenResult {
                group_id: "group-work".into(),
                pane: PaneSide::Left,
                eligible: 20,
                entries: vec![
                    GroupEntryOutcome {
                        resolution: None,
                        id: "favorite-projects".into(),
                        outcome: PlaceOpenOutcome::Opened { tab: TabId::new(5) },
                    },
                    GroupEntryOutcome {
                        resolution: None,
                        id: "favorite-legacy".into(),
                        outcome: PlaceOpenOutcome::Skipped {
                            reason: PlaceSkipReason::NeedsRepair {
                                reason: "Choose its connection".into(),
                            },
                        },
                    },
                    GroupEntryOutcome {
                        resolution: None,
                        id: "favorite-gone".into(),
                        outcome: PlaceOpenOutcome::Failed {
                            error: ApiError {
                                kind: ApiErrorKind::Vfs,
                                target: Some("/gone".into()),
                                reason: "not found".into(),
                                action: None,
                            },
                            tab: None,
                        },
                    },
                    GroupEntryOutcome {
                        resolution: None,
                        id: "favorite-stale".into(),
                        outcome: PlaceOpenOutcome::Stale { tab: None },
                    },
                    GroupEntryOutcome {
                        resolution: None,
                        id: "favorite-remote".into(),
                        outcome: PlaceOpenOutcome::Failed {
                            error: ApiError {
                                kind: ApiErrorKind::Vfs,
                                target: Some("connection:conn-b/deep".into()),
                                reason: "connection lost after acceptance".into(),
                                action: None,
                            },
                            tab: Some(TabId::new(6)),
                        },
                    },
                ],
                not_attempted: 4,
                skipped_pair_ids: vec!["pair-import".into()],
                skipped_pairs: 1,
                undo_available: true,
            }),
            query_result_place_availability: QueryResult::PlaceAvailability(PlaceAvailability {
                add_both_panes: PlaceCommandState::Unavailable {
                    reasons: vec![PlaceUnavailable::PaneNotDurable {
                        pane: PaneSide::Right,
                    }],
                },
                open_group: Some(PlaceCommandState::Unavailable {
                    reasons: vec![PlaceUnavailable::GroupEmpty {
                        group_id: "group-work".into(),
                    }],
                }),
                undo_open: PlaceCommandState::Unavailable {
                    reasons: vec![PlaceUnavailable::NoReceipt],
                },
            }),
            query_result_undo_open: QueryResult::UndoOpen(UndoOpenResult {
                tabs: vec![
                    UndoOpenTab {
                        pane: PaneSide::Left,
                        tab: TabId::new(5),
                        outcome: UndoOpenTabOutcome::Closed,
                    },
                    UndoOpenTab {
                        pane: PaneSide::Right,
                        tab: TabId::new(2),
                        outcome: UndoOpenTabOutcome::Returned,
                    },
                    UndoOpenTab {
                        pane: PaneSide::Right,
                        tab: TabId::new(4),
                        outcome: UndoOpenTabOutcome::Changed,
                    },
                ],
                reactivated: vec![TabId::new(1)],
                focus: PaneSide::Left,
            }),
            query_result_folder_completion: QueryResult::FolderCompletion(FolderCompletionWindow {
                intent: "complete-projects".into(),
                generation: 1,
                text: "/home/me/pro".into(),
                status: FolderWorkStatus::Complete,
                rows: vec![FolderCompletionRow {
                    name: "projects".into(),
                    destination: ResolvedFolderDestination {
                        project: None,
                        alias: None,
                        target: favorite_entry("projects", "/home/me/projects").target,
                        path: "/home/me/projects".into(),
                        source: FolderSearchSource::All,
                    },
                }],
                scanned: 4,
                incomplete: false,
                error: None,
            }),
            query_result_folder_context: QueryResult::FolderContext(context),
            query_result_folder_search: QueryResult::FolderSearch(FolderSearchWindow {
                project: None,
                entry: Some(FolderEntryObservation::Search),
                mode: FolderSearchMode::Browse,
                generation: 0,
                path_input: false,
                bindings: FolderPickerBindings::default(),
                revision: "folders:query-1".into(),
                store_revision: "1:content".into(),
                offset: 0,
                total: 1,
                rows: vec![FolderSearchRow {
                    health: None,
                    identity: None,
                    project: None,
                    dynamic: None,
                    alias: Some("src".into()),
                    alias_token: None,
                    bindings: vec!["Meta+H".into()],
                    destination: None,
                    availability: FolderAvailability::Ready,
                    id: "favorite-projects".into(),
                    name: "Projects".into(),
                    path: "/home/me/projects".into(),
                    target: favorite_entry("projects", "/home/me/projects").target,
                    favorite_id: Some("favorite-projects".into()),
                    group: Some("Work".into()),
                    quick_key: Some(1),
                    recent: true,
                    suggested: false,
                    existing_tabs: vec![FolderExistingTab {
                        pane: PaneSide::Left,
                        tab: TabId::new(1),
                        route_generation: 2,
                    }],
                    switch_tab: None,
                    view: None,
                    connection: None,
                }],
                diagnostic: None,
                more: false,
                text: "proj".into(),
                source: FolderSearchSource::All,
                quick_keys: vec![FavoriteQuickKey {
                    slot: 1,
                    id: "favorite-projects".into(),
                    name: "Projects".into(),
                }],
                pairs: vec![FolderSearchPairRow {
                    health: None,
                    identity: None,
                    alias_token: None,
                    id: "pair-projects".into(),
                    name: "Projects and builds".into(),
                    alias: None,
                    group: Some("Work".into()),
                    quick_key: None,
                    bindings: Vec::new(),
                    left: FavoritePairSideRow {
                        dynamic: None,
                        side: PairSide::Left,
                        path: "/home/me/projects".into(),
                        target: favorite_entry("projects", "/home/me/projects").target,
                        view: None,
                        availability: FolderAvailability::Ready,
                    },
                    right: FavoritePairSideRow {
                        dynamic: None,
                        side: PairSide::Right,
                        path: "/home/me/builds".into(),
                        target: favorite_entry("builds", "/home/me/builds").target,
                        view: Some(FavoriteViewPreset {
                            landing: Some(FavoriteLanding::NewestFile),
                            ..FavoriteViewPreset::default()
                        }),
                        availability: FolderAvailability::Ready,
                    },
                }],
                pairs_total: 1,
                groups: vec![FavoriteGroupSummary {
                    id: "group-work".into(),
                    name: "Work".into(),
                    eligible: 1,
                    pairs: 1,
                }],
                outline: Some(FolderOutline {
                    total: 3,
                    initial: Some(1),
                    sections: vec![FolderOutlineSection {
                        kind: FolderOutlineSectionKind::Group,
                        id: Some("group-work".into()),
                        name: Some("Work".into()),
                        offset: 0,
                        count: 2,
                        eligible: 1,
                        folded: false,
                    }],
                    items: vec![
                        FolderOutlineItem::Heading { section: 0 },
                        FolderOutlineItem::Folder { row: 0 },
                        FolderOutlineItem::Pair { pair: 0 },
                    ],
                    fold_diagnostic: None,
                }),
            }),
            command: Command::Execute {
                binding_chord: Some("Ctrl+K,S".into()),
                id: "select.pattern".into(),
                args: json!({"pattern": "*.rs"}),
            },
            cursor_to_args: CursorToArgs {
                index: 17,
                generation: Some(23),
            },
            view_search_args: ViewSearchArgs {
                target: ViewTarget::QuickView,
                needle: "hello".into(),
                match_case: true,
                regex: false,
                anchor_line: Some(3),
            },
            view_target_args: ViewTargetArgs {
                target: ViewTarget::View,
            },
            view_search_navigate_args: ViewSearchNavigateArgs {
                target: ViewTarget::QuickView,
                wrap: true,
            },
            view_goto_line_args: ViewGotoLineArgs {
                target: ViewTarget::QuickView,
                line: 9,
            },
            view_pdf_page_args: ViewPdfPageArgs {
                target: ViewTarget::QuickView,
                action: PdfPageAction::Goto { page: 2 },
            },
            suggestion_contracts: FolderSuggestionContracts {
                forget_args: ForgetSuggestionArgs {
                    path: favorite_entry("projects", "/home/me/projects").target,
                    exclude: None,
                },
                clear_args: ClearSuggestionsArgs {},
                forget_outcome: ForgetSuggestionOutcome::Forgotten,
                clear_outcome: ClearSuggestionsOutcome { removed: 137 },
                settings_transition: SuggestionSettingsTransition::Deleted {},
                exclusion_purge: ExclusionPurgeOutcome::Completed,
                observation: FolderSuggestionsWindow {
                    records: Vec::new(),
                    total: 0,
                    more: false,
                    epoch: 0,
                    status: FolderSuggestionsStatus::InactiveBackupFailed {},
                },
            },
            query_result_forget_suggestion: QueryResult::ForgetSuggestion(
                ForgetSuggestionOutcome::ForgottenAndExcluded,
            ),
            query_result_clear_suggestions: QueryResult::ClearSuggestions(
                ClearSuggestionsOutcome { removed: 2 },
            ),
            query: Query::ListWindow {
                tab: TabId::new(7),
                offset: 0,
                len: 50,
            },
            query_result_window: QueryResult::Window(WindowResult {
selection_context: None,
quick_search: None,
                usage: None,
                svn: None,
                columns: None,
                view_mode: Default::default(),
                timeline: None,
                sections: None,
                thumbnails: None,
                git: None,
                initial_read_count: None,
                file_colors_recheck_at: None,
                source_id: 0,
                rows: vec![Row {
                    name: "src".into(),
                    size: 0,
                    is_dir: true,
                    is_symlink: false,
                    is_hidden: false,
                    mtime: Some(1_700_000_000),
                    selected: true,
                    pending_cut: true, dir_size_computed: false, dir_size_pending: false, is_parent: false,
                    match_line: None,
                    match_column: None,
                    entry_token: Some("oid:0000000000000001".into()),
                    file_color: None,
                    content_identity: None,
                    entry_kind: None,
                }],
                total: 1,
                generation: 5,
                cursor_index: Some(0),
                complete: false,
                enumeration_phase: EnumerationPhase::Slow,
                has_parent_entry: false, listing_error: None,
            }),
            query_result_workspace: QueryResult::Workspace(WorkspaceSnapshot {
                active_side: PaneSide::Left,
                quick_view_enabled: false,
                editor_notice: None,
                compare_notice: None,
                left: PaneSnapshot {
                    side: PaneSide::Left,
                    tabs: vec![TabSnapshot {
                        tab: TabId::new(1),
                        route: PaneRoute::file(VPathRepr::from("/a")),
                        path: Some(VPathRepr::from("/a")),
                        sort_key: Some(SortKey::Name),
                        sort_direction: Some(SortDirection::Asc),
                        filter: Some("*.rs".into()),
                        total: Some(3),
                        listing_kind: Some(ListingKind::Directory),
                        restore_previous_available: true,
                        locked: false,
                        git_quick_actions_available: false,
                        svn_quick_actions_available: false,
                        view_mode: crate::PaneViewMode::Details,
                        column_set: crate::ColumnSetId::Default,
                        grid_columns: 4,
                    }],
                    active_tab: TabId::new(1),
                },
                right: PaneSnapshot {
                    side: PaneSide::Right,
                    tabs: vec![TabSnapshot {
                        tab: TabId::new(2),
                        route: PaneRoute::file(VPathRepr::from("/b")),
                        path: Some(VPathRepr::from("/b")),
                        sort_key: Some(SortKey::Size),
                        sort_direction: Some(SortDirection::Desc),
                        filter: None,
                        total: Some(0),
                        listing_kind: Some(ListingKind::FindResults),
                        restore_previous_available: false,
                        locked: false,
                        git_quick_actions_available: false,
                        svn_quick_actions_available: false,
                        view_mode: crate::PaneViewMode::Details,
                        column_set: crate::ColumnSetId::Default,
                        grid_columns: 4,
                    }],
                    active_tab: TabId::new(2),
                },
            }),
            query_result_pane_chrome: QueryResult::PaneChrome(PaneChromeSnapshot {
                source_id: None,
                path: VPathRepr::from("/docs"),
                breadcrumbs: vec![BreadcrumbItem {
                    label: "/".into(),
                    target: VPathRepr::from("/"),
                }],
                provider_kind: ProviderKind::Virtual,
                provider_label: "Virtual".into(),
                capacity: Some(PaneCapacity {
                    total_bytes: 8 * 1024 * 1024,
                    available_bytes: 3 * 1024 * 1024,
                }),
                sort_key: SortKey::Size,
                sort_direction: SortDirection::Desc,
                filter: Some("*.rs".into()),
                listing_kind: ListingKind::FindResults,
                find_results: Some(FindResultsInfo {
                    root: "/docs".into(),
                    roots: vec!["/docs".into()],
                    pattern: "*.rs".into(),
                    total: 3,
                    sorted: false,
                }),
                saved_folder: Some(SavedFolderState::Saved {
                    id: "favorite-projects".into(),
                    name: "Projects".into(),
                    group: Some("Work".into()),
                    other_names: vec!["Alias".into(), "Second alias".into(), "Third alias".into()],
                    other_count: 4,
                }),
                git_revision: None,
            }),
            query_result_selection_summary: QueryResult::SelectionSummary(SelectionSummary {
                selected_count: 10_000,
                hidden_selected_count: 4,
                known_bytes: 1_234_567,
                unknown_size_count: 2,
                revision: 11,
            }),
            query_result_context_scope: QueryResult::ContextScope(ContextScope {
                count: 2,
                name: "charlie.log".into(),
                token: 7,
                revision: 11,
                parent_only: false,
                folder: Some(FolderTarget {
                    pane: PaneSide::Left,
                    tab: TabId::new(3),
                    source_id: 9,
                    path: "/docs".into(),
                }),
            }),
            query_result_commands: QueryResult::Commands(vec![CommandInfo {
                id: "hotlist.go".into(),
                title: "Go to Hotlist Entry".into(),
                description: None,
                category: Category::Hotlist,
                bindings: vec!["Ctrl+D".into(), "Meta+H".into()],
                binding_details: vec![
                    CommandBindingDetail {
                        chord: "Ctrl+D".into(),
                        args: Value::Null,
                        target: None,
                    },
                    CommandBindingDetail {
                        chord: "Meta+H".into(),
                        args: json!({"id":"favorite-projects"}),
                        target: Some(FavoriteBindingTarget::Favorite {
                            id: "favorite-projects".into(),
                            name: "Projects".into(),
                        }),
                    },
                ],
                binding_args_schema: Some(
                    serde_json::to_value(schemars::schema_for!(FavoriteBindingArgs))
                        .expect("binding schema"),
                ),
                args_schema: serde_json::to_value(schemars::schema_for!(HotlistGoCommandArgs))
                    .expect("execution schema"),
                unavailable_reason: None,
            requires_arguments: false,
            internal: false,
            favorites_import_sources: Vec::new(),
            }]),
            query_result_hotlist: QueryResult::Hotlist(favorites_window(vec![{
                let mut entry = favorite_entry("projects", "/home/me/projects");
                entry.id = "favorite-projects".into();
                entry.name = "Projects".into();
                entry.bindings = vec!["Meta+H".into()];
                entry
            }])),
            query_result_locations: QueryResult::Locations(vec![LocationInfo {
transport: Default::default(),
                id: "loc:/".into(),
                label: "/".into(),
                kind: LocationKind::System,
                root: VPathRepr::from("/"),
                availability: LocationAvailability::Available,
                total_bytes: Some(8 * 1024 * 1024),
                available_bytes: Some(2 * 1024 * 1024),
                smb_identity: None,
                capabilities: Some(LocationCapabilities {
                    set_mtime: true,
                    set_windows_attrs: false,
                    create_symlink: false,
                    create_hardlink: false,
                    create_junction: false,
                    set_posix_mode: true,
                }),
            }]),
            query_result_location_capabilities: QueryResult::LocationCapabilities(
                LocationCapabilities {
                    set_mtime: true,
                    set_windows_attrs: true,
                    create_symlink: false,
                    create_hardlink: false,
                    create_junction: false,
                    set_posix_mode: false,
                },
            ),
            query_result_discovered_locations: QueryResult::DiscoveredLocations(
                DiscoveredLocations {
                    candidates: vec![DiscoveredLocationCandidate {
                        instance_name: "dev-box".into(),
                        service_type: "_sftp-ssh._tcp.local.".into(),
                        host: "dev-box.local.".into(),
                        port: 22,
                        kind: DiscoveredKind::Sftp,
                        location_id: None,
                        hint: "Connect with SFTP".into(),
                    }],
                    errors: vec![DiscoveryError {
                        service_type: "_smb._tcp.local.".into(),
                        reason: "browse refused".into(),
                    }],
                },
            ),
            query_result_smb_mount_assistance: QueryResult::SmbMountAssistance(
                SmbMountAssistance {
                    os: "linux".into(),
                    url: "smb://nas.local/Team%20Files".into(),
                    command: "gio mount 'smb://nas.local/Team%20Files'".into(),
                },
            ),
            query_result_tab_history: QueryResult::TabHistory(TabHistory {
                back: vec![PaneRoute::file("/a"), PaneRoute::file("/b")],
                forward: vec![PaneRoute::file("/c")],
            }),
            query_result_chord_resolution: QueryResult::ChordResolution(ChordResolution::Command {
                id: "nav.parent".into(),
                args: Value::Null,
            }),
            query_result_jobs: QueryResult::Jobs(vec![JobInfo {
                elevation:None,transfer: None,
                id: JobId::new(3),
                verb: "copy".into(),
                state: JobState::Running,
                progress: JobProgress {
                    items_done: 4,
                    items_total: 10,
                    bytes_done: 4096,
                    bytes_total: 40960,
                    bytes_skipped: Some(0),
                },
                generation: 9,
                failure_count: 0,
                skipped: 0,
                parked_on: None,
                parked_failure: None,
                decisions: None,
                pending_failure_count: 0,
                awaiting_resume: false,
                finish_time: None,
                recreated_parents: Vec::new(),
                kind: None,
                source: None,
                destination: None,
                retry_of: None,
                retried_as: None,
                retry: None,
            }]),
            query_result_job: QueryResult::Job(Some(JobInfo {
                elevation:None,transfer: None,
                id: JobId::new(4),
                verb: "move".into(),
                state: JobState::AwaitingDecision,
                progress: JobProgress::default(),
                generation: 2,
                failure_count: 1,
                skipped: 2,
                // Populated deliberately: a parked job is the one shape whose
                // payload is easy to leave `None` in a fixture and therefore
                // never round-tripped at all.
                parked_on: Some(JobConflict {
                    source: Some(VPathRepr::from("/src/a.txt")),
                    target: VPathRepr::from("/dst/a.txt"),
                    existing_is_dir: false,
                    existing_size: 12,
                    incoming: None,
                    existing: None,
                }),
                parked_failure: None,
                decisions: None,
                pending_failure_count: 0,
                awaiting_resume: false,
                finish_time: None,
                recreated_parents: Vec::new(),
                kind: None,
                source: None,
                destination: None,
                retry_of: None,
                retried_as: None,
                retry: None,
            })),
            query_result_job_errors: QueryResult::JobErrors(JobErrorWindow {
                errors: vec![JobError {
                    elevation:None,kind: None,
                    path: VPathRepr::from("/dst/b.txt"),
                    reason: "permission denied".into(),
                }],
                total: 1,
            }),
            query_result_queue_window: QueryResult::QueueWindow(QueueWindow {
                jobs: vec![JobInfo {
                    elevation:None,transfer: None,
                    id: JobId::new(6),
                    verb: "copy".into(),
                    state: JobState::Running,
                    progress: JobProgress {
                        items_done: 1,
                        items_total: 4,
                        bytes_done: 1024,
                        bytes_total: 4096,
                        bytes_skipped: Some(0),
                    },
                    generation: 3,
                    failure_count: 0,
                    skipped: 0,
                    parked_on: None,
                    parked_failure: None,
                    decisions: None,
                    pending_failure_count: 0,
                    awaiting_resume: false,
                    finish_time: None,
                    recreated_parents: Vec::new(),
                    kind: None,
                    source: None,
                    destination: None,
                    retry_of: None,
                    retried_as: None,
                    retry: None,
                }],
                total: 1,
                order_generation: 2,
                counts: None,
            }),
            query_result_queue_summary: QueryResult::QueueSummary(QueueSummary {
                counts: QueueStateCounts {
                    queued: 1,
                    running: 1,
                    paused: 0,
                    awaiting_decision: 0,
                    completed: 2,
                    completed_with_errors: 1,
                    failed: 0,
                    cancelled: 0,
                },
                active_total: 2,
                history_total: 3,
                featured: vec![JobId::new(6)],
                unreviewed_issue_total: 1,
                order_generation: 2,
            }),
            query_result_transfer_detail: sample_job_detail(),
            query_result_file_outcome_window: QueryResult::FileOutcomeWindow(FileOutcomeWindow {
                rows: vec![
                    FileOutcomeRow::Settled {
                        path: VPathRepr::from("/src/a.txt"),
                        result: FileOutcomeResult::Succeeded,
                        transferred: WorkTotal::Known(1_024),
                        total: WorkTotal::Known(1_024),
                    },
                    FileOutcomeRow::Expired,
                    FileOutcomeRow::Pending {
                        path: VPathRepr::from("/src/c.txt"),
                        total: WorkTotal::Known(2_048),
                    },
                ],
                total: 3,
                retained_from: 1,
                generation: 4,
            }),
            query_result_job_queued: QueryResult::JobQueued(JobId::new(5)),
            query_result_settings: QueryResult::Settings(SettingsSnapshot {
                archive: ArchiveSettings::default(),
                performance: PerformanceSettings::default(),
                clipboard: ClipboardSettings::default(),
updates: UpdatesSettings::default(),
                history: Default::default(),
                ops: Default::default(),
                transfer: None,
                favorites: FavoritesSettingsSnapshot::default(),
                navigation: NavigationSettingsSnapshot::default(),
                ui: UiSettingsSnapshot {
                    folder_tree: FolderTreeLayout::Off,
                    context_menu: ContextMenuMode::Quickthorn,
                    mouse_back_button: MouseBackButton::Previous,
                    right_click_selects: false,
                    exact_sizes: false,
                    date_format: default_date_format(),
                    time_format: Default::default(),
                    folder_brackets: false,
                    confirm_drop: false,
                    keep_marks: false,
                    rename_selects_extension: false,
                    command_dock: true,
                    theme: ThemeChoice::NightQuickthorn,
                    background: Default::default(),
                    accent: default_accent(),
                    system_dark_theme: Default::default(),
                    accent_colors: None,
                    first_run_seen: true,
                    pane_split_percent: 25 + 25,
                    fn_bar_hidden: true,
                    density: DensityChoice::Default,
                    icon_size: IconSizeChoice::Medium,
                    cursor_style: CursorStyleChoice::Outline,
                    selection_style: SelectionStyleChoice::Fill,
                    selection_opacity: 100,
                    row_hover: true,
                    row_hover_color: RowHoverColorChoice::Subtle,
                    file_icon_set: Default::default(),
                    toolbar_icon_set: Default::default(),
                    folder_color: String::new(),
                    native_app_icons: true,
                    icon_pack: Default::default(),
                    column_widths: None,
                    pinned_commands: Vec::new(),
                    auto_view: false,
                    thumbnail_size: crate::ThumbnailSize::Medium,
                    thumbnail_cache_max_mb: 64,
                    default_column_set: crate::ColumnSetId::Default,
                },
                keymap: KeymapSettingsSnapshot {
quick_search: Default::default(),
                    preset: KeymapPreset::VanillaTc,
                },
                tools: tools_snapshot_for_test("nvim"),
                viewer: ViewerSettingsSnapshot {
                    default_mode: ViewerDefaultMode::Hex,
                    wrap_f3: true,
                    wrap_quick_view: false,
                    maximized_f3: true,
                },
                panel: PanelSettingsSnapshot {
                    show_hidden: true,
                    sort_key: SortKey::Size,
                    sort_direction: SortDirection::Desc,
                },
                safety: SafetySettingsSnapshot {
                    confirm_permanent_delete: false,
                    confirm_trash: true,
                offer_elevated_retry: true,
                },
                find: FindSettingsSnapshot {
                    record_recent_searches: true,
                    use_system_index: FindIndexSetting::Off,
                },
            }),
            query_result_session: QueryResult::Session(SessionSnapshot {
                active_side: PaneSide::Right,
                quick_view_enabled: false,
                left: SessionPaneSnapshot {
                    active_tab: 0,
                    tabs: vec![SessionTabSnapshot {
                        route: PaneRoute::file(VPathRepr::from("/a")),
                        cursor_name: Some("readme.md".into()),
                        selected_names: vec!["a.txt".into()],
                        history_back: vec![PaneRoute::file("/")],
                        history_forward: vec![],
                    }],
                },
                right: SessionPaneSnapshot {
                    active_tab: 0,
                    tabs: vec![SessionTabSnapshot {
                        route: PaneRoute::file(VPathRepr::from("/b")),
                        cursor_name: None,
                        selected_names: vec![],
                        history_back: vec![],
                        history_forward: vec![],
                    }],
                },
            }),
            query_result_keymap_rebound: QueryResult::KeymapRebound {
                displaced: vec!["file.copy".into()],
                displaced_bindings: vec![DisplacedCommandBinding {
                    command: "file.copy".into(),
                    binding: CommandBindingDetail {
                        chord: "F5".into(),
                        args: Value::Null,
                        target: None,
                    },
                }],
            },
            query_result_cursor_path: QueryResult::CursorPath(Some(VPathRepr::from(
                "/home/me/projects/readme.md",
            ))),
            query_result_view: QueryResult::View(ViewResult {
                path: VPathRepr::from("/home/me/projects/readme.md"),
                mode: ResolvedViewerMode::Text,
                encoding: Some(DetectedEncoding::Utf8),
                file_size: 12,
                search: Some(ViewSearchState {
                    generation: 4,
                    criteria: ViewSearchCriteria {
                        needle: "hello".into(),
                        match_case: false,
                        regex: false,
                    },
                    direction: ViewSearchDirection::Forward,
                    phase: ViewSearchPhase::Found,
                    bytes_scanned: 12,
                    total_bytes: 12,
                    wrapped: false,
                    active_match: Some(ViewSearchMatch {
                        byte_start: 0,
                        byte_end: 5,
                        line: 0,
                        byte_column: 0,
                    }),
                    failure: None,
                }),
                navigation: Some(ViewNavigationState {
                    revision: 2,
                    target_line: 0,
                }),
                payload: ViewPayload::Text(ViewTextWindow {
                    lines: vec![ViewTextLine {
                        line_index: 0,
                        byte_offset: 0,
                        text: "hello".into(),
                    }],
                    spans: vec![],
                    match_spans: vec![ViewMatchSpan {
                        line_index: 0,
                        byte_start: 0,
                        byte_end: 5,
                        active: true,
                    }],
                    exhausted: true,
                    indexed_lines: 1,
                }),
                document_kind: Some("word".to_owned()),
                rich_preview: None,
            }),
            query_result_find: QueryResult::Find(FindResult {
                window: WindowResult {
selection_context: None,
quick_search: None,
                    usage: None,
                    svn: None,
                    columns: None,
                    view_mode: Default::default(),
                    timeline: None,
                    sections: None,
                    thumbnails: None,
                    git: None,
                    initial_read_count: None,
                    file_colors_recheck_at: None,
                    source_id: 0,
                    rows: vec![Row {
                        name: "/home/me/projects/readme.md".into(),
                        size: 12,
                        is_dir: false,
                        is_symlink: false,
                        is_hidden: false,
                        mtime: None,
                        selected: false,
                        pending_cut: false, dir_size_computed: false, dir_size_pending: false, is_parent: false,
                        match_line: None,
                        match_column: None,
                        entry_token: Some("oid:0000000000000001".into()),
                        file_color: None,
                        content_identity: None,
                        entry_kind: None,
                    }],
                    total: 1,
                    generation: 2,
                    cursor_index: None,
                    complete: true,
                    enumeration_phase: EnumerationPhase::Complete,
                    has_parent_entry: false, listing_error: None,
                },
                find_cursor: 0,
                scanned: 5,
                current_dir: Some("/home/me/projects".into()),
                outcome: FindOutcome::Exhausted,
                query: Some(find_query_info_example()),
                coverage: FindCoverage {
                    roots: vec![FindRootStatus {
                        state: FindRootState::Complete,
                        source: FindSource::Walk,
                        fallback_reason: None,
                        git_ignore: None,
                        failure: None,
                        duplicate_of: None,
                    }],
                    excluded_folders: 2,
                    excluded_files: 1,
                    skipped_git_ignored: 0,
                    skipped_unknown_metadata: 0,
                    skipped_unreadable: 1,
                    skipped_invalid_encoding: 2,
                    skipped_binary: 3,
                    skipped_over_limit: 0,
                    skipped_online_only: 0,
                    skipped_listing_failures: 0,
                    content_reads: 9,
                    archives_inspected: 2,
                    skipped_archives_encrypted: 1,
                    skipped_archives_corrupt: 0,
                    skipped_archives_truncated: 0,
                    complete: false,
                },
            }),
            query_result_find_status: QueryResult::FindStatus(FindStatus {
                progress: None,
                session: 7,
                generation: 2,
                total: 1,
                scanned: 5,
                complete: false,
                enumeration_phase: EnumerationPhase::Streaming,
                outcome: FindOutcome::Running,
                failure: None,
                current_dir: Some("/home/me/projects".into()),
                query: Some(find_query_info_example()),
                coverage: FindCoverage {
                    roots: vec![FindRootStatus {
                        state: FindRootState::Searching,
                        source: FindSource::Walk,
                        fallback_reason: None,
                        git_ignore: None,
                        failure: None,
                        duplicate_of: None,
                    }],
                    excluded_folders: 0,
                    excluded_files: 0,
                    skipped_git_ignored: 0,
                    skipped_unknown_metadata: 3,
                    skipped_unreadable: 0,
                    skipped_invalid_encoding: 0,
                    skipped_binary: 0,
                    skipped_over_limit: 1,
                    skipped_online_only: 0,
                    skipped_listing_failures: 2,
                    content_reads: 4,
                    archives_inspected: 1,
                    skipped_archives_encrypted: 0,
                    skipped_archives_corrupt: 1,
                    skipped_archives_truncated: 1,
                    complete: false,
                },
            }),
            query_result_find_skipped: QueryResult::FindSkipped(FindSkippedPage {
                session: 7,
                total: 3,
                retained: 2,
                more_not_retained: true,
                offset: 0,
                entries: vec![
                    FindSkippedEntry {
                        path: FindQueryText::bounded("/home/me/projects/locked.txt"),
                        reason: FindSkipReason::Unreadable,
                        failure: Some(ApiError {
                            kind: ApiErrorKind::Vfs,
                            target: Some("/home/me/projects/locked.txt".into()),
                            reason: "permission denied".into(),
                            action: None,
                        }),
                    },
                    FindSkippedEntry {
                        path: FindQueryText::bounded("/home/me/projects/logo.png"),
                        reason: FindSkipReason::Binary,
                        failure: None,
                    },
                ],
            }),
            query_result_find_extension_groups: QueryResult::FindExtensionGroups(
                FindExtensionGroupTable {
                    schema_version: 1,
                    groups: vec![FindExtensionGroup {
                        id: "archives".to_owned(),
                        label: "Archives".to_owned(),
                        extensions: vec!["zip".to_owned(), "tar.gz".to_owned()],
                    }],
                },
            ),
            query_result_saved_searches: QueryResult::SavedSearches(vec![SavedSearchInfo {
                name: "Rust sources".to_owned(),
                scope: FindScope::Custom,
                criteria: None,
            }]),
            query_result_saved_search: QueryResult::SavedSearch(SavedSearchDraft {
                name: "Rust sources".to_owned(),
                criteria: FindCriteriaDraft {
                    skip_git_ignored: false,
                    index: None,
                    scope: FindScope::Custom,
                    roots: vec![FindRoot {
                        path: "/work".to_owned(),
                        remote: None,
                    }],
                    name: "*.rs".to_owned(),
                    name_mode: FindNameMode::Wildcard,
                    name_target: FindNameTarget::Name,
                    name_match_case: false,
                    content: Some("TODO".to_owned()),
                    content_mode: FindContentMode::Contains,
                    content_match_case: true,
                    content_whole_word: false,
                    target: FindQueryTarget::Files,
                    extension_groups: vec!["code".to_owned()],
                    size_min: Some(1),
                    size_max: None,
                    modified: Some(FindModified::Within {
                        amount: 7,
                        unit: FindAgeUnit::Days,
                    }),
                    hidden: FindHidden::Exclude,
                    max_depth: Some(3),
                    exclude_files: vec!["*.min.js".to_owned()],
                    exclude_folders: vec!["target".to_owned()],
                    search_archives: true,
                    max_archive_depth: 3,
                },
                roots: vec![SavedSearchRootState::Available],
            }),
            query_result_recent_searches: QueryResult::RecentSearches(RecentSearchList {
                recording: true,
                entries: vec![recent_draft.clone()],
                record_error: Some("history write failed".to_owned()),
            }),
            query_result_recent_search: QueryResult::RecentSearch(RecentSearchDraft {
                index: 0,
                criteria: recent_draft,
                roots: vec![SavedSearchRootState::Unavailable],
            }),
            query_result_multi_rename_preview: QueryResult::MultiRenamePreview(
                MultiRenamePreviewResult {
                    rows: vec![MultiRenamePreviewRow {
                        source: "readme.md".into(),
                        destination: "readme.bak".into(),
                        status: MultiRenamePreviewStatus::Ok,
                        note: None,
                    }],
                    apply_job_id: Some(JobId::new(41)),
                    undo_slot_armed: false,
                    apply_job_completed: false,
                    metadata_pending: false,
                    editor_ready: false,
                    editor_import_failed: false,
                    explicit_names: None,
                },
            ),
            query_result_multi_rename_presets: QueryResult::MultiRenamePresets(
                MultiRenamePresetSnapshot {
                    presets: vec![MultiRenamePreset {
                        name: "Numbered photos".into(),
                        rules: MultiRenameRulesSnapshot {
                            mask: "[YMD]_[N]_[C].[E]".into(),
                            ..MultiRenameRulesSnapshot::default()
                        },
                    }],
                },
            ),
            query_result_rename_target: QueryResult::RenameTarget(RenameTargetIdentity {
                same_object: true,
                generation: 5,
                source_id: 3,
                name: "readme.md".into(),
                entry_token: "oid:0000000000000001".into(),
                index: 2,
            }),
            query_result_connections: QueryResult::Connections(vec![
                ConnectionInfo {
transport: Default::default(),
                    id: "c0a1b2c3d4e5f607".into(),
                    nickname: "nas".into(),
                    kind: ConnectionKind::Sftp,
                    host: "nas.local".into(),
                    port: 22,
                    username: "alice".into(),
                    remote_root: Some("/media".into()),
                    auto_reconnect: true,
                    share: None,
                    location_id: "loc:sftp:alice@nas.local:22/media".into(),
                    connected: false,
                    availability: LocationAvailability::Unknown,
                    credential_present: true,
                    auth: Default::default(), key_file: None,
                },
                ConnectionInfo {
transport: Default::default(),
                    id: "c1f2e3d4c5b6a798".into(),
                    nickname: "team".into(),
                    kind: ConnectionKind::Smb,
                    host: "nas.local".into(),
                    port: 445,
                    username: String::new(),
                    remote_root: None,
                    auto_reconnect: false,
                    share: Some("Team".into()),
                    location_id: "loc:smb:nas.local/Team".into(),
                    connected: false,
                    availability: LocationAvailability::Unknown,
                    credential_present: false,
                    auth: Default::default(), key_file: None,
                },
            ]),
            query_result_connection_record: QueryResult::ConnectionRecord(Some(ConnectionInfo {
transport: Default::default(),
                id: "c0a1b2c3d4e5f607".into(),
                nickname: "nas".into(),
                kind: ConnectionKind::Sftp,
                host: "nas.local".into(),
                port: 22,
                username: "alice".into(),
                remote_root: Some("/media".into()),
                auto_reconnect: true,
                share: None,
                location_id: "loc:sftp:alice@nas.local:22/media".into(),
                connected: false,
                availability: LocationAvailability::Unknown,
                credential_present: true,
                auth: Default::default(), key_file: None,
            })),
            query_result_connection_attempts: QueryResult::ConnectionAttempts(
                ConnectionAttemptsResult::Window(ConnectionAttemptsWindow {
                    generation: 12,
                    pending: vec![ConnectionAttemptSnapshot {
                        attempt: 7,
                        generation: 11,
                        registry_generation: 12,
                        stage: ConnectionAttemptStage::AwaitingOs,
                        endpoint: ConnectionEndpointInfo {
transport: Default::default(),
                            kind: ConnectionAttemptKind::Smb,
                            host: "nas.local".into(),
                            port: 0,
                            username: String::new(),
                            remote_root: None,
                            share: Some("Team".into()),
                        },
                        action: ConnectionAttemptAction::ConnectAndOpen,
                        pending: Some(PendingConnectionAttemptInfo { subscribers: 2 }),
                        terminal: None,
                    }],
                    terminal: vec![ConnectionAttemptSnapshot {
                        attempt: 6,
                        generation: 10,
                        registry_generation: 12,
                        stage: ConnectionAttemptStage::Finished,
                        endpoint: ConnectionEndpointInfo {
transport: Default::default(),
                            kind: ConnectionAttemptKind::Sftp,
                            host: "nas.local".into(),
                            port: 22,
                            username: "alice".into(),
                            remote_root: Some("/media".into()),
                            share: None,
                        },
                        action: ConnectionAttemptAction::ConnectAndOpen,
                        pending: None,
                        terminal: Some(TerminalConnectionAttemptInfo {
                            stage: ConnectionAttemptStage::Finished,
                            connection: ConnectionOutcome::Connected {
                                location: "loc:sftp:alice@nas.local:22/media".into(),
                            },
                            open: ConnectionAttemptOpen::Navigated,
                            save: Some(SaveOutcome::Saved {
                                id: Some("c0a1b2c3d4e5f607".into()),
                            }),
                            keychain: Some(KeychainOutcome::Stored),
                            folder: Some(ConnectionAttemptFolderInfo {
                                location: "loc:sftp:alice@nas.local:22/media".into(),
                                root: "/media".into(),
                                unavailable: None,
                            }),
                        }),
                    }],
                    offset: 0,
                    len: CONNECTION_ATTEMPT_DEFAULT_WINDOW,
                    terminal_total: 1,
                    pending_total: 1,
                    truncated: false,
                }),
            ),
            query_result_connection_attempt: QueryResult::ConnectionAttempt(Some(
                ConnectionAttemptSnapshot {
                    attempt: 6,
                    generation: 10,
                    registry_generation: 12,
                    stage: ConnectionAttemptStage::Finished,
                    endpoint: ConnectionEndpointInfo {
transport: Default::default(),
                        kind: ConnectionAttemptKind::Sftp,
                        host: "nas.local".into(),
                        port: 22,
                        username: "alice".into(),
                        remote_root: Some("/media".into()),
                        share: None,
                    },
                    action: ConnectionAttemptAction::ConnectAndOpen,
                    pending: None,
                    terminal: Some(TerminalConnectionAttemptInfo {
                        stage: ConnectionAttemptStage::Finished,
                        connection: ConnectionOutcome::Failed {
                            failure: ConnectionAttemptFailureKind::Cancelled,
                            reason: "the connection attempt was cancelled".into(),
                            host_key: None,
                        },
                        open: ConnectionAttemptOpen::NotConnected,
                        save: None,
                        keychain: None,
                        folder: None,
                    }),
                },
            )),
            query_result_connection_attempt_subscribers:
                QueryResult::ConnectionAttemptSubscribers { subscribers: 2 },
            job_submission: JobSubmission::Copy {
                options: Default::default(),
                sources: vec![VPathRepr::from("/a.txt")],
                destination: VPathRepr::from("/dst"),
            },
            event_job: Event::JobUpdated {
                job: JobId::new(3),
                generation: 9,
            },
            event: Event::ListingUpdated {
                pane: PaneSide::Right,
                tab: TabId::new(7),
                generation: 5,
                total: 1,
            },
            quick_search_args: QuickSearchArgs { action: QuickSearchAction::Text, text: Some("a".into()), pane: None, tab: None, source_id: None },
            window_result: WindowResult {
selection_context: None,
quick_search: None,
                usage: None,
                svn: None,
                columns: None,
                view_mode: Default::default(),
                timeline: None,
                sections: None,
                thumbnails: None,
                git: None,
                initial_read_count: None,
                file_colors_recheck_at: None,
                source_id: 0,
                rows: Vec::new(),
                total: 0,
                generation: 0,
                cursor_index: None,
                complete: true,
                enumeration_phase: EnumerationPhase::Failed,
                has_parent_entry: false,
                listing_error: Some(ApiError {
                    kind: ApiErrorKind::ListingTimeout,
                    target: None,
                    reason: "listing timed out before enumeration finished".into(),
                    action: Some("retry the navigation or check the mount".into()),
                }),
            },
            row: Row {
                name: "readme.md".into(),
                size: 128,
                is_dir: false,
                is_symlink: true,
                is_hidden: true,
                mtime: None,
                selected: false,
                pending_cut: false, dir_size_computed: false, dir_size_pending: false, is_parent: false,
                match_line: None,
                match_column: None,
                entry_token: Some("oid:0000000000000001".into()),
                file_color: None,
                content_identity: None,
                entry_kind: None,
            },
            path: VPathRepr::from("/docs"),
            provider_kind: ProviderKind::Virtual,
            error: ApiError {
                kind: ApiErrorKind::UnknownTab,
                target: Some("7".into()),
                reason: "no tab is open with id `7`".into(),
                action: Some("re-query Query::Workspace for the current tab list".into()),
            },
        };

        let value = serde_json::to_value(&surface).expect("PublicApiSurface should serialize");
        let round_tripped: PublicApiSurface =
            serde_json::from_value(value).expect("PublicApiSurface should deserialize");
        assert_eq!(
            round_tripped, surface,
            "every field of the public API surface must survive a JSON round trip unchanged"
        );
    }

    /// ADR-0048: `chord`/`command` cross as plain `String`, not a typed
    /// enum — a bad value must survive deserialization (the transport must
    /// not reject it) so core gets the chance to refuse it with a typed,
    /// actionable error naming it.
    #[test]
    fn rebind_key_accepts_an_unparseable_chord_string_at_the_wire_level() {
        let cmd: Command =
            serde_json::from_str(r#"{"RebindKey":{"chord":"NotAChord","command":"nav.parent"}}"#)
                .expect("an invalid chord string must still deserialize — refusal is core's job");
        assert_eq!(
            cmd,
            Command::RebindKey {
                args: None,
                chord: "NotAChord".into(),
                command: "nav.parent".into(),
            }
        );
    }

    #[test]
    fn unbind_key_round_trips() {
        let cmd = Command::UnbindKey {
            chord: "Ctrl+PgUp".into(),
        };
        let value = serde_json::to_value(&cmd).expect("UnbindKey should serialize");
        assert_eq!(value.pointer("/UnbindKey/chord"), Some(&json!("Ctrl+PgUp")));
        let round_tripped: Command = serde_json::from_value(value).expect("round trip");
        assert_eq!(round_tripped, cmd);
    }

    /// ADR-0048: `ResetKeymap { chord: Option<String> }` is ONE variant, not
    /// two — an omitted `chord` must deserialize to `None` ("reset
    /// everything"), not fail as a missing field.
    #[test]
    fn reset_keymap_with_no_chord_named_means_reset_everything() {
        let cmd: Command = serde_json::from_str(r#"{"ResetKeymap":{}}"#)
            .expect("an omitted chord must default to None, not fail to deserialize");
        assert_eq!(cmd, Command::ResetKeymap { chord: None });
    }

    #[test]
    fn reset_keymap_with_a_named_chord_round_trips() {
        let cmd = Command::ResetKeymap {
            chord: Some("Ctrl+PgUp".into()),
        };
        let value = serde_json::to_value(&cmd).expect("ResetKeymap should serialize");
        let round_tripped: Command = serde_json::from_value(value).expect("round trip");
        assert_eq!(round_tripped, cmd);
    }

    /// `QueryResult::KeymapRebound` answers `Command::RebindKey` — see that
    /// variant's doc comment for why `displaced` is computed against the
    /// composed map. Empty displacement (an unused chord) must serialize as
    /// an empty array, not be omitted or collapse to `null`.
    #[test]
    fn keymap_rebound_result_round_trips_including_an_empty_displaced_set() {
        let empty = QueryResult::KeymapRebound {
            displaced: vec![],
            displaced_bindings: vec![],
        };
        let value = serde_json::to_value(&empty).expect("serialize");
        assert_eq!(value.pointer("/KeymapRebound/displaced"), Some(&json!([])));
        let round_tripped: QueryResult = serde_json::from_value(value).expect("round trip");
        assert_eq!(round_tripped, empty);

        let displaced = QueryResult::KeymapRebound {
            displaced: vec!["file.copy".into()],
            displaced_bindings: vec![],
        };
        let value = serde_json::to_value(&displaced).expect("serialize");
        let round_tripped: QueryResult = serde_json::from_value(value).expect("round trip");
        assert_eq!(round_tripped, displaced);
    }

    /// A job event carries identity and staleness, and nothing a consumer
    /// could not recover by asking.
    ///
    /// Structural, on the serialised wire form rather than on the type: the
    /// rule is about what crosses the boundary, and a field added later would
    /// cross it whether or not anyone remembered this rule existed.
    #[test]
    fn a_job_event_carries_no_progress_and_no_item_content() {
        let event = Event::JobUpdated {
            job: JobId::new(42),
            generation: 17,
        };
        let text = serde_json::to_string(&event).expect("events serialise");

        for forbidden in [
            "rows", "items", "path", "paths", "error", "bytes", "progress", "reason", "target",
        ] {
            assert!(
                !text.contains(forbidden),
                "a job event must not carry `{forbidden}`: a consumer that \
                 missed this event has to be able to catch up by querying, and \
                 a number carried only here would make the stream \
                 load-bearing. Got {text}"
            );
        }
        assert!(
            text.contains("42") && text.contains("17"),
            "and it must carry enough to name the job and date the view: {text}"
        );
    }

    /// Everything a job event omits is available by asking. Checked against
    /// the *type*, so a field that moved out of `JobInfo` would fail here.
    #[test]
    fn everything_a_job_event_omits_is_present_in_the_query_result() {
        let info = JobInfo {
            elevation: None,
            transfer: None,
            id: JobId::new(42),
            verb: "copy".into(),
            state: JobState::Running,
            progress: JobProgress {
                items_done: 4,
                items_total: 10,
                bytes_done: 4096,
                bytes_total: 40960,
                bytes_skipped: Some(0),
            },
            generation: 17,
            failure_count: 2,
            skipped: 1,
            parked_on: None,
            parked_failure: None,
            decisions: None,
            pending_failure_count: 0,
            awaiting_resume: false,
            finish_time: None,
            recreated_parents: Vec::new(),
            kind: None,
            source: None,
            destination: None,
            retry_of: None,
            retried_as: None,
            retry: None,
        };
        let text = serde_json::to_string(&info).expect("serialises");
        for expected in [
            "items_done",
            "bytes_done",
            "failure_count",
            "skipped",
            "state",
        ] {
            assert!(
                text.contains(expected),
                "a consumer that missed every event recovers by querying, so \
                 `{expected}` must be here: {text}"
            );
        }
    }

    /// `is_clean_outcome` and `is_clean_success` differ by exactly one case,
    /// and that case is the whole reason both exist: a job that skipped items
    /// the caller *asked* it to skip is not a job that failed.
    #[test]
    fn a_job_that_only_skipped_is_a_clean_outcome_but_not_a_clean_success() {
        let job = |state: JobState, failure_count: u64, skipped: u64| JobInfo {
            elevation: None,
            transfer: None,
            id: JobId::new(1),
            verb: "copy".to_owned(),
            state,
            progress: JobProgress::default(),
            generation: 1,
            failure_count,
            skipped,
            parked_on: None,
            parked_failure: None,
            decisions: None,
            pending_failure_count: 0,
            awaiting_resume: false,
            finish_time: None,
            recreated_parents: Vec::new(),
            kind: None,
            source: None,
            destination: None,
            retry_of: None,
            retried_as: None,
            retry: None,
        };

        let skipped_only = job(JobState::CompletedWithErrors, 0, 3);
        assert!(skipped_only.is_clean_outcome());
        assert!(
            !skipped_only.state.is_clean_success(),
            "the state alone still says something went differently than planned"
        );

        assert!(job(JobState::Completed, 0, 0).is_clean_outcome());
        assert!(
            !job(JobState::CompletedWithErrors, 1, 3).is_clean_outcome(),
            "one recorded failure is not clean, however many items were skipped"
        );
        for state in [
            JobState::Failed,
            JobState::Cancelled,
            JobState::Paused,
            JobState::AwaitingDecision,
            JobState::Queued,
            JobState::Running,
        ] {
            assert!(
                !job(state, 0, 0).is_clean_outcome(),
                "{state:?} is not a job that finished with nothing wrong"
            );
        }
    }

    /// `Ask` is not an answer. A decision type that could carry it would let a
    /// frontend resolve a parked job by parking it again.
    #[test]
    fn a_conflict_decision_cannot_be_ask() {
        let decisions = [
            ConflictDecision::Overwrite,
            ConflictDecision::Skip,
            ConflictDecision::Rename,
            ConflictDecision::Fail,
        ];
        for decision in decisions {
            let text = serde_json::to_string(&decision).expect("serialises");
            assert_ne!(text, "\"Ask\"");
            assert_ne!(decision.as_policy(), ConflictPolicy::Ask);
        }
        assert!(
            serde_json::from_str::<ConflictDecision>("\"Ask\"").is_err(),
            "`Ask` must not even deserialise into a decision"
        );
    }

    #[test]
    fn phase5_overwrite_older_is_a_serializable_conditional_policy() {
        let decision: ConflictDecision =
            serde_json::from_str("\"OverwriteOlder\"").expect("conditional answer");
        let policy: ConflictPolicy =
            serde_json::from_str("\"OverwriteOlder\"").expect("conditional policy");
        assert_eq!(decision.as_policy(), policy);
    }

    /// Every job command and query is plain data with no process-local
    /// reference — the rule that keeps a socket possible between core and
    /// frontend (ADR-0004), checked on the hardest case it has faced.
    #[test]
    fn the_whole_conflict_protocol_is_plain_data() {
        let asked = QueryResult::Job(Some(JobInfo {
            elevation: None,
            transfer: None,
            id: JobId::new(1),
            verb: "copy".into(),
            state: JobState::AwaitingDecision,
            progress: JobProgress::default(),
            generation: 3,
            failure_count: 0,
            skipped: 0,
            parked_on: Some(JobConflict {
                source: Some(VPathRepr::from("/src/a.txt")),
                target: VPathRepr::from("/dst/a.txt"),
                existing_is_dir: false,
                existing_size: 9,
                incoming: None,
                existing: None,
            }),
            awaiting_resume: false,
            parked_failure: None,
            decisions: None,
            pending_failure_count: 0,
            finish_time: None,
            recreated_parents: Vec::new(),
            kind: None,
            source: None,
            destination: None,
            retry_of: None,
            retried_as: None,
            retry: None,
        }));
        let answered = Command::ResolveConflict {
            job: JobId::new(1),
            decision: ConflictDecision::Overwrite,
            apply_to_all: true,
            expected_generation: Some(3),
        };

        // Both halves survive a round trip through text, which is the only
        // property a socket needs and a callback could never have.
        let question = serde_json::to_string(&asked).expect("serialises");
        let answer = serde_json::to_string(&answered).expect("serialises");
        assert_eq!(
            serde_json::from_str::<QueryResult>(&question).expect("round trip"),
            asked
        );
        assert_eq!(
            serde_json::from_str::<Command>(&answer).expect("round trip"),
            answered
        );
    }

    /// `apply_to_all` and `error` default, so a minimal frontend can send the
    /// common case without knowing the fields exist.
    #[test]
    fn the_optional_job_fields_default_to_the_conservative_choice() {
        let resolve: Command =
            serde_json::from_str(r#"{"ResolveConflict":{"job":1,"decision":"Skip"}}"#)
                .expect("deserialises without apply_to_all");
        assert_eq!(
            resolve,
            Command::ResolveConflict {
                job: JobId::new(1),
                decision: ConflictDecision::Skip,
                apply_to_all: false,
                expected_generation: None,
            },
            "an omitted apply_to_all must mean *this one*, never *all of them*"
        );

        let submit: Command = serde_json::from_str(
            r#"{"SubmitJob":{"submission":{"Mkdir":{"path":"/a"}},"conflict":"Fail"}}"#,
        )
        .expect("deserialises without an error policy");
        assert!(matches!(
            submit,
            Command::SubmitJob {
                error: ErrorPolicy::Continue,
                ..
            }
        ));
    }

    /// A job errors query must carry an explicit `len`, exactly as
    /// `ListWindow` does: ADR-0002 applies to jobs too.
    #[test]
    fn job_errors_requires_an_explicit_len() {
        let missing = r#"{"JobErrors":{"job":1,"offset":0}}"#;
        let err = serde_json::from_str::<Query>(missing)
            .expect_err("JobErrors without `len` must fail to deserialize");
        assert!(
            err.to_string().contains("len") || err.to_string().contains("missing field"),
            "expected a missing-field error mentioning len, got: {err}"
        );
    }

    /// There is no `ConflictPolicy::default()`.
    ///
    /// Pinned on the wire as well as in the engine: a default is how "a job
    /// never silently overwrites" erodes, and a `#[serde(default)]` on the
    /// field would reintroduce it without anyone editing the enum.
    #[test]
    fn a_submission_must_state_its_conflict_policy() {
        let missing = r#"{"SubmitJob":{"submission":{"Mkdir":{"path":"/a"}}}}"#;
        assert!(
            serde_json::from_str::<Command>(missing).is_err(),
            "a submission with no conflict policy must be refused, not \
             defaulted into one"
        );
    }

    #[test]
    fn trash_job_submission_round_trips() {
        let submission = JobSubmission::Trash {
            targets: vec![VPathRepr::from("/a.txt"), VPathRepr::from("/b")],
        };
        let value = serde_json::to_value(&submission).expect("Trash should serialize");
        assert!(
            value.get("Trash").is_some(),
            "expected externally-tagged Trash variant, got {value}"
        );
        let targets = value
            .pointer("/Trash/targets")
            .and_then(|v| v.as_array())
            .expect("Trash.targets array");
        assert_eq!(targets.len(), 2);
        let round_tripped: JobSubmission =
            serde_json::from_value(value).expect("Trash should deserialize");
        assert_eq!(round_tripped, submission);
    }

    #[test]
    fn create_file_job_submission_round_trips() {
        let submission = JobSubmission::CreateFile {
            path: VPathRepr::from("/a/new.txt"),
        };
        let value = serde_json::to_value(&submission).expect("CreateFile should serialize");
        assert!(
            value.get("CreateFile").is_some(),
            "expected externally-tagged CreateFile variant, got {value}"
        );
        assert_eq!(
            value.pointer("/CreateFile/path").and_then(|v| v.as_str()),
            Some("/a/new.txt")
        );
        let round_tripped: JobSubmission =
            serde_json::from_value(value).expect("CreateFile should deserialize");
        assert_eq!(round_tripped, submission);
    }

    /// `Command::UpdateSettings` carries only optional fields: an omitted
    /// field deserializes as `None` (left untouched by core), a present one
    /// round-trips — the frontend-api spec's "one update command with
    /// optional fields" requirement.
    #[test]
    fn update_settings_command_fields_are_all_optional() {
        let empty: Command = serde_json::from_str(r#"{"UpdateSettings":{}}"#)
            .expect("UpdateSettings with no fields must deserialize");
        assert_eq!(
            empty,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: None,
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            }
        );

        let partial = Command::UpdateSettings {
            quick_search: None,
            theme: None,
            first_run_seen: Some(true),
            pane_split_percent: None,
            column_widths: None,
            fn_bar_hidden: None,
            dock: Box::default(),
            preset: None,
            editor: None,
            editor_rules: None,
            open_created_file_in_editor: None,
            default_mode: None,
            wrap_f3: None,
            wrap_quick_view: None,
            maximized_f3: None,
            show_hidden: None,
            sort_key: None,
            sort_direction: None,
            confirm_permanent_delete: None,
            confirm_trash: None,
            offer_elevated_retry: None,
            density: None,
            icon_size: None,
            cursor_style: None,
            selection_style: None,
            selection_opacity: None,
            record_recent_searches: None,
            use_system_index: None,
            record_health: None,
            record_recent_folders: None,
            folder_suggestions: None,
            suggest_network_folders: None,
            suggest_removable_folders: None,
            suggestion_exclusions: None,
            project_places: None,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
        };
        let value = serde_json::to_value(&partial).expect("serialize");
        assert_eq!(
            value.pointer("/UpdateSettings/first_run_seen"),
            Some(&json!(true))
        );
        let round_tripped: Command = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, partial);
    }

    /// Phase-7 task 1.3: the fields task 1.1 added to core's settings schema
    /// (`[keymap] preset`, `[tools] editor`, `[viewer] default_mode`,
    /// `[panel] show_hidden`/`sort_key`/`sort_direction`, `[safety]
    /// confirm_permanent_delete`) land on `Command::UpdateSettings` as
    /// optional members, per ADR-0048: a new setting is a new `Option`
    /// field, not a new command variant. Every enumerated field crosses as
    /// `String` (not a serde-typed enum) — same rationale as `theme` — so
    /// an out-of-set value survives deserialization and earns a typed
    /// domain refusal (`ApiErrorKind::SettingsInvalidChoice`) instead of
    /// failing at the transport with no typed error at all.
    #[test]
    fn update_settings_command_new_fields_round_trip_and_are_optional() {
        let empty: Command = serde_json::from_str(r#"{"UpdateSettings":{}}"#)
            .expect("UpdateSettings with no fields must deserialize");
        let Command::UpdateSettings {
            preset,
            editor,
            default_mode,
            show_hidden,
            sort_key,
            sort_direction,
            confirm_permanent_delete,
            confirm_trash,
            ..
        } = empty
        else {
            unreachable!("just constructed as UpdateSettings");
        };
        assert_eq!(preset, None);
        assert_eq!(editor, None);
        assert_eq!(default_mode, None);
        assert_eq!(show_hidden, None);
        assert_eq!(sort_key, None);
        assert_eq!(sort_direction, None);
        assert_eq!(confirm_permanent_delete, None);
        assert_eq!(confirm_trash, None);

        // Every new field present at once, each a value that differs from
        // its schema default so a dropped-field bug can't hide behind
        // "happened to already be that value".
        let full = Command::UpdateSettings {
            quick_search: None,
            theme: None,
            first_run_seen: None,
            pane_split_percent: None,
            column_widths: None,
            fn_bar_hidden: Some(true),
            dock: Box::default(),
            preset: Some("vanilla-tc".into()),
            editor: Some("nvim".into()),
            editor_rules: None,
            open_created_file_in_editor: None,
            default_mode: Some("hex".into()),
            wrap_f3: None,
            wrap_quick_view: None,
            maximized_f3: None,
            show_hidden: Some(true),
            sort_key: Some("size".into()),
            sort_direction: Some("desc".into()),
            confirm_permanent_delete: Some(false),
            confirm_trash: Some(false),
            offer_elevated_retry: None,
            density: None,
            icon_size: None,
            cursor_style: None,
            selection_style: None,
            selection_opacity: None,
            record_recent_searches: None,
            use_system_index: None,
            record_health: None,
            record_recent_folders: None,
            folder_suggestions: None,
            suggest_network_folders: None,
            suggest_removable_folders: None,
            suggestion_exclusions: None,
            project_places: None,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
        };
        let value = serde_json::to_value(&full).expect("serialize");
        assert_eq!(
            value.pointer("/UpdateSettings/preset"),
            Some(&json!("vanilla-tc"))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/editor"),
            Some(&json!("nvim"))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/default_mode"),
            Some(&json!("hex"))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/show_hidden"),
            Some(&json!(true))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/sort_key"),
            Some(&json!("size"))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/sort_direction"),
            Some(&json!("desc"))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/confirm_permanent_delete"),
            Some(&json!(false))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/confirm_trash"),
            Some(&json!(false))
        );
        assert_eq!(
            value.pointer("/UpdateSettings/fn_bar_hidden"),
            Some(&json!(true))
        );
        let round_tripped: Command = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, full);
    }

    /// An out-of-set enumerated value (e.g. a bad `sort_key`) must still
    /// deserialize — it survives transport as a plain string, exactly like
    /// an unknown `theme` does — so core gets the chance to refuse it with
    /// a typed domain error rather than the wire rejecting it blind.
    #[test]
    fn update_settings_command_accepts_any_string_for_enumerated_fields_at_the_wire() {
        let value = serde_json::json!({"UpdateSettings": {"sort_key": "not-a-real-key"}});
        let command: Command =
            serde_json::from_value(value).expect("an unrecognized enum value must still parse");
        let Command::UpdateSettings { sort_key, .. } = command else {
            unreachable!("just constructed as UpdateSettings");
        };
        assert_eq!(sort_key.as_deref(), Some("not-a-real-key"));
    }

    #[test]
    fn pane_split_update_transport_preserves_valid_and_out_of_range_integers() {
        for fixture_percent in [63_i64, -1, 256] {
            let value = json!({
                "UpdateSettings": { "pane_split_percent": fixture_percent }
            });
            let command: Command = serde_json::from_value(value)
                .expect("signed and wide integers must reach domain validation");
            let Command::UpdateSettings {
                pane_split_percent, ..
            } = &command
            else {
                unreachable!("just deserialized as UpdateSettings");
            };
            assert_eq!(
                *pane_split_percent,
                Some(fixture_percent),
                "transport changed fixture {fixture_percent}"
            );
            assert_eq!(
                serde_json::to_value(command)
                    .expect("serialize update")
                    .pointer("/UpdateSettings/pane_split_percent")
                    .and_then(serde_json::Value::as_i64),
                Some(fixture_percent)
            );
        }
    }

    /// UX-23: column widths cross the transport as one typed object, and a
    /// snapshot without them (no resize yet) stays valid and omits the key.
    #[test]
    fn column_widths_cross_update_and_settings_snapshot_as_typed_data() {
        let widths = ColumnWidths {
            ext: 70,
            size: 90,
            modified: 150,
        };
        let command: Command = serde_json::from_value(json!({
            "UpdateSettings": { "column_widths": { "ext": 70, "size": 90, "modified": 150 } }
        }))
        .expect("deserialize column widths update");
        let Command::UpdateSettings { column_widths, .. } = command else {
            panic!("expected UpdateSettings");
        };
        assert_eq!(column_widths, Some(widths));

        let mut ui: UiSettingsSnapshot = serde_json::from_value(json!({
            "theme": "system",
            "first_run_seen": false
        }))
        .expect("older snapshot without column widths still deserializes");
        assert_eq!(ui.column_widths, None);
        assert!(serde_json::to_value(&ui)
            .expect("serialize")
            .get("column_widths")
            .is_none());
        ui.column_widths = Some(widths);
        let value = serde_json::to_value(&ui).expect("serialize");
        assert_eq!(
            value.get("column_widths"),
            Some(&json!({ "ext": 70, "size": 90, "modified": 150 }))
        );
    }

    #[test]
    fn pane_split_crosses_update_and_settings_snapshot_as_typed_data() {
        let fixture_percent = 25_u8 + 13;
        let command = Command::UpdateSettings {
            quick_search: None,
            theme: None,
            first_run_seen: None,
            pane_split_percent: Some(i64::from(fixture_percent)),
            column_widths: None,
            fn_bar_hidden: None,
            dock: Box::default(),
            preset: None,
            editor: None,
            editor_rules: None,
            open_created_file_in_editor: None,
            default_mode: None,
            wrap_f3: None,
            wrap_quick_view: None,
            maximized_f3: None,
            show_hidden: None,
            sort_key: None,
            sort_direction: None,
            confirm_permanent_delete: None,
            confirm_trash: None,
            offer_elevated_retry: None,
            density: None,
            icon_size: None,
            cursor_style: None,
            selection_style: None,
            selection_opacity: None,
            record_recent_searches: None,
            use_system_index: None,
            record_health: None,
            record_recent_folders: None,
            folder_suggestions: None,
            suggest_network_folders: None,
            suggest_removable_folders: None,
            suggestion_exclusions: None,
            project_places: None,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
        };
        let value = serde_json::to_value(&command).expect("serialize update");
        assert_eq!(
            value.pointer("/UpdateSettings/pane_split_percent"),
            Some(&json!(fixture_percent))
        );
        assert_eq!(
            serde_json::from_value::<Command>(value).expect("deserialize update"),
            command
        );

        let ui = UiSettingsSnapshot {
            folder_tree: FolderTreeLayout::Off,
            context_menu: ContextMenuMode::Quickthorn,
            mouse_back_button: MouseBackButton::Previous,
            right_click_selects: false,
            exact_sizes: false,
            date_format: default_date_format(),
            time_format: Default::default(),
            folder_brackets: false,
            confirm_drop: false,
            keep_marks: false,
            rename_selects_extension: false,
            command_dock: true,
            theme: ThemeChoice::System,
            background: Default::default(),
            accent: default_accent(),
            system_dark_theme: Default::default(),
            accent_colors: None,
            first_run_seen: false,
            pane_split_percent: fixture_percent,
            fn_bar_hidden: false,
            density: DensityChoice::Default,
            icon_size: IconSizeChoice::Medium,
            cursor_style: CursorStyleChoice::Outline,
            selection_style: SelectionStyleChoice::Fill,
            selection_opacity: 100,
            row_hover: true,
            row_hover_color: RowHoverColorChoice::Subtle,
            file_icon_set: Default::default(),
            toolbar_icon_set: Default::default(),
            folder_color: String::new(),
            native_app_icons: true,
            icon_pack: Default::default(),
            column_widths: None,
            pinned_commands: Vec::new(),
            auto_view: false,
            thumbnail_size: crate::ThumbnailSize::Medium,
            thumbnail_cache_max_mb: 64,
            default_column_set: crate::ColumnSetId::Default,
        };
        let value = serde_json::to_value(&ui).expect("serialize snapshot");
        assert_eq!(
            value.get("pane_split_percent"),
            Some(&json!(fixture_percent))
        );
        assert_eq!(
            serde_json::from_value::<UiSettingsSnapshot>(value).expect("deserialize snapshot"),
            ui
        );
    }

    #[test]
    fn query_settings_serializes_as_unit_variant() {
        assert_eq!(
            serde_json::to_value(Query::Settings).expect("serialize"),
            json!("Settings")
        );
    }

    /// `QueryResult::Settings` answers `Query::Settings` with the current
    /// snapshot; the theme serializes with the settings file's own spelling
    /// (`night-quickthorn`, kebab-case) so wire and hand-edited TOML agree.
    #[test]
    fn settings_query_result_round_trips_theme_and_first_run() {
        let result = QueryResult::Settings(SettingsSnapshot {
            archive: ArchiveSettings::default(),
            performance: PerformanceSettings::default(),
            clipboard: ClipboardSettings::default(),
            updates: UpdatesSettings::default(),
            history: Default::default(),
            ops: Default::default(),
            transfer: None,
            favorites: FavoritesSettingsSnapshot::default(),
            navigation: NavigationSettingsSnapshot::default(),
            ui: UiSettingsSnapshot {
                folder_tree: FolderTreeLayout::Off,
                context_menu: ContextMenuMode::Quickthorn,
                mouse_back_button: MouseBackButton::Previous,
                right_click_selects: false,
                exact_sizes: false,
                date_format: default_date_format(),
                time_format: Default::default(),
                folder_brackets: false,
                confirm_drop: false,
                keep_marks: false,
                rename_selects_extension: false,
                command_dock: true,
                theme: ThemeChoice::NightQuickthorn,
                background: Default::default(),
                accent: default_accent(),
                system_dark_theme: Default::default(),
                accent_colors: None,
                first_run_seen: true,
                pane_split_percent: 25 + 25,
                fn_bar_hidden: true,
                density: DensityChoice::Default,
                icon_size: IconSizeChoice::Medium,
                cursor_style: CursorStyleChoice::Outline,
                selection_style: SelectionStyleChoice::Fill,
                selection_opacity: 100,
                row_hover: true,
                row_hover_color: RowHoverColorChoice::Subtle,
                file_icon_set: Default::default(),
                toolbar_icon_set: Default::default(),
                folder_color: String::new(),
                native_app_icons: true,
                icon_pack: Default::default(),
                column_widths: None,
                pinned_commands: Vec::new(),
                auto_view: false,
                thumbnail_size: crate::ThumbnailSize::Medium,
                thumbnail_cache_max_mb: 64,
                default_column_set: crate::ColumnSetId::Default,
            },
            keymap: KeymapSettingsSnapshot {
                quick_search: Default::default(),
                preset: KeymapPreset::QuickthornDefault,
            },
            tools: tools_snapshot_for_test(""),
            viewer: ViewerSettingsSnapshot {
                default_mode: ViewerDefaultMode::Auto,
                wrap_f3: false,
                wrap_quick_view: false,
                maximized_f3: false,
            },
            panel: PanelSettingsSnapshot {
                show_hidden: false,
                sort_key: SortKey::Name,
                sort_direction: SortDirection::Asc,
            },
            safety: SafetySettingsSnapshot {
                confirm_permanent_delete: true,
                confirm_trash: true,
                offer_elevated_retry: true,
            },
            find: FindSettingsSnapshot::default(),
        });
        let value = serde_json::to_value(&result).expect("serialize");
        assert_eq!(
            value.pointer("/Settings/ui/theme"),
            Some(&json!("night-quickthorn"))
        );
        assert_eq!(
            value.pointer("/Settings/ui/first_run_seen"),
            Some(&json!(true))
        );
        let round_tripped: QueryResult = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, result);
    }

    #[test]
    fn open_created_file_in_editor_is_additive_on_settings_snapshot_and_update() {
        // Omitted on legacy JSON payloads deserializes as false / None.
        let legacy_tools: ToolsSettingsSnapshot =
            serde_json::from_str(r#"{"editor":"vim"}"#).expect("legacy ToolsSettingsSnapshot");
        assert!(!legacy_tools.open_created_file_in_editor);

        let update_true: Command =
            serde_json::from_str(r#"{"UpdateSettings":{"open_created_file_in_editor":true}}"#)
                .expect("UpdateSettings with open_created_file_in_editor");
        let Command::UpdateSettings {
            open_created_file_in_editor,
            ..
        } = update_true
        else {
            unreachable!("just deserialized UpdateSettings");
        };
        assert_eq!(open_created_file_in_editor, Some(true));
    }

    #[test]
    fn remote_edit_settings_are_additive_on_snapshot_and_update() {
        let legacy: ToolsSettingsSnapshot =
            serde_json::from_str(r#"{"editor":"vim"}"#).expect("legacy tools snapshot");
        let value = serde_json::to_value(legacy).expect("serialize tools snapshot");
        assert_eq!(value["remote_edit_sync_mode"], "prompt");
        assert_eq!(value["remote_edit_max_bytes"], 67_108_864);

        let legacy: Command =
            serde_json::from_str(r#"{"UpdateSettings":{}}"#).expect("legacy update");
        let value = serde_json::to_value(legacy).expect("serialize legacy update");
        assert!(value["UpdateSettings"]
            .get("remote_edit_sync_mode")
            .is_none());
        assert!(value["UpdateSettings"]
            .get("remote_edit_max_bytes")
            .is_none());

        let value = serde_json::json!({
            "UpdateSettings": { "remote_edit_sync_mode": "unknown", "remote_edit_max_bytes": -1 }
        });
        let command: Command = serde_json::from_value(value).expect("core validates inputs");
        let round_trip = serde_json::to_value(command).expect("serialize update");
        assert_eq!(
            round_trip["UpdateSettings"]["remote_edit_sync_mode"],
            "unknown"
        );
        assert_eq!(round_trip["UpdateSettings"]["remote_edit_max_bytes"], -1);
        assert!(round_trip["UpdateSettings"].get("dock").is_none());
    }

    fn tools_snapshot_for_test(editor: &str) -> ToolsSettingsSnapshot {
        ToolsSettingsSnapshot {
            shell: None,
            terminal: None,
            editor: editor.into(),
            editor_rules: Vec::new(),
            editor_line_args: None,
            open_created_file_in_editor: false,
            remote_edit_sync_mode: RemoteEditSyncMode::Auto,
            remote_edit_max_bytes: 4096,
        }
    }

    /// Phase-7 task 1.3: `SettingsSnapshot` mirrors task 1.1's core schema —
    /// `[keymap]`, `[tools]`, `[viewer]`, `[panel]`, `[safety]` — beside the
    /// pre-existing `[ui]` section. Unlike `Command::UpdateSettings`, the
    /// snapshot side is typed (`KeymapPreset`/`ViewerDefaultMode` enums,
    /// `SortKey`/`SortDirection` reused from the sort-command wire types):
    /// a value being read back has already been validated by the store, so
    /// there is no invalid-value case to preserve here.
    #[test]
    fn settings_snapshot_new_sections_round_trip() {
        let snapshot = SettingsSnapshot {
            archive: ArchiveSettings {
                remember_passwords: ArchivePasswordRetention::UntilExit,
            },
            performance: PerformanceSettings::default(),
            clipboard: ClipboardSettings::default(),
            updates: UpdatesSettings::default(),
            history: Default::default(),
            ops: Default::default(),
            transfer: None,
            favorites: FavoritesSettingsSnapshot::default(),
            navigation: NavigationSettingsSnapshot::default(),
            ui: UiSettingsSnapshot {
                folder_tree: FolderTreeLayout::Off,
                context_menu: ContextMenuMode::Quickthorn,
                mouse_back_button: MouseBackButton::Previous,
                right_click_selects: false,
                exact_sizes: false,
                date_format: default_date_format(),
                time_format: Default::default(),
                folder_brackets: false,
                confirm_drop: false,
                keep_marks: false,
                rename_selects_extension: false,
                command_dock: true,
                theme: ThemeChoice::Dark,
                background: Default::default(),
                accent: default_accent(),
                system_dark_theme: Default::default(),
                accent_colors: None,
                first_run_seen: false,
                pane_split_percent: 25 + 25,
                fn_bar_hidden: true,
                density: DensityChoice::Default,
                icon_size: IconSizeChoice::Medium,
                cursor_style: CursorStyleChoice::Outline,
                selection_style: SelectionStyleChoice::Fill,
                selection_opacity: 100,
                row_hover: true,
                row_hover_color: RowHoverColorChoice::Subtle,
                file_icon_set: Default::default(),
                toolbar_icon_set: Default::default(),
                folder_color: String::new(),
                native_app_icons: true,
                icon_pack: Default::default(),
                column_widths: None,
                pinned_commands: Vec::new(),
                auto_view: false,
                thumbnail_size: crate::ThumbnailSize::Medium,
                thumbnail_cache_max_mb: 64,
                default_column_set: crate::ColumnSetId::Default,
            },
            keymap: KeymapSettingsSnapshot {
                quick_search: Default::default(),
                preset: KeymapPreset::VanillaTc,
            },
            tools: tools_snapshot_for_test("nvim"),
            viewer: ViewerSettingsSnapshot {
                default_mode: ViewerDefaultMode::Hex,
                wrap_f3: true,
                wrap_quick_view: false,
                maximized_f3: true,
            },
            panel: PanelSettingsSnapshot {
                show_hidden: true,
                sort_key: SortKey::Size,
                sort_direction: SortDirection::Desc,
            },
            safety: SafetySettingsSnapshot {
                confirm_permanent_delete: false,
                confirm_trash: true,
                offer_elevated_retry: true,
            },
            find: FindSettingsSnapshot {
                record_recent_searches: true,
                use_system_index: FindIndexSetting::Off,
            },
        };
        let value = serde_json::to_value(&snapshot).expect("serialize");
        assert_eq!(value.pointer("/keymap/preset"), Some(&json!("vanilla-tc")));
        assert_eq!(value.pointer("/tools/editor"), Some(&json!("nvim")));
        assert_eq!(value.pointer("/viewer/default_mode"), Some(&json!("hex")));
        assert_eq!(value.pointer("/panel/show_hidden"), Some(&json!(true)));
        assert_eq!(value.pointer("/panel/sort_key"), Some(&json!("Size")));
        assert_eq!(value.pointer("/panel/sort_direction"), Some(&json!("Desc")));
        assert_eq!(
            value.pointer("/safety/confirm_permanent_delete"),
            Some(&json!(false))
        );
        assert_eq!(value.pointer("/safety/confirm_trash"), Some(&json!(true)));
        assert_eq!(
            value.pointer("/find/record_recent_searches"),
            Some(&json!(true))
        );
        let round_tripped: SettingsSnapshot = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, snapshot);
    }

    #[test]
    fn viewer_wrap_settings_are_covered_by_update_and_snapshot_schema() {
        let command: Command = serde_json::from_value(json!({
            "UpdateSettings": {
                "wrap_f3": true
            }
        }))
        .expect("deserialize wrap update");
        let Command::UpdateSettings {
            wrap_f3,
            wrap_quick_view,
            ..
        } = command
        else {
            panic!("expected UpdateSettings");
        };
        assert_eq!(wrap_f3, Some(true));
        assert_eq!(wrap_quick_view, None);

        let viewer = ViewerSettingsSnapshot {
            default_mode: ViewerDefaultMode::Auto,
            wrap_f3: true,
            wrap_quick_view: false,
            maximized_f3: false,
        };
        let value = serde_json::to_value(viewer).expect("serialize viewer settings");
        assert_eq!(value.pointer("/wrap_f3"), Some(&json!(true)));
        assert_eq!(value.pointer("/wrap_quick_view"), Some(&json!(false)));

        let schema = serde_json::to_value(schemars::schema_for!(PublicApiSurface))
            .expect("serialize public schema");
        let viewer_schema = schema
            .pointer("/definitions/ViewerSettingsSnapshot/properties")
            .expect("viewer schema properties");
        assert!(viewer_schema.get("wrap_f3").is_some());
        assert!(viewer_schema.get("wrap_quick_view").is_some());
    }

    /// v2-b task 1.1: `viewer.maximized_f3` — the F3 viewer's maximized
    /// preference — crosses `Command::UpdateSettings` as an optional field
    /// and `SettingsSnapshot`'s `[viewer]` section as a typed bool, on the
    /// same additive-field pattern as `wrap_f3`/`wrap_quick_view` above.
    #[test]
    fn viewer_maximized_f3_is_covered_by_update_and_snapshot_schema() {
        let command: Command = serde_json::from_value(json!({
            "UpdateSettings": {
                "maximized_f3": true
            }
        }))
        .expect("deserialize maximized_f3 update");
        let Command::UpdateSettings { maximized_f3, .. } = command else {
            panic!("expected UpdateSettings");
        };
        assert_eq!(maximized_f3, Some(true));

        let viewer = ViewerSettingsSnapshot {
            default_mode: ViewerDefaultMode::Auto,
            wrap_f3: false,
            wrap_quick_view: false,
            maximized_f3: true,
        };
        let value = serde_json::to_value(viewer).expect("serialize viewer settings");
        assert_eq!(value.pointer("/maximized_f3"), Some(&json!(true)));

        let schema = serde_json::to_value(schemars::schema_for!(PublicApiSurface))
            .expect("serialize public schema");
        let viewer_schema = schema
            .pointer("/definitions/ViewerSettingsSnapshot/properties")
            .expect("viewer schema properties");
        assert!(viewer_schema.get("maximized_f3").is_some());
    }

    #[test]
    fn query_session_serializes_as_unit_variant() {
        assert_eq!(
            serde_json::to_value(Query::Session).expect("serialize"),
            json!("Session")
        );
    }

    #[test]
    fn session_flush_command_serializes_as_unit_variant() {
        assert_eq!(
            serde_json::to_value(Command::SessionFlush).expect("serialize"),
            json!("SessionFlush")
        );
    }

    /// `QueryResult::Session` carries v1 session-store fields — paths,
    /// cursor/selection basenames, history stacks — never directory listings.
    #[test]
    fn session_query_result_round_trips_v1_fields() {
        let result = QueryResult::Session(SessionSnapshot {
            active_side: PaneSide::Right,
            quick_view_enabled: false,
            left: SessionPaneSnapshot {
                active_tab: 1,
                tabs: vec![
                    SessionTabSnapshot {
                        route: PaneRoute::file(VPathRepr::from("/a")),
                        cursor_name: Some("readme.md".into()),
                        selected_names: vec!["a.txt".into(), "b.txt".into()],
                        history_back: vec![PaneRoute::file("/")],
                        history_forward: vec![],
                    },
                    SessionTabSnapshot {
                        route: PaneRoute::file(VPathRepr::from("/b")),
                        cursor_name: None,
                        selected_names: vec![],
                        history_back: vec![],
                        history_forward: vec![PaneRoute::file("/c")],
                    },
                ],
            },
            right: SessionPaneSnapshot {
                active_tab: 0,
                tabs: vec![SessionTabSnapshot {
                    route: PaneRoute::file(VPathRepr::from("/c")),
                    cursor_name: None,
                    selected_names: vec![],
                    history_back: vec![],
                    history_forward: vec![],
                }],
            },
        });
        let value = serde_json::to_value(&result).expect("serialize");
        assert_eq!(value.pointer("/Session/active_side"), Some(&json!("right")));
        assert_eq!(
            value.pointer("/Session/left/tabs/0/cursor_name"),
            Some(&json!("readme.md"))
        );
        assert_eq!(
            value.pointer("/Session/left/tabs/0/selected_names"),
            Some(&json!(["a.txt", "b.txt"]))
        );
        assert!(
            value.pointer("/Session/left/tabs/0/rows").is_none(),
            "session snapshot must not carry listing rows"
        );
        let round_tripped: QueryResult = serde_json::from_value(value).expect("deserialize");
        assert_eq!(round_tripped, result);
    }

    #[test]
    fn enumeration_phase_stalled_and_cancelled_round_trip_and_carry_no_error() {
        for phase in [EnumerationPhase::Stalled, EnumerationPhase::Cancelled] {
            let value = serde_json::to_value(phase).expect("phase should serialize");
            let round_tripped: EnumerationPhase =
                serde_json::from_value(value.clone()).expect("phase should deserialize");
            assert_eq!(
                round_tripped, phase,
                "phase must round-trip unchanged: {value:?}"
            );
        }

        let stalled = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: vec![],
            total: 0,
            generation: 1,
            cursor_index: None,
            complete: false,
            enumeration_phase: EnumerationPhase::Stalled,
            has_parent_entry: false,
            listing_error: None,
        };
        let stalled_value = serde_json::to_value(&stalled).expect("WindowResult should serialize");
        assert_eq!(stalled_value["enumeration_phase"], json!("Stalled"));
        assert_eq!(stalled_value["listing_error"], json!(null));
        assert_eq!(
            stalled_value["complete"],
            json!(false),
            "Stalled must not report completion"
        );

        let cancelled = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: None,
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 0,
            rows: vec![],
            total: 0,
            generation: 1,
            cursor_index: None,
            complete: true,
            enumeration_phase: EnumerationPhase::Cancelled,
            has_parent_entry: false,
            listing_error: None,
        };
        let cancelled_value =
            serde_json::to_value(&cancelled).expect("WindowResult should serialize");
        assert_eq!(cancelled_value["enumeration_phase"], json!("Cancelled"));
        assert_eq!(cancelled_value["listing_error"], json!(null));
    }

    /// workspace-find-redesign 6.1: the submitted-query summary carries the
    /// whole typed criteria model (roots with a reopenable identity, name and
    /// content modes with independent flags, scope, exclusions, hidden,
    /// dates, extension groups), and criteria refusals are a typed,
    /// field-addressed error kind.
    #[test]
    fn find_criteria_contract_is_in_the_public_schema() {
        let schema = schemars::schema_for!(PublicApiSurface);
        let value = serde_json::to_value(&schema).expect("schema serializes");
        for field in [
            "scope",
            "roots",
            "name_mode",
            "name_target",
            "name_match_case",
            "content_mode",
            "content_match_case",
            "content_whole_word",
            "extension_groups",
            "modified",
            "hidden",
            "exclude_files",
            "exclude_folders",
        ] {
            assert!(
                value
                    .pointer(&format!("/definitions/FindQueryInfo/properties/{field}"))
                    .is_some(),
                "FindQueryInfo must carry `{field}`"
            );
        }
        let root = value
            .pointer("/definitions/FindQueryRoot/properties")
            .expect("FindQueryRoot definition");
        assert!(root.get("path").is_some() && root.get("remote").is_some());
        let kinds = serde_json::to_string(
            value
                .pointer("/definitions/ApiErrorKind")
                .expect("ApiErrorKind definition"),
        )
        .expect("kinds render");
        assert!(
            kinds.contains("InvalidFindCriteria"),
            "criteria refusals need their own error kind"
        );
        assert!(value.pointer("/definitions/FindCriteriaProblem").is_some());
    }

    #[test]
    fn find_ignore_and_match_position_wire_contract() {
        fn additive<T>(legacy: Value, fields: Value)
        where
            T: serde::de::DeserializeOwned + serde::Serialize,
        {
            let old = serde_json::from_value::<T>(legacy.clone()).expect("legacy payload");
            let old = serde_json::to_value(old).expect("serialize defaults");
            let mut extended = legacy;
            for (key, value) in fields.as_object().expect("additive fields") {
                assert!(old.get(key).is_none(), "{key} must default to absent");
                extended[key] = value.clone();
            }
            let new = serde_json::from_value::<T>(extended).expect("extended payload");
            let new = serde_json::to_value(new).expect("serialize additive fields");
            for (key, value) in fields.as_object().expect("additive fields") {
                assert_eq!(&new[key], value, "{key}");
            }
        }

        additive::<FindCriteriaDraft>(
            json!({"scope":"current_pane","name":"*.txt","name_mode":"text",
                   "name_target":"name","name_match_case":false,"content_mode":"contains",
                   "content_match_case":false,"content_whole_word":false,
                   "target":"all","hidden":"include"}),
            json!({"skip_git_ignored":true}),
        );
        additive::<FindQueryInfo>(
            serde_json::to_value(find_query_info_example()).expect("query fixture"),
            json!({"skip_git_ignored":true}),
        );
        for status in ["applied", "outside_worktree", "non_local", "unavailable"] {
            additive::<FindRootStatus>(json!({"state":"complete"}), json!({"git_ignore":status}));
        }
        let legacy: FindCoverage =
            serde_json::from_value(json!({"complete":true,"roots":[]})).expect("legacy coverage");
        assert_eq!(legacy.skipped_git_ignored, 0);
        let coverage = FindCoverage {
            skipped_git_ignored: 3,
            ..legacy
        };
        let wire = serde_json::to_value(&coverage).expect("serialize coverage");
        assert_eq!(wire["skipped_git_ignored"], 3);
        assert_eq!(
            serde_json::from_value::<FindCoverage>(wire).expect("coverage"),
            coverage
        );

        let row = json!({"name":"hit.txt","size":12,"is_dir":false,
                        "is_symlink":false,"is_hidden":false,"mtime":null,"selected":false});
        additive::<Row>(row.clone(), json!({"match_line":2,"match_column":5}));
        let mut hit = row;
        hit["hit"] = json!(0);
        hit["path"] = json!("/hit.txt");
        additive::<FindResultHit>(hit, json!({"match_line":2,"match_column":5}));
        additive::<ToolsSettingsSnapshot>(
            json!({"editor":"code"}),
            json!({"editor_line_args":["--goto","{path}:{line}:{column}"]}),
        );
        for value in [Value::Null, json!(["--goto", "{path}:{line}"])] {
            let command: Command = serde_json::from_value(json!({"UpdateSettings":{
                "editor_line_args":value
            }}))
            .expect("settings update");
            let wire = serde_json::to_value(command).expect("serialize update");
            assert_eq!(wire["UpdateSettings"].get("editor_line_args"), Some(&value));
        }
        let legacy: Command =
            serde_json::from_value(json!({"UpdateSettings":{}})).expect("legacy settings update");
        let wire = serde_json::to_value(legacy).expect("serialize legacy update");
        assert!(wire["UpdateSettings"].get("editor_line_args").is_none());
        for (wire, problem) in [
            ("git_disabled", FindCriteriaProblem::GitDisabled),
            ("git_not_installed", FindCriteriaProblem::GitNotInstalled),
        ] {
            let serialized = serde_json::to_value(&problem).expect("serialize criteria problem");
            assert_eq!(serialized["kind"], wire);
            assert_eq!(
                serde_json::from_value::<FindCriteriaProblem>(serialized).expect("problem"),
                problem
            );
        }
        let reason = FindSkipReason::GitIgnoreUnavailable;
        let wire = serde_json::to_value(reason).expect("serialize skip reason");
        assert_eq!(wire, "git_ignore_unavailable");
        assert_eq!(
            serde_json::from_value::<FindSkipReason>(wire).expect("reason"),
            reason
        );
    }

    #[test]
    fn archive_api_contracts() {
        let schema = serde_json::to_value(schemars::schema_for!(PublicApiSurface)).unwrap();
        let definitions = &schema["definitions"];
        for name in ["ArchiveUnlockArgs", "PackArgs"] {
            assert_eq!(
                definitions[name]["properties"]["password"]["writeOnly"], true,
                "{name}"
            );
        }
        let query = serde_json::from_value::<Query>(json!({
            "ArchiveIndexStatus": {"archive": "/fixture.tar.zst"}
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(query).unwrap(),
            json!({
                "ArchiveIndexStatus": {"archive": "/fixture.tar.zst"}
            })
        );
        let command = serde_json::from_value::<Command>(json!({
            "Execute": {"id": "file.pack", "args": {"name": "out.zip", "password": "fixture-secret"}}
        })).unwrap();
        assert!(!format!("{command:?}").contains("fixture-secret"));
        assert!(serde_json::to_value(command).unwrap()["Execute"]["args"]
            .get("password")
            .is_none());

        let unlock: ArchiveUnlockArgs = serde_json::from_value(json!({
            "archive": "/fixture.zip", "password": "fixture-secret"
        }))
        .unwrap();
        assert_eq!(unlock.password.expose_secret(), "fixture-secret");
        let pack: PackArgs = serde_json::from_value(json!({
            "name": "out.zip", "encryption": {"method": "aes256"}, "password": "fixture-secret"
        }))
        .unwrap();
        assert_eq!(
            pack.password.as_ref().unwrap().expose_secret(),
            "fixture-secret"
        );
        let legacy: PackArgs = serde_json::from_value(json!({"name": "legacy.zip"})).unwrap();
        assert_eq!(
            serde_json::to_value(legacy).unwrap(),
            json!({"name": "legacy.zip"})
        );
        let answer: Command = serde_json::from_value(json!({
            "ResolveArchivePassword": {"job": 42, "decision": "Retry", "password": "fixture-secret"}
        }))
        .unwrap();
        for debug in [
            format!("{unlock:?}"),
            format!("{pack:?}"),
            format!("{answer:?}"),
        ] {
            assert!(debug.contains("[REDACTED]"));
            assert!(!debug.contains("fixture-secret"));
        }
        for output in [
            serde_json::to_value(unlock).unwrap(),
            serde_json::to_value(pack).unwrap(),
            serde_json::to_value(answer).unwrap(),
        ] {
            assert_no_archive_password(&output);
        }
    }

    fn assert_no_archive_password(value: &Value) {
        match value {
            Value::Object(object) => {
                assert!(
                    !object.contains_key("password"),
                    "unexpected password field"
                );
                for child in object.values() {
                    assert_no_archive_password(child);
                }
            }
            Value::Array(children) => children.iter().for_each(assert_no_archive_password),
            Value::String(value) => assert!(!value.contains("fixture-secret")),
            _ => {}
        }
    }

    #[test]
    fn archive_api_all_output_schemas_exclude_password() {
        // Each root schema includes its reachable definitions. Generate them
        // separately so write-only input declarations cannot hide a leak.
        for schema in [
            schemars::schema_for!(QueryResult),
            schemars::schema_for!(Event),
            schemars::schema_for!(ApiError),
        ] {
            assert_no_archive_password(&serde_json::to_value(schema).unwrap());
        }
    }

    #[test]
    fn edit_session_wire_contract_round_trips() {
        round_trip::<Query>(json!("EditSessions"));
        round_trip::<QueryResult>(json!({"EditSessions": [{
            "id": "recovered",
            "temp_path": "/private/notes.txt",
            "state": "recovered_dirty",
            "dirty": true,
            "conflict": false
        }]}));
        round_trip::<Event>(json!({"EditSessionsChanged": {"generation": 7}}));
        round_trip::<ApiErrorKind>(json!("edit_session_conflict"));
    }

    fn round_trip<T: serde::de::DeserializeOwned + Serialize>(json: Value) {
        let decoded: T = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), json);
    }

    #[test]
    fn public_api_schema_snapshot() {
        let schema = schemars::schema_for!(PublicApiSurface);
        let rendered =
            serde_json::to_string_pretty(&schema).expect("schema should serialize to JSON");
        let value: Value =
            serde_json::from_str(&rendered).expect("public API schema JSON is parseable");
        let kinds: Vec<&str> = value
            .pointer("/definitions/ConnectionKind/oneOf")
            .and_then(Value::as_array)
            .expect("ConnectionKind oneOf")
            .iter()
            .filter_map(|variant| variant.pointer("/enum/0").and_then(Value::as_str))
            .collect();
        assert!(
            kinds.contains(&"smb"),
            "ConnectionKind must include smb, got {kinds:?}"
        );
        assert!(
            value
                .pointer("/definitions/ConnectionInfo/properties/share")
                .is_some(),
            "ConnectionInfo must carry optional share"
        );
        assert!(
            value
                .pointer("/definitions/ConnectionInfo/properties/password")
                .is_none(),
            "ConnectionInfo must not include a password field"
        );
        insta::assert_snapshot!(rendered);
    }

    #[test]
    fn vcs_quick_actions_contract_round_trips_and_defaults() {
        let cmd = Command::RunVcsQuickAction(Box::new(VcsQuickActionRequest {
            provider: VcsQuickActionProvider::Git,
            action: VcsQuickActionKind::Commit,
            scope: None,
            paths: vec![r"S:\repo\file.rs".to_owned()],
            dry_run: true,
        }));
        let val = serde_json::to_value(&cmd).expect("serialize RunVcsQuickAction");
        assert_eq!(
            serde_json::from_value::<Command>(val).expect("deserialize RunVcsQuickAction"),
            cmd
        );

        let plan = QueryResult::VcsQuickActionOutcome(Box::new(VcsQuickActionPlan {
            provider: VcsQuickActionProvider::Svn,
            action: VcsQuickActionKind::Update,
            client: "TortoiseSVN".to_owned(),
            executable: r"C:\Program Files\TortoiseSVN\bin\TortoiseProc.exe".to_owned(),
            args: vec!["/command:update".to_owned()],
            cwd: Some(r"S:\wc".to_owned()),
            targets: vec![r"S:\wc".to_owned()],
            uses_path_file: false,
            dry_run: true,
        }));
        let plan_val = serde_json::to_value(&plan).expect("serialize plan");
        assert_eq!(
            serde_json::from_value::<QueryResult>(plan_val).expect("deserialize plan"),
            plan
        );

        let settings = QueryResult::VcsQuickActionsSettings(VcsQuickActionsSettings {
            enabled: true,
            git_client_installed: true,
            svn_client_installed: false,
            git_unavailable_reason: None,
            svn_unavailable_reason: Some("Install TortoiseSVN".to_owned()),
        });
        let settings_val = serde_json::to_value(&settings).expect("serialize settings");
        assert_eq!(
            serde_json::from_value::<QueryResult>(settings_val).expect("deserialize settings"),
            settings
        );

        // Legacy TabSnapshot JSON without quick-action flags defaults both to false.
        let legacy_tab = json!({
            "tab": 1,
            "route": {"kind": "file", "path": "/a"},
            "path": "/a",
            "sort_key": "Name",
            "sort_direction": "Asc",
            "filter": null,
            "total": 0
        });
        let parsed: TabSnapshot = serde_json::from_value(legacy_tab).expect("legacy TabSnapshot");
        assert!(!parsed.git_quick_actions_available);
        assert!(!parsed.svn_quick_actions_available);
    }

    #[test]
    fn user_commands_wire_shapes_round_trip() {
        let def = UserCommandDefinition {
            id: "git-status".to_owned(),
            title: "Git Status".to_owned(),
            program: "git".to_owned(),
            args: vec!["status".to_owned(), "-sb".to_owned()],
            cwd: UserCommandCwd::ActiveDir,
            run_mode: UserCommandRunMode::Capture,
            confirm: false,
        };
        let save_cmd = Command::SaveUserCommands {
            commands: vec![def.clone()],
        };
        let save_val = serde_json::to_value(&save_cmd).expect("serialize SaveUserCommands");
        assert_eq!(
            serde_json::from_value::<Command>(save_val).expect("deserialize SaveUserCommands"),
            save_cmd
        );

        let pin_cmd = Command::SetPinnedCommands {
            pinned_commands: vec!["user:git-status".to_owned()],
        };
        let pin_val = serde_json::to_value(&pin_cmd).expect("serialize SetPinnedCommands");
        assert_eq!(
            serde_json::from_value::<Command>(pin_val).expect("deserialize SetPinnedCommands"),
            pin_cmd
        );

        let run_cmd = Command::RunUserCommand(Box::new(UserCommandRunRequest {
            id: "git-status".to_owned(),
            scope: None,
            dry_run: true,
            confirmed: false,
        }));
        let run_val = serde_json::to_value(&run_cmd).expect("serialize RunUserCommand");
        assert_eq!(
            serde_json::from_value::<Command>(run_val).expect("deserialize RunUserCommand"),
            run_cmd
        );

        let query = Query::UserCommands;
        let query_val = serde_json::to_value(&query).expect("serialize Query::UserCommands");
        assert_eq!(
            serde_json::from_value::<Query>(query_val).expect("deserialize Query::UserCommands"),
            query
        );

        let snap = QueryResult::UserCommands(UserCommandsSnapshot {
            commands: vec![UserCommandSnapshot {
                id: def.id.clone(),
                title: def.title.clone(),
                program: def.program.clone(),
                args: def.args.clone(),
                cwd: def.cwd.clone(),
                run_mode: def.run_mode,
                confirm: def.confirm,
                pinned: true,
            }],
            path: Some("/cfg/commands.toml".to_owned()),
            load_error: None,
        });
        let snap_val = serde_json::to_value(&snap).expect("serialize UserCommands");
        assert_eq!(
            serde_json::from_value::<QueryResult>(snap_val).expect("deserialize UserCommands"),
            snap
        );

        let outcome =
            QueryResult::UserCommandOutcome(Box::new(UserCommandRunOutcome::StartedCapture {
                plan: UserCommandRunPlan {
                    id: "git-status".to_owned(),
                    title: "Git Status".to_owned(),
                    program: "git".to_owned(),
                    args: vec!["status".to_owned(), "-sb".to_owned()],
                    cwd: Some("/repo".to_owned()),
                    run_mode: UserCommandRunMode::Capture,
                    target_count: 1,
                    uses_list_file: false,
                    dry_run: false,
                },
                run_id: CmdlineRunId::new(7),
            }));
        let outcome_val = serde_json::to_value(&outcome).expect("serialize UserCommandOutcome");
        assert_eq!(
            serde_json::from_value::<QueryResult>(outcome_val)
                .expect("deserialize UserCommandOutcome"),
            outcome
        );
    }

    #[test]
    fn smb_connection_info_round_trips_share_without_password() {
        let info = ConnectionInfo {
            transport: Default::default(),
            id: "c0a1b2c3d4e5f607".into(),
            nickname: "team".into(),
            kind: ConnectionKind::Smb,
            host: "nas.local".into(),
            port: 445,
            username: String::new(),
            remote_root: None,
            auto_reconnect: false,
            share: Some("Team".into()),
            location_id: "loc:smb:nas.local/Team".into(),
            connected: false,
            availability: LocationAvailability::Unknown,
            credential_present: false,
            auth: Default::default(),
            key_file: None,
        };
        let encoded = serde_json::to_value(&info).expect("SMB ConnectionInfo serializes");
        assert_eq!(encoded.get("kind"), Some(&json!("smb")));
        assert_eq!(encoded.get("share"), Some(&json!("Team")));
        assert_eq!(encoded.get("credential_present"), Some(&json!(false)));
        assert!(
            encoded.get("password").is_none(),
            "SMB ConnectionInfo must not emit a password field, got {encoded}"
        );
        let round_tripped: ConnectionInfo =
            serde_json::from_value(encoded).expect("SMB ConnectionInfo deserializes");
        assert_eq!(round_tripped, info);
    }

    #[test]
    fn space_usage_window_and_event_round_trip_and_legacy_window_without_usage_deserializes() {
        let usage = UsageWindow {
            scan: UsageRunState::Finished,
            finished_at: Some(1_700_000_000_000),
            detail_retained: true,
            folder: UsageEntry {
                state: UsageState::Done,
                bytes: 100_000,
                share_bps: Some(10_000),
                approximate: false,
            },
            subfolders_done: 2,
            subfolders_total: 2,
            rows: vec![
                None,
                Some(UsageEntry {
                    state: UsageState::Done,
                    bytes: 40_000,
                    share_bps: Some(4_000),
                    approximate: false,
                }),
                Some(UsageEntry {
                    state: UsageState::Stale,
                    bytes: 60_000,
                    share_bps: Some(6_000),
                    approximate: true,
                }),
            ],
        };
        let window = WindowResult {
            selection_context: None,
            quick_search: None,
            usage: Some(Box::new(usage)),
            svn: None,
            columns: None,
            view_mode: Default::default(),
            timeline: None,
            sections: None,
            thumbnails: None,
            git: None,
            initial_read_count: None,
            file_colors_recheck_at: None,
            source_id: 1,
            rows: vec![],
            total: 2,
            generation: 4,
            cursor_index: None,
            complete: true,
            enumeration_phase: EnumerationPhase::Complete,
            has_parent_entry: true,
            listing_error: None,
        };
        let encoded = serde_json::to_value(&window).expect("serialize WindowResult with usage");
        assert_eq!(encoded.pointer("/usage/scan"), Some(&json!("finished")));
        assert_eq!(encoded.pointer("/usage/folder/state"), Some(&json!("done")));
        assert_eq!(
            encoded.pointer("/usage/rows/1/share_bps"),
            Some(&json!(4000))
        );
        assert_eq!(
            encoded.pointer("/usage/rows/2/state"),
            Some(&json!("stale"))
        );
        let decoded: WindowResult = serde_json::from_value(encoded).expect("deserialize");
        assert_eq!(decoded, window);

        // `usage: None` must be omitted on the wire.
        let mut without_usage = window.clone();
        without_usage.usage = None;
        let encoded_none = serde_json::to_value(&without_usage).expect("serialize without usage");
        assert!(
            encoded_none.get("usage").is_none(),
            "usage: None must be skipped when serializing"
        );

        // Legacy payload without `usage` must deserialize cleanly with `usage: None`.
        let legacy: WindowResult = serde_json::from_value(json!({
            "rows": [],
            "total": 0,
            "generation": 1,
            "cursor_index": null,
            "complete": true,
            "enumeration_phase": "Complete",
            "listing_error": null
        }))
        .expect("legacy WindowResult without usage must deserialize");
        assert!(legacy.usage.is_none());

        // Event::SpaceUsageChanged is invalidation-only.
        let event = Event::SpaceUsageChanged { generation: 7 };
        let event_json = serde_json::to_value(&event).expect("serialize event");
        assert_eq!(
            event_json,
            json!({ "SpaceUsageChanged": { "generation": 7 } })
        );
        let event_back: Event = serde_json::from_value(event_json).expect("deserialize event");
        assert_eq!(event_back, event);

        // Typed refusal kind exists and round-trips.
        let kind_json = serde_json::to_value(ApiErrorKind::SpaceUsageUnsupported).expect("kind");
        let kind_back: ApiErrorKind = serde_json::from_value(kind_json).expect("kind back");
        assert_eq!(kind_back, ApiErrorKind::SpaceUsageUnsupported);
    }

    #[test]
    fn trash_api_wire_contracts_round_trip() {
        let route = PaneRoute::Trash {
            filter: "report".to_owned(),
            cursor: Some("v1:fake:1".to_owned()),
        };
        assert_eq!(route.file_path(), None);
        let encoded_route = serde_json::to_value(&route).expect("serialize Trash route");
        assert_eq!(encoded_route.get("kind"), Some(&json!("trash")));
        let decoded_route: PaneRoute = serde_json::from_value(encoded_route).expect("decode route");
        assert_eq!(decoded_route, route);

        let query = Query::TrashWindow {
            pane: PaneSide::Left,
            tab: TabId::new(1),
            offset: 0,
            len: DEFAULT_TRASH_WINDOW_LEN,
            sort: Some(TrashSort::default()),
            filter: None,
        };
        let encoded_query = serde_json::to_value(&query).expect("serialize TrashWindow query");
        let decoded_query: Query = serde_json::from_value(encoded_query).expect("decode query");
        assert_eq!(decoded_query, query);

        let window = TrashWindow {
            pane: PaneSide::Left,
            tab: TabId::new(1),
            generation: 3,
            selection_revision: 2,
            total: 1,
            filtered_total: 1,
            truncated: false,
            total_seen: 1,
            loading: false,
            sort: TrashSort::default(),
            filter: String::new(),
            cursor: Some("v1:fake:1".to_owned()),
            selected_count: 1,
            sources: vec![TrashSourceStatus {
                id: "home".to_owned(),
                label: "Trash".to_owned(),
                state: TrashSourceState::Complete,
                detail: None,
                orphan_info_count: 0,
                malformed_count: 0,
            }],
            support: TrashPlatformSupport::Supported,
            rows: vec![TrashRow {
                key: "v1:fake:1".to_owned(),
                name: "report.txt".to_owned(),
                original_location: Some("/docs/report.txt".to_owned()),
                deleted_at_secs: Some(1_700_000_000),
                size_bytes: Some(42),
                kind: TrashItemKind::File,
                source_id: "home".to_owned(),
                source_label: "Trash".to_owned(),
                can_restore_original: true,
                selected: true,
            }],
        };
        let result = QueryResult::TrashWindow(window.clone());
        let encoded_res = serde_json::to_value(&result).expect("serialize TrashWindow");
        let decoded_res: QueryResult = serde_json::from_value(encoded_res).expect("decode result");
        assert_eq!(decoded_res, result);

        let capture = TrashCapture {
            pane: PaneSide::Left,
            tab: TabId::new(1),
            inventory_generation: 3,
            selection_revision: 2,
        };
        let cap_json = serde_json::to_value(&capture).expect("capture");
        assert_eq!(
            serde_json::from_value::<TrashCapture>(cap_json).expect("decode capture"),
            capture
        );

        let event = Event::TrashUpdated {
            pane: PaneSide::Left,
            tab: TabId::new(1),
            generation: 4,
        };
        let ev_json = serde_json::to_value(&event).expect("event");
        assert_eq!(
            serde_json::from_value::<Event>(ev_json).expect("decode event"),
            event
        );

        for kind in [
            ApiErrorKind::AlreadyInTrash,
            ApiErrorKind::StaleInventory,
            ApiErrorKind::InventoryTruncated,
            ApiErrorKind::DestinationNotLocal,
            ApiErrorKind::Unsupported {
                reason: "Finder required".to_owned(),
            },
        ] {
            let v = serde_json::to_value(&kind).expect("serialize error kind");
            assert_eq!(
                serde_json::from_value::<ApiErrorKind>(v).expect("decode error kind"),
                kind
            );
        }

        for fail_kind in [
            ItemFailureKind::MissingOrSpent,
            ItemFailureKind::CrossVolume,
            ItemFailureKind::OriginalVolumeUnavailable,
            ItemFailureKind::Refused,
        ] {
            let v = serde_json::to_value(fail_kind).expect("serialize fail kind");
            assert_eq!(
                serde_json::from_value::<ItemFailureKind>(v).expect("decode fail kind"),
                fail_kind
            );
        }
    }
}

#[cfg(test)]
#[test]
fn elevated_retry_old_decisions_and_explicit_review() {
    let old: FailureDecisions = serde_json::from_str(
        r#"{"retry":"Available","skip":"Available","skip_all":"Available","abort":"Available"}"#,
    )
    .unwrap();
    assert_eq!(old.retry_elevated, None);
    let command = Command::RetryElevated {
        job: JobId::new(1),
        items: vec![0],
        generation: None,
        dry_run: true,
        expect_digest: None,
        offset: 0,
        len: 128,
    };
    let encoded = serde_json::to_value(&command).unwrap();
    assert_eq!(encoded["RetryElevated"]["dry_run"], true);
    assert_eq!(serde_json::from_value::<Command>(encoded).unwrap(), command);
}

mod elevation;
pub use elevation::*;
