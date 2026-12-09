# Tesseract runtime provenance

This directory contains the offline OCR runtime used only for HardSub detection.
It is bundled so detection works without Python, PATH setup, a network
connection, or a separate installer.

## Engine

- Binary: `tesseract.exe` (Windows x64, statically linked MSVC runtime)
- Version: **Tesseract 5.5.3** (`tesseract 5.5.3`, Leptonica 1.87.0)
- Build source: <https://github.com/mikhailgarber/tesseract-portable/releases/tag/v5.5.3_5>
  asset `tesseract-5.5.3_5-x64-windows-static.tar.gz`
- Archive SHA-256: `be50ebf6b9cb5c58b440e3531fd4b5ca4ff476cf9505305b776ed6691fc9e3c1`
- `tesseract.exe` SHA-256: `5f26f0ce42679b2baebdf636c27353457590b799a96eed79f5a7859862a6aa76`
- Upstream engine: <https://github.com/tesseract-ocr/tesseract>
- Engine license: Apache License 2.0 (`LICENSES/tesseract.txt`)
- The archive is an unofficial statically linked build of the official engine.
  It was selected because it has no DLL/VC++ runtime dependency and is small
  enough to ship in the installer. `BUILDINFO.json` and `LICENSES/` are kept
  unmodified from the release archive.

## Language models

Both models are the official fast integer models from
<https://github.com/tesseract-ocr/tessdata_fast> (commit
`87416418657359cb625c412a48b6e1d6d41c29bd`, Apache-2.0):

| File | SHA-256 | Purpose |
| --- | --- | --- |
| `tessdata/fas.traineddata` | `db1c0a91208aff00d3cf1ed2c1d23f76419afd5f024688b4f71adc3f2ce4a505` | Persian recognition |
| `tessdata/eng.traineddata` | `7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2` | Latin/English context so non-Persian subtitles are not forced into Persian |

Model license: Apache License 2.0 (`tessdata/LICENSE`).

## Why `fas` + `eng`

The detector requires a high ratio of Persian letters and at least two Persian
words. Loading `eng` as well prevents English/Latin-only subtitle lines from
being decoded as Persian gibberish. No cloud service or API key is involved.
