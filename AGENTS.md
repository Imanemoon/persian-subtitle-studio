# SubSync Studio — AGENTS.md

Windows-only Tauri 2 desktop app: Persian subtitle scan, extraction, download, sync, editing and hardsub.
Source code is authoritative; the README lags behind. Local Skills carry deeper detail — use `rust-tauri-engineering` for Rust/Tauri mechanics and `subtitle-pipeline` for the subtitle domain; do not restate them here.

## 1. Stack & Architecture

- **Backend** (`src-tauri/`, Rust 2021, crate `persian-subtitle-studio`, lib `subsync_studio_lib`): Tauri 2 + plugins (dialog, notification); deps: serde, walkdir, regex, chrono, keyring (windows-native → Windows Credential Manager), ureq (TLS), zip, sha2. Release profile: `lto`, `panic="abort"`, `opt-level="s"`, `strip`.
- **Frontend** (`frontend/`): React 19, TypeScript, Vite, Tailwind v4, vazirmatn, lucide-react. No router — `App.tsx` switches pages (Home, SettingsPage, SetupPage, EditorPage) via state. Context providers: AppDataProvider → PipelineProvider → HardsubProvider → TaskFocusProvider.
- **Communication**: `frontend/src/lib/api.ts` is the single `invoke` wrapper (`api.*`). Backend pushes state via Tauri events named `domain:event` — `pipeline:state|item|decision|done`, `scan:progress|done`, `hardsub:state|done`, `library:replaced|entry`, `setup:progress` — emitted from `commands/*`, consumed in `hooks/*.tsx` via `listen`. Backend is the source of truth; UI only mirrors it.
- **Layering**: `commands/*` (thin Tauri layer, registered in `lib.rs` `invoke_handler`, ~60 commands) → domain modules (`pipeline/`, `subtitle/`, `sync/`, `subsource/`, `providers/`, `archive/`, `hardsub/`, `media/`, `scanner/`, `settings/`, `setup/`, `tools/`, `output_naming.rs`) → shared state in `state.rs`. Domain modules never import `commands/*`; all modules stay `pub` so `src-tauri/tests/` can drive them.
- **Pipeline**: 12 stages in `pipeline/types.rs` (`PipelineStage`): Validating → Scanning → EvaluatingExisting → Analyzing → Extracting → Downloading → PlanningArchives → ExtractingArchives → ProviderSearch → SelectingSyncInput → Syncing → Finalizing. User decisions pause the run via Mutex+Condvar (no polling); option ids are backend-owned (`<decision_id>-opt-N`).
- **Sync**: ffsubsync ladder in `sync/cli.rs`: FullReference → AudioOnly (`--vad webrtc`) → MultiSegmentAudio, bounded attempts, each attempt validated and recorded (quality offsets/markers in `sync/types.rs`).
- **State & admission**: `state.rs` `OpsRegistry` — scan ↔ batch ↔ single ops mutually rejected; `MAX_CONCURRENT_BATCH_TASKS = 3`; each reservation has a unique token + its own `Arc<AtomicBool>` cancel flag.
- **External tools**: 7-Zip and the SubSource CLI are bundled (`src-tauri/resources/tools/*.exe`, NSIS resources); ffmpeg/ffprobe/ffsubsync are downloaded at runtime by the setup assistant with SHA256 verification and stored in `%ProgramData%\SubSync Studio` (`persistent_data_root()` — survives uninstall; one-time legacy migration in `lib.rs`). Never relocate the data root.

## 2. Module Boundaries

- `pipeline/types.rs` payload structs are also the wire protocol; `frontend/src/types/` mirrors them by hand.
- Tauri commands live only in `commands/*`; every new command must be added to `invoke_handler` in `lib.rs` and to `api.ts`.
- Event payload structs and command signatures are contracts — renames break the frontend silently.
- `settings/` file formats and profiles are persisted (`%ProgramData%\SubSync Studio\config\settings.json`); changes need migration thinking.

## 3. Critical Invariants

