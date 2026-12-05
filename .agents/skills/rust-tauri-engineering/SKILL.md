---
name: rust-tauri-engineering
description: Use when implementing, debugging, reviewing or refactoring Rust backend code, Tauri 2 commands, process management, concurrency, filesystem operations, error handling or Rust-to-frontend communication in SubSync Studio.
---

# Rust / Tauri Engineering — SubSync Studio

Conventions for `src-tauri` (Tauri 2, Windows-first, GNU toolchain). The backend is
the wire protocol for the frontend: command signatures, event payloads and state
rules are contracts, not implementation details.

## Before any change

- Inspect existing Rust modules and call chains before changes. The layering is:
  `commands/*` (thin Tauri layer) → domain modules (`pipeline/`, `hardsub/`,
  `subtitle/`, `archive/`, `subsource/`, `media/`, `sync/`, `scanner/`,
  `output_naming.rs`) → shared state in `state.rs`.
- Follow existing architecture and module boundaries. Domain modules must not
  import from `commands/`. `lib.rs` keeps modules `pub` so integration tests under
  `src-tauri/tests/` can drive the command layer with a mock runtime — preserve that.
- Before touching anything concurrent, read `state.rs` first. `OpsRegistry` owns all
  admission rules (scan ↔ batch ↔ single ops are mutually rejected; batch slots are
  capped by `MAX_CONCURRENT_BATCH_TASKS`) and changing behavior there needs a reason.

## Tauri command contracts

- Preserve Tauri command contracts and frontend compatibility. Command names,
  argument order, event payload structs (e.g. `PipelineEvent`) and return types
  (`Result<T, String>`) are the wire protocol. Renames or payload field changes
  break the frontend silently — treat them as breaking changes (see below).
- Keep commands thin: resolve `State<'_, AppState>`, delegate to a domain function,
  map errors, emit events via `AppHandle`. No business logic in `commands/*` —
  logic that lives there cannot be tested without a Tauri runtime.

## Process management, cancellation, cleanup

- External processes (ffmpeg/ffprobe/archivers) are spawned in
  `archive/tool.rs`, `hardsub/burn.rs`, `hardsub/encoder.rs`, `media/ffprobe.rs`,
  `pipeline/e2e.rs`. Reuse their spawn/arg-building helpers instead of writing
  new ones; each build of ffmpeg has arg quirks (e.g. `0:s:N` mapping broke in
  ffmpeg 8.x), so verify against the pinned tool, not memory.
- Cancellation is cooperative: operations get a `cancel: Arc<AtomicBool>` plus a
  unique reservation token from `state.rs`. Check the flag at meaningful chunk
  boundaries; a newer reservation's token must never free an older one's slot.
- Cleanup must survive poisoned locks and early returns. Use the poison-safe
  `lock_registry` pattern (`PoisonError::into_inner`) — cleanup and `Drop` must
  never panic because a mutex got poisoned. Prefer guard-based cleanup over
  explicit calls scattered through success paths.
- Kill child processes on cancel paths and on dropped futures; a leaked ffmpeg
  keeps the GPU/CPU busy and the file locked on Windows.

## Filesystem operations

- Preserve atomic operations and workspace confinement. Writes go to a temp path
  then rename; sidecar/template outputs stay inside the designated run directories.
  Never write outside the paths handed to the operation (data root is
  `%ProgramData%\SubSync Studio` per `persistent_data_root()` — it must survive
  uninstall, so never relocate it or write app data to Roaming/Local again).
- Path inputs from the frontend are untrusted: validate/normalize before use,
  keep extension-preserving behavior for sidecars (template boundary is the
  sidecar base, extension preserved).

## Error handling

- Use explicit errors and handle all failure paths. Commands surface
  `Result<T, String>`; domain code should return typed results where callers need
  to distinguish causes, and only stringify at the command boundary. Log the
  actionable detail (with `logging::*`) before collapsing an error to a string —
  the frontend string is for the user, the log is for diagnosis.
- Every `Err` path must leave state consistent: reservation freed, temp files
  removed, child process dead, cancel flag cleared. Failure paths are part of the
  contract, not an afterthought.

## Performance

- Avoid unnecessary cloning, blocking operations and redundant allocations.
  Pass structs by reference where callers don't need ownership (e.g. `EngineConfig`
  is `Clone` but `process_item` takes `&…`). Don't block async runtimes with
  std-sync calls or long CPU loops; spawn blocking work or chunk it with cancel
  checks. Don't allocate per-iteration strings/Vecs inside hot loops (per-item
  subtitle processing, per-event formatting).

## Testing and verification

- Keep core business logic testable: pure functions in domain modules, injected
  paths/tools, no `AppHandle` in domain signatures. Focused unit tests live next
  to the code (e.g. `pipeline/engine_tests.rs`, `commands/tests.rs`); integration
  tests drive the command layer via mock runtime.
- Add or update focused Rust tests for any changed behavior — including failure
  paths (cancel mid-run, poisoned lock, missing tool), not just happy paths.
- Verify before finishing: `cargo test` and `cargo clippy --all-targets` when
  relevant. The GNU toolchain (rustup GNU + winlibs MinGW + manifest `RUSTFLAGS`)
  must be set up or these will not build; check `rust-toolchain` manifest config
  rather than reinstalling blindly.
- Never report tests as successful unless they were actually executed.

## Breaking changes

- Never introduce breaking changes without explaining them. If a change alters a
  command signature, event payload, settings/profile file format, or the
  conflict rules in `OpsRegistry`, state the breakage, who consumes it, and the
  migration (including one-time migrations like `migrate_legacy_data`) in the
  response before implementing.
