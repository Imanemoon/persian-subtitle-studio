# JASSUB runtime assets

Copied unmodified from `jassub@2.5.38` (`node_modules/jassub/dist/wasm/`):

- `jassub-worker-modern.js` + `jassub-worker-modern.wasm` (SIMD modern build)
- `jassub-worker.js` + `jassub-worker.wasm` (non-SIMD fallback)

They are served locally from `/jassub/` so JASSUB can dynamically import the
Emscripten worker/WASM without bundler-hashed filenames breaking sibling `.wasm`
resolution and without any network access. License notices are in
`../licenses/jassub-LICENSE.txt` and `../licenses/jassub-THIRD-PARTY-NOTICES.txt`.
JASSUB runs in single-thread mode unless cross-origin isolation is available;
SubSync Studio does not weaken COOP/COEP/CSP to enable threading.