- NEVER overwrite original video/subtitle files; no-overwrite policy, conflict files preserved.
- Atomic writes (temp path → rename); temp workspaces confined to their roots; cleanup on success, failure and cancel.
- Never fabricate progress, counts or success: stage progress comes only from real completed counts; exit code 0 from ffsubsync is not proof of sync — output validation decides.
- Preserve honest NeedsReview outcomes, bounded sync attempts, and all attempt records/diagnostics.
- Encoding detection order (UTF-8 / UTF-8 BOM / UTF-16 LE-BE / Windows-1256) and Persian detection thresholds must not be weakened without evidence + tests; never manually reverse Persian text; preserve RTL/bidi and multiline formatting.
- Archive extraction must prevent path traversal/escapes; downloaded files and archives are untrusted.
- API keys only via Credential Manager (`subsource/secrets.rs`, `providers/opensubtitles.rs`); no credentials in code/config.

## 4. High-Risk Areas

- `state.rs` — admission/conflict rules; changing `OpsRegistry` behavior needs a reason and tests.
- `pipeline/engine.rs` (2.7k lines) — snapshot `seq` ordering, guard handoff, worker cleanup RAII; `pipeline/mod.rs` documents the lifecycle contract.
- ffmpeg argument building (`hardsub/burn.rs`, `subtitle/mux.rs`, `media/ffprobe.rs`) is version-sensitive (e.g. `0:s:N` mapping broke on ffmpeg 8.x) — verify against the actual pinned binary, not memory.
- Child processes must be killed on cancel/drop — leaked ffmpeg holds GPU/CPU and locks files on Windows.
- Persian detection/scoring thresholds (`subtitle/scoring.rs`, `detection.rs`, `encoding.rs`) — empirically tuned; changes require test evidence.

## 5. Conventions

- Comments, log messages and user-facing strings are Persian; identifiers are English. Logs go through `logging::*` (file sink under the data root).
- Poison-safe locking everywhere: `lock().unwrap_or_else(PoisonError::into_inner)`; cleanup via RAII guards (e.g. `WorkerCleanup`), never scattered explicit calls.
- Domain code returns typed results; stringify to `Result<T, String>` only at the command boundary, logging actionable detail first.
- Focused unit tests live next to code (`#[cfg(test)] mod tests`, `engine_tests.rs`); `pipeline/e2e.rs` and `real_world.rs` are internal test modules; integration tests in `src-tauri/tests/` drive the command layer.
- Repo is LF (`.gitattributes`); `resources/tools/*.exe` must stay binary.

## 6. Verification Commands

Checked against `package.json`, `tauri.conf.json` and `.github/workflows/ci.yml` (CI = windows-latest, Node 22):

- `npm run build` (root) — **frontend only**: `tsc -b && vite build` in `frontend/`. Typecheck + build, no Rust.
- `npm run tauri build` (root) — **full release build**: runs `npm --prefix frontend run build` + cargo release build + NSIS bundle (see `docs/RELEASE.md` for signing).
- `npm run dev` / `npm run tauri dev` — Vite dev server / full Tauri dev (devUrl `http://localhost:5173`).
- Rust, from `src-tauri/`:
  - `cargo test --lib` — unit tests.
  - `cargo clippy --all-targets -- -D warnings` — CI fails on warnings.
  - `cargo fmt --all -- --check`
  - Integration tests need the fakes built first (exactly as CI):
    `rustc tests/fake_subsource.rs -o target/debug/fake_subsource.exe --edition 2021` and the same for `fake_7z.rs`, then `cargo test --test integration_subsource_cli` / `--test integration_subsource_download` / `--test integration_archive_extraction`. Other ignored integration tests need real external tools.
- After changes: relevant tests + clippy (Rust) + `npm run build` (frontend). Never report tests as passing unless they actually ran. Windows GNU toolchain (rustup GNU + winlibs MinGW) must be set up or these won't build.

## 7. Avoiding Unnecessary Refactoring

- Focused, minimal changes; do not rewrite working modules without demonstrated need; do not modify unrelated files.
- No breaking changes to command signatures, event payloads, or settings/profile formats without stating the breakage, consumers and migration first.
- Keep commands thin; reuse existing spawn/arg-building helpers; no new dependencies without necessity; preserve `pub` module visibility (integration tests depend on it).
- Existing defaults and thresholds stay unless justified with evidence; preserve backward compatibility including one-time migrations.
