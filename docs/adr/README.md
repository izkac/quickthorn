# Architecture Decision Records

Canonical index of ADRs for this project. See [decisions.md](../decisions.md) for the full convention (when to write, template, cross-links with OpenSpec).

The product was called **Helm** until version 0.9.1. ADRs up to 0222 keep that name.

| #    | Title | Status | Date |
| ---- | ----- | ------ | ---- |
| 0001 | Prove Phase 0 with a tracer-bullet vertical slice | Accepted | 2026-07-23 |
| 0002 | Bound listings at the API; snapshot-guard the contract | Accepted | 2026-07-23 |
| 0003 | Fake provider behind `dev-fixtures`; permanent stack wiring | Accepted | 2026-07-23 |
| 0004 | Remote core over SSH stdio is a supported future topology | Accepted | 2026-07-26 |
| 0005 | `VfsProvider` is sync and object-safe; the engine owns threading | Accepted | 2026-07-26 |
| 0006 | Entry names carry exact OS bytes; display is a lossy projection | Accepted | 2026-07-26 |
| 0007 | Columnar listing table with stable `EntryId`s and permutation views | Accepted | 2026-07-26 |
| 0008 | Benchmark budgets gate CI at budget × runner multiplier | Accepted | 2026-07-26 |
| 0009 | Commands are string-identified; the registry snapshot makes P3 a CI gate | Accepted | 2026-07-26 |
| 0010 | The frontend API is tab-addressed and transport-neutral | Accepted | 2026-07-26 |
| 0011 | `EntryId` stability is scoped to one enumeration; holders reconcile by epoch | Accepted (amended by 0140) | 2026-07-26 |
| 0012 | Atomic publish is a provider obligation, never an engine recipe | Accepted | 2026-07-27 |
| 0013 | A failed chunk is terminal for publication, enforced at the handle | Accepted | 2026-07-27 |
| 0014 | `LocalProvider` stages beside the destination and hides staging from its own surface | Accepted | 2026-07-27 |
| 0015 | One conformance suite over every provider; platform differences are declared, not omitted | Accepted | 2026-07-27 |
| 0016 | Faults are scheduled and deterministic; crash simulation is abandon-and-inspect | Accepted | 2026-07-27 |
| 0017 | The shell renders; core decides. The bridge forwards and nothing more | Accepted | 2026-07-27 |
| 0018 | Frontend types are generated from the API's schema snapshot, never hand-written | Accepted | 2026-07-27 |
| 0019 | A GUI is gated by driving it; timing is enforced only where the host can answer | Accepted | 2026-07-27 |
| 0020 | The operation engine never sees the workspace; one event bus carries both streams | Accepted | 2026-07-30 |
| 0021 | A checkpoint is an item boundary; resume redoes the in-flight item | Accepted | 2026-07-30 |
| 0022 | A conflict parks the job as data; the resolution arrives as a command | Accepted | 2026-07-30 |
| 0023 | The desktop owns queue location and attaches one engine at open | Accepted | 2026-07-30 |
| 0024 | Recovered jobs show-and-wait; ResumeRecovered arms them | Accepted | 2026-07-30 |
| 0025 | Recoverable delete is OS trash via platform; never VFS delete | Accepted | 2026-07-31 |
| 0026 | Shift+F4 creates an empty file via the engine; Fail on exists; no editor yet | Accepted | 2026-07-31 |
| 0027 | Second frontend is in-process helm-tui over the same core | Accepted | 2026-07-31 |
| 0028 | Archives auto-mount as path-keyed VFS providers on a shared MountTable | Accepted | 2026-08-01 |
| 0029 | Trash falls back to VFS delete when to_os_path is Unsupported | Accepted | 2026-08-01 |
| 0030 | Pack is a first-class job; format from destination extension | Accepted | 2026-08-01 |
| 0031 | Rar support is an opt-in unrar Cargo feature (default off) | Accepted | 2026-08-01 |
| 0032 | Locations registry from OS drives; VolumeKind includes Network | Accepted | 2026-08-01 |
| 0033 | Listing deadlines live on ListingSession; open never waits on list | Accepted | 2026-08-01 |
| 0034 | SFTP is a sync VfsProvider; remotes are Locations | Accepted | 2026-08-01 |
| 0035 | SFTP writes use staging atomic publish; transfer is ordinary Engine jobs | Accepted | 2026-08-01 |
| 0036 | SFTP reconnect is provider-transparent offset resume | Accepted | 2026-08-01 |
| 0037 | SFTP passwords via OS keychain; host keys TOFU with accept-new | Accepted | 2026-08-01 |
| 0038 | MVP NAS browsing via assisted OS mounts (no in-app SMB) | Accepted | 2026-08-01 |
| 0039 | mDNS discovery probe in platform; candidates are not Locations | Accepted | 2026-08-01 |
| 0040 | Connection manager: TOML under data_dir; secrets stay keychain; CLI/core before UI | Accepted | 2026-08-02 |
| 0041 | Find session is a virtual listing; chunked content; no global index | Accepted | 2026-08-02 |
| 0042 | Streaming ViewerSession; no full-file load; re-open/skip; VFS-generic | Accepted | 2026-08-02 |
| 0043 | Quick view is a second ViewerSession overlay; listings preserved | Accepted | 2026-08-02 |
| 0044 | F4 opens external editor via platform port; local OS paths only | Accepted | 2026-08-02 |
| 0045 | Multi-rename is one Engine job; undo is one reverse job | Accepted | 2026-08-02 |
| 0046 | Open-terminal uses a platform TerminalLauncher port | Accepted | 2026-08-02 |
| 0047 | Settings live in helm-core as a versioned TOML store | Accepted | 2026-08-02 |
| 0048 | One `UpdateSettings` command with optional fields | Accepted | 2026-08-02 |
| 0049 | Theme is a `data-theme` attribute applied before first render | Accepted | 2026-08-02 |
| 0050 | Motion lives on chrome and never on rows, enforced by a gate | Accepted | 2026-08-02 |
| 0051 | UI entry-point commands succeed as no-ops; shell opens chrome | Accepted | 2026-08-03 |
| 0052 | Tab history via dedicated `Query::TabHistory` | Accepted | 2026-08-03 |
| 0053 | Session state is a separate versioned TOML store in core | Accepted | 2026-08-04 |
| 0054 | Session cursor and selection restore by basename | Accepted | 2026-08-04 |
| 0055 | Desktop UI e2e is Playwright against the real webview via a feature-gated bridge | Accepted | 2026-08-04 |
| 0056 | Locations list via dedicated `Query::Locations` | Accepted | 2026-08-04 |
| 0057 | Keymap overrides live in `keymap.toml`; precedence is default → preset → variant → user | Accepted | 2026-08-05 |
| 0058 | Permanent-delete confirmation is a core policy, not a frontend courtesy | Accepted | 2026-08-05 |
| 0059 | Configured panel defaults apply at workspace construction, not retroactively | Accepted | 2026-08-05 |
| 0060 | Config-load failures are shown where the user already is, not only in the settings screen | Accepted | 2026-08-06 |
| 0061 | Viewer / find / rename / connections state is read via Query | Accepted | 2026-08-07 |
| 0062 | Relative desktop perf gate from a committed VM baseline | Accepted | 2026-08-07 |
| 0063 | The release gate is a soak suite's exit code | Accepted | 2026-08-08 |
| 0064 | Gate budgets calibrate to measurements, never to defects | Accepted | 2026-08-08 |
| 0065 | Local same-provider fast copy via kernel mechanisms | Accepted | 2026-08-08 |
| 0066 | Desktop installers via Tauri bundling and draft GitHub Releases | Accepted | 2026-08-09 |
| 0067 | Counterbalance relative copy-throughput acceptance | Accepted | 2026-08-10 |
| 0068 | One desktop gateway owns core command dispatch | Accepted | 2026-08-12 |
| 0069 | Discoverability chrome projects the command registry | Accepted | 2026-08-12 |
| 0070 | View-index mutations carry listing generation | Accepted | 2026-08-12 |
| 0071 | TUI shell state is query-backed presentation | Accepted | 2026-08-13 |
| 0072 | Night Helm Mk II with Phosphor icons is Helm's visual identity | Accepted | 2026-08-13 |
| 0073 | regex crate for find name patterns | Accepted | 2026-08-14 |
| 0074 | Find results overlay a tab as a pane mode | Accepted | 2026-08-15 |
| 0075 | Unix drive capacity uses libc statvfs at the platform boundary | Accepted | 2026-08-15 |
| 0076 | Pane capacity is a cached location projection | Accepted | 2026-08-16 |
| 0077 | Desktop hydrates the drive cache off the workspace lock | Accepted | 2026-08-16 |
| 0078 | Hotlist favorites use a separate immediate-write store | Accepted; amended by ADR-0119 | 2026-08-16 |
| 0079 | Desktop file panel renders an optimistic cursor preview | Accepted | 2026-08-22 |
| 0080 | Viewer search is bounded session state | Accepted | 2026-08-24 |
| 0081 | Static musl packaging and a real-SSH acceptance loop gate TUI releases | Superseded by ADR-0221 | 2026-08-24 |
| 0082 | Viewer focus is frontend state; document kinds are answer fields, not modes | Accepted | 2026-08-25 |
| 0083 | F4 editor resolution uses platform fallbacks | Accepted | 2026-08-25 |
| 0084 | Global undo is one durable operation slot | Accepted; amended by ADR-0186 | 2026-08-30 |
| 0085 | Network state is command-written and query-read | Accepted | 2026-08-30 |
| 0086 | Continuous network discovery is workspace-owned | Accepted | 2026-08-31 |
| 0087 | Held movement keys coalesce instead of shedding | Accepted | 2026-08-31 |
| 0088 | Bounded list-window query reconciles enumeration epoch | Accepted | 2026-08-31 |
| 0089 | Composite LAN discovery bounds Publication Services probes | Accepted | 2026-08-31 |
| 0090 | SMB assistance hands validated URLs to the OS opener | Accepted | 2026-08-31 |
| 0091 | Reconnect saved SFTP locations before remote session restore | Superseded by ADR-0115 | 2026-08-31 |
| 0092 | SMB Open waits for a Location; Linux desktop GTK, CLI inherits mount argv | Accepted | 2026-09-01 |
| 0093 | Listing slowness is state, not failure | Accepted | 2026-09-04 |
| 0094 | Network opens skip synchronous metadata preflight | Accepted | 2026-09-04 |
| 0095 | OS-assisted SMB lifecycle uses exact share identity | Accepted | 2026-09-05 |
| 0096 | Desktop file tools keep enrichment off listing | Accepted | 2026-09-05 |
| 0097 | Properties delegates to the operating system, with Helm's dialog as the fallback | Accepted | 2026-09-06 |
| 0098 | Cache name-derived themed icons off listing | Accepted | 2026-09-06 |
| 0099 | Workspace refresh amends the identity palette and icon rules | Accepted | 2026-09-07 |
| 0100 | Pane redesign densifies the row grid and splits chrome icons from listing icons | Accepted | 2026-09-07 |
| 0101 | The toolbar is one global strip that resolves its pane at activation | Accepted | 2026-09-08 |
| 0102 | Chrome never reads larger than the listing it describes | Accepted | 2026-09-08 |
| 0103 | Help groups registry metadata for reading, and never re-files it in core | Accepted | 2026-09-08 |
| 0104 | A dialog handoff is owned by the shell, not by either dialog | Accepted | 2026-09-08 |
| 0105 | Transfer observation is engine-owned, Active stays ahead of History | Accepted | 2026-09-09 |
| 0106 | Core owns the whole-selection contract | Accepted; amended by ADR-0173 | 2026-09-10 |
| 0107 | Core reconciles operation intent against verified identities | Accepted | 2026-09-10 |
| 0108 | Pane item activation is one shared `file.activate` command | Accepted | 2026-09-10 |
| 0109 | Single rename is one captured inline edit intent | Accepted | 2026-09-11 |
| 0110 | A pointer target crosses to core as a captured scope core re-validates | Accepted | 2026-09-12 |
| 0111 | Pointer and OS-drag behaviour is proven with real X input | Accepted | 2026-09-12 |
| 0112 | Pane identity is a typed route; session.toml version 2 persists it | Accepted | 2026-09-13 |
| 0113 | Saved connection identity is a stable record ID, not its nickname or endpoint | Accepted | 2026-09-14 |
| 0114 | Core owns a bounded, cancellable connection-attempt lifecycle | Accepted | 2026-09-14 |
| 0115 | Reconnect before live remote listing, not before tab restore | Accepted | 2026-09-19 |
| 0116 | Atomic publish without a per-file data sync | Accepted | 2026-09-26 |
| 0117 | Find dismissal and tab overlay exit are separate | Accepted | 2026-09-30 |
| 0118 | Core owns reusable Find criteria and result identity | Accepted | 2026-09-30 |
| 0119 | Favorites use stable typed identity and serialized v2 transactions | Accepted | 2026-10-07 |
| 0120 | Core owns bounded folder navigation and captured intents | Accepted | 2026-10-07 |
| 0121 | The terminal workspace is a cell composition of the shared core | Accepted | 2026-10-11 |
| 0122 | Parked answers require durable identity and positive retry proof | Accepted | 2026-10-16 |
| 0123 | Core owns confirmed transfer intents | Accepted; amended by ADR-0124, ADR-0141 | 2026-10-16 |
| 0124 | Favorite destinations confirm recorded sources | Accepted | 2026-10-28 |
| 0125 | Key bindings carry validated favorite arguments | Accepted | 2026-10-30 |
| 0126 | The favorites store writes the lowest schema version its contents need | Accepted | 2026-11-01 |
| 0127 | Place activations are captured, two-phase and undoable | Accepted | 2026-11-01 |
| 0128 | Alias text resolves to guarded typed destinations in core | Accepted | 2026-11-02 |
| 0129 | The core view emits the parent entry as a flagged row | Accepted | 2026-11-03 |
| 0130 | Learned folders live in a separate, core-owned, decayed store with privacy guardrails | Accepted | 2026-11-04 |
| 0131 | A learned feature's default is bound to a pre-registered measurement gate | Accepted | 2026-11-04 |
| 0132 | Dynamic favorites are explicit templates | Accepted | 2026-11-07 |
| 0133 | Dynamic targets resolve only on open or explicit preview | Accepted | 2026-11-07 |
| 0134 | Dynamic favorites raise the store to v4 | Accepted | 2026-11-07 |
| 0135 | Project-local places are confined navigation data | Accepted | 2026-11-08 |
| 0136 | Favorite imports accept bounded navigation data | Accepted | 2026-11-16 |
| 0137 | Portable favorites use a separate public schema | Accepted | 2026-11-16 |
| 0138 | Favorite observations live in a machine-local sidecar | Accepted | 2026-11-15 |
| 0139 | Favorite identity is an explicit, confined relocation hint | Accepted | 2026-11-15 |
| 0140 | A watch rescan reconciles the listing in place and keeps surviving ids | Accepted | 2026-11-17 |
| 0141 | Accepted transfers commit a compact intent before acknowledgement | Accepted | 2026-11-17 |
| 0142 | Measure transfer jobs and separate skipped work | Accepted | 2026-11-18 |
| 0143 | Manual refresh keeps cache under a fresh source | Accepted | 2026-11-18 |
| 0144 | Desktop initial reads wait for a complete sorted snapshot | Accepted | 2026-11-18 |
| 0145 | List input feedback is bounded and core-authoritative | Accepted | 2026-11-19 |
| 0146 | Materialize bounded session intent at write time | Accepted | 2026-11-19 |
| 0147 | Observe operation arrivals off the listing path | Accepted | 2026-11-19 |
| 0148 | SFTP signs in with one chosen method: password, key file or agent | Accepted | 2026-11-20 |
| 0149 | Listing rows mark computed directory sizes | Accepted | 2026-11-20 |
| 0150 | Windows local Undo uses NTFS file identity | Accepted | 2026-11-20 |
| 0151 | Route Windows UNC file imports through native shares | Accepted | 2026-11-30 |
| 0152 | Isolate bounded PDF page rendering | Accepted | 2026-11-30 |
| 0153 | Directory synchronization requires a reviewed execution plan | Accepted | 2026-11-30 |
| 0154 | Shift+F4 optionally launches the external editor after clean local create | Accepted | 2026-12-01 |
| 0155 | Ephemeral archive inspection in Find with on-demand mount | Accepted | 2026-12-01 |
| 0156 | Retained workspace space-usage scan behind an optional core handle | Amended by ADR-0212 | 2026-12-02 |
| 0157 | Capability-gated attribute mutation and atomic streaming split/combine | Accepted | 2026-12-02 |
| [0158](0158-match-pane-chrome-to-the-listing-source.md) | Match pane chrome to the listing source before publishing | Accepted | 2026-12-02 |
| [0159](0159-multi-rename-reads-image-metadata-lazily-from-a-bounded-header.md) | Multi-rename reads image metadata lazily from a bounded header | Accepted | 2026-12-02 |
| [0160](0160-let-windows-request-consent-for-recycling.md) | Let Windows request consent for recycling | Accepted | 2026-12-02 |
| 0161 | Own command runs in the workspace | Accepted | 2026-12-03 |
| [0162](0162-run-optional-git-scans-in-the-workspace.md) | Run optional Git scans in the workspace | Accepted | 2026-12-03 |
| [0163](0163-read-windows-directories-with-bulk-by-handle-queries.md) | Read Windows directories with bulk by-handle queries | Accepted | 2026-12-03 |
| [0164](0164-managed-folders-use-an-open-location-bound-lease.md) | Managed folders use an open, location-bound lease | Accepted | 2026-12-03 |
| [0165](0165-tool-profiles-are-data-only-environment-maps.md) | Tool profiles are data-only environment maps | Accepted | 2026-12-03 |
| [0166](0166-use-os-name-indexers-as-an-optional-find-source.md) | Use OS name indexers as an optional Find source; Helm keeps no index of its own | Accepted | 2026-12-03 |
| [0167](0167-run-svn-through-the-installed-client-with-an-explicit-server-check.md) | Run SVN through the installed client with an explicit server check | Accepted | 2026-12-04 |
| [0168](0168-cleanup-plans-fail-closed-and-probe-git-as-untrusted.md) | Cleanup plans fail closed and probe Git as untrusted | Accepted | 2026-12-04 |
| [0169](0169-git-markers-ride-listing-windows-as-optional-late-data.md) | Git markers ride listing windows as optional, late data | Accepted | 2026-12-04 |
| [0170](0170-move-managed-folders-through-recoverable-quarantine.md) | Move managed folders through recoverable quarantine | Accepted | 2026-12-04 |
| [0171](0171-find-git-ignore-and-line-jump.md) | Delegate Find ignore rules to installed Git and resolve hit jumps in core | Accepted | 2026-12-05 |
| [0172](0172-folder-tree-one-store-many-views-no-watchers.md) | Folder tree: one workspace store with light views, refreshed without OS watchers | Accepted | 2026-12-05 |
| [0173](0173-context-menus-target-a-row-without-changing-marks.md) | Context menus target a row without changing marks | Accepted | 2026-12-05 |
| [0174](0174-review-managed-folders-through-shared-operations.md) | Review managed folders through shared operations | Accepted | 2026-12-05 |
| [0175](0175-file-colours-semantic-slots-and-core-window-decoration.md) | File colours: semantic slots, evaluated by core at window decoration | Accepted | 2026-12-06 |
| [0176](0176-verify-transfers-before-publishing.md) | Verify transfers before publishing the destination | Accepted | 2026-12-05 |
| [0177](0177-history-keeps-failed-items-and-retries-them-as-linked-jobs.md) | History keeps failed items and retries them as linked jobs, filtered in core | Accepted | 2026-12-06 |
| [0178](0178-persist-terminal-outcomes-in-per-job-sidecars.md) | Persist terminal execution summaries in format 13 and per-file outcomes in per-job sidecars | Accepted | 2026-12-06 |
| [0179](0179-cargo-nextest-as-optional-test-runner.md) | cargo-nextest as an optional test runner beside cargo test | Accepted | 2026-12-06 |
| [0180](0180-schedule-managed-folder-checks-via-os-schedulers.md) | Schedule managed folder checks via user OS schedulers | Accepted | 2026-12-07 |
| [0181](0181-trash-browsing-session-route-platform-inventory.md) | Trash browsing is a session-scoped pane route over a platform inventory port | Accepted | 2026-12-07 |
| [0182](0182-unify-managed-roots-shell-hooks-and-undoable-intake.md) | Unify managed roots with by-kind buckets, reversible shell hooks, and undoable intake | Accepted | 2026-12-07 |
| [0183](0183-supervise-managed-exec-and-confine-project-rules.md) | Supervise `managed exec` runs and confine protection-only `.helm/managed.toml` rules | Accepted | 2026-12-07 |
| [0184](0184-recent-folders-persist-in-a-separate-merged-store.md) | Recent folders persist in a separate, cross-process merged store; loose matches always rank below direct ones | Accepted | 2026-12-08 |
| [0185](0185-wire-agents-through-the-user-environment.md) | Wire agents and outside terminals through the user environment, reversibly | Accepted | 2026-12-08 |
| [0186](0186-undo-is-a-bounded-lifo-stack-with-provable-redo.md) | Undo is a bounded LIFO stack with provable redo | Accepted | 2026-12-09 |
| [0187](0187-unpack-and-archive-test-are-engine-jobs-with-strict-containment.md) | Unpack and archive test are engine jobs with strict containment | Accepted | 2026-12-10 |
| [0188](0188-reuse-archive-codecs-and-own-bounded-iso-reads.md) | Reuse archive codecs and own bounded ISO reads | Accepted | 2026-12-10 |
| [0189](0189-publish-local-svn-status-in-pane-windows.md) | Publish local SVN status in pane windows | Accepted | 2026-12-10 |
| [0190](0190-bound-xz-decoder-memory.md) | Bound XZ decoder memory | Accepted | 2026-12-10 |
| [0191](0191-tracked-remote-and-archive-edit-sessions.md) | Track remote and archive edits as private sessions | Accepted | 2026-12-11 |
| [0192](0192-queue-link-creation-and-guard-undo-by-node-identity.md) | Queue link creation and guard Undo by node identity | Accepted | 2026-12-12 |
| [0193](0193-elevated-retry-uses-a-one-shot-digest-bound-helper.md) | Elevated retry uses a one-shot, digest-bound helper | Accepted | 2026-12-12 |
| [0194](0194-isolate-ftp-and-webdav-transports.md) | Keep FTP and WebDAV behind the synchronous VFS | Accepted | 2026-12-12 |
| [0195](0195-shared-exclusive-local-mutation-lock.md) | Shared/exclusive local mutation lock for parallel leaf operations | Accepted | 2026-12-13 |
| [0196](0196-opt-in-ntfs-mft-volume-scanner.md) | Opt-in elevated NTFS MFT/USN fast volume scanner | Accepted | 2026-12-13 |
| [0197](0197-performance-settings-and-opt-in-fast-write-mode.md) | Performance settings section and opt-in fast write mode | Accepted | 2026-12-13 |
| [0198](0198-mimalloc-global-allocator-for-shipping-apps.md) | Use `mimalloc` as the global allocator in shipping Helm apps | Accepted | 2026-12-13 |
| [0199](0199-external-vcs-quick-actions-via-shared-process-runner.md) | Launch external VCS quick actions through a shared shell-free process runner | Accepted | 2026-12-14 |
| [0200](0200-user-owned-commands-and-pinned-toolbar-actions.md) | User-owned commands (`commands.toml`) and pinned toolbar actions | Accepted | 2026-12-14 |
| [0201](0201-read-git-file-versions-into-capped-temp-files-for-the-diff-session.md) | Read Git file versions into capped temporary files and compare them with the existing diff session | Accepted | 2026-12-15 |
| [0202](0202-window-local-dev-syntax-and-bounded-formatted-previews.md) | Window-local developer syntax highlighting and core-advertised bounded formatted previews | Accepted | 2026-12-15 |
| [0203](0203-read-git-revisions-via-git-cli-and-batch-cat-file.md) | Read Git revisions via `git ls-tree` and a long-lived `git cat-file --batch` | Accepted | 2026-12-15 |
| [0204](0204-whole-file-git-staging-and-sibling-worktrees-via-git-cli.md) | Whole-file Git staging and sibling worktrees via the Git CLI | Accepted | 2026-12-16 |
| [0205](0205-protect-developer-storage-in-place.md) | Protect developer storage in place | Accepted | 2026-12-16 |
| [0206](0206-separate-tool-monitoring-from-output-and-cleanup.md) | Separate tool monitoring from output routing and cleanup | Accepted | 2026-12-17 |
| [0207](0207-bounded-local-embedded-file-icons-and-noassoc-fallback.md) | Bounded local embedded file icons and Windows no-association fallback | Accepted | 2026-12-17 |
| [0208](0208-recover-incomplete-auto-name-searches.md) | Recover incomplete Auto name searches with a folder scan | Accepted | 2026-12-17 |
| [0209](0209-default-find-to-auto.md) | Default Find to Auto for eligible name searches | Accepted | 2026-12-17 |
| [0210](0210-filter-sync-results-before-windowing.md) | Filter sync observations before windowing and keep approval independent | Accepted | 2026-12-18 |
| [0211](0211-lazy-visible-window-enrichment-for-thumbnails-and-column-sets.md) | Lazy visible-window enrichment for thumbnails and column sets | Accepted | 2026-12-18 |
| [0212](0212-retain-one-space-usage-scan-per-pane.md) | Retain one space usage scan per pane | Accepted | 2026-12-19 |
| [0213](0213-selectable-icon-sets-and-geometry-only-imports.md) | Keep icon artwork separate from file data and import only geometry | Accepted | 2026-12-19 |
| [0214](0214-compact-children-delete-trash-journal-v19.md) | Compact `DeleteChildren` and `TrashChildren` requests in journal format 19 | Accepted | 2026-12-20 |
| [0215](0215-write-small-windows-files-locked-in-place.md) | Write small Windows files locked in place, and check undo through open files | Accepted | 2026-12-23 |
| [0216](0216-replace-merge-and-undo-in-groups.md) | Replace, merge and undo files in groups, and learn worker counts while running | Accepted | 2026-12-24 |
| [0217](0217-search-local-folders-natively-and-announce-hits.md) | Search local folders with native reads, and announce hits instead of being asked | Accepted | 2026-12-24 |
| [0218](0218-prove-large-copies-by-identity.md) | Prove large copies by their identity, without reading them | Accepted | 2026-12-26 |
| [0219](0219-never-download-cloud-files-unasked.md) | Never download online-only cloud files unasked | Accepted | 2026-12-26 |
| [0220](0220-windows-file-icons-by-default.md) | Start new Windows profiles with the system's file icons | Accepted | 2026-12-26 |
| [0221](0221-no-static-linux-tui-download.md) | No separate static Linux download of helm-tui | Accepted | 2026-12-27 |
| [0222](0222-sftp-sends-ahead-and-keeps-unconfirmed-bytes.md) | SFTP sends ahead and keeps what is not confirmed yet | Accepted | 2026-12-28 |
| [0223](0223-new-name-takes-over-stored-data-once.md) | The new product name takes over stored data once | Accepted | 2026-12-29 |
| [0224](0224-undo-identity-belongs-to-one-drive.md) | Undo identity belongs to one drive | Accepted | 2026-12-29 |
| [0225](0225-core-lays-out-the-favorites-list.md) | Core lays out the favorites list, and its groups fold only by hand | Accepted | 2026-12-30 |
| [0226](0226-clipboard-privacy-clears-only-what-was-asked.md) | Automatic clipboard clearing touches only Quickthorn's own copies | Accepted | 2026-12-31 |
| [0227](0227-core-resolves-accent-colors-and-soft-is-a-second-axis.md) | Core resolves accent colors, and Soft is a second axis of every theme | Accepted | 2026-12-31 |
| [0228](0228-quickthorn-says-when-a-newer-version-exists.md) | Quickthorn says when a newer version exists, and never installs it | Accepted | 2026-12-31 |
| [0229](0229-style-selects-a-workspace-family.md) | Style selects a family of workspaces | Accepted | 2027-01-01 |
| [0230](0230-copy-two-folders-at-a-time-and-learn-the-thread-count.md) | Copy two folders at a time, and learn the thread count | Accepted | 2027-01-01 |
| [0231](0231-copy-only-the-data-of-files-with-gaps.md) | Copy only the data of files with gaps | Accepted | 2027-01-02 |
| [0232](0232-read-large-files-straight-into-their-copy.md) | Read large files straight into their copy | Accepted | 2027-01-02 |
| [0233](0233-ask-before-deleting-read-only-items.md) | Ask before deleting read-only items; network shares have no trash | Accepted | 2027-01-02 |
