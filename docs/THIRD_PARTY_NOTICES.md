# Third-Party Notices and Internal Preview Decision

This file documents the licensing decision for the real in-app subtitle preview
and the bundled Persian fonts. It supplements the project's own `LICENSE`.

## 1. Internal subtitle renderer / video playback decision

SubSync Studio uses **JASSUB 2.5.38** (`jassub` npm package, exact version pinned
in `frontend/package.json`) rendering ASS/SSA subtitles through WebAssembly +
WebGL/Canvas over the WebView2 HTML5 `<video>` element.

### Why JASSUB + HTML5 video (and not mpv/libmpv)

- JASSUB wraps **libass**, the same ASS/SSA layout/shaping engine used by
  desktop players, and renders the actual generated ASS content (font selection,
  RTL shaping, punctuation, colors, outline, shadow, alignment, margins).
- It is compatible with the existing Tauri WebView2 environment and can be lazy
  loaded in a separate Vite chunk, keeping the UI/pipeline responsive.
- We deliberately do **not** enable JASSUB multi-threading (no broad COOP/COEP
  weakening); JASSUB automatically falls back to single-thread mode. All worker
  and WASM assets are served locally from `/jassub/` via the application bundle.
- We did not add mpv/libmpv: it would introduce a large native playback engine,
  installer size/maintenance burden, and additional GPL/LGPL distribution
  obligations (mpv is GPL/LGPL-licensed depending on build options). JASSUB
  covers the required ASS/SSA preview with the existing HTML5/WebView2 stack.
- Local MP4/MKV/WebM files are exposed to the WebView only through a short-lived
  random token on the `subsyncmedia` custom protocol; no raw paths or broad
  filesystem scope are given to the frontend. Incompatible containers are
  stream-copied (`-c copy`) to an owned temporary MP4/WebM; unsupported codecs
  show a clear message and external-player fallback. No silent full transcoding
  or modification of original media occurs.

### JASSUB license and bundled components

The `jassub` npm package metadata declares the combined license expression:

`LGPL-2.1-or-later AND (FTL OR GPL-2.0-or-later) AND MIT AND MIT-Modern-Variant AND ISC AND NTP AND Zlib AND BSL-1.0`

The JavaScript wrapper is MIT-licensed (copyright JASSUB/JavascriptSubtitlesOctopus
contributors). Its bundled WASM build statically includes libass, HarfBuzz,
FreeType, FriBidi, Brotli, Expat and related components. Required notice texts
are shipped in:

- `frontend/public/licenses/jassub-LICENSE.txt` (MIT wrapper license)
- `frontend/public/licenses/jassub-THIRD-PARTY-NOTICES.txt` (full third-party
  license notices from the JASSUB project's `build/license_fullnotice`)

Upstream project/source locations for license compliance and source availability:

- JASSUB: https://github.com/ThaUnknown/jassub (v2.5.38)
- libass (ISC): https://github.com/libass/libass
- HarfBuzz (MIT-Modern-Variant): https://github.com/harfbuzz/harfbuzz
- FreeType (FTL): https://freetype.org/
- FriBidi (LGPL-2.1-or-later): https://github.com/fribidi/fribidi
- Brotli (MIT), Expat (MIT), zlib, BSL-1.0 notices are included in the
  third-party notices file above.

No online font lookup/download is enabled: JASSUB is configured with
`queryFonts: false`, and local fonts are supplied only from the bundled font
files or Windows-installed font files exposed under token-scoped local URLs.

## 2. Bundled Persian fonts (SIL Open Font License 1.1)

Exact versions, upstream release URLs, SHA-verified source files and license
notices are recorded in `src-tauri/resources/fonts/FONT_SOURCES.md` and
`frontend/public/fonts/FONT_SOURCES.md` (with `LICENSES/` directories):

- **Vazirmatn v33.003** — https://github.com/rastikerdar/vazirmatn — OFL-1.1
- **Estedad v8.5** — https://github.com/aminabedi68/Estedad — OFL-1.1
- **Sahel v3.4.0** — https://github.com/rastikerdar/sahel-font — OFL-1.1

The same TTF files are used for the in-app selector/preview, ASS output, and
current-user Windows installation. No commercial or unlicensed fonts are
bundled.

## 3. Existing third-party components

The existing bundled tools and their notices (7-Zip, SubSource CLI, FFmpeg
downloaded at runtime, Tesseract data) remain governed by their existing
licenses and documentation in `src-tauri/resources/tools/` and project docs.
