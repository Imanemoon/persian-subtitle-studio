# Bundled Persian Fonts

All bundled font files are redistributed under the **SIL Open Font License 1.1**
(OFL-1.1). Upstream release archives were downloaded on 2026-12-22 and only the
listed static TTF files were copied; license/author notices are in `LICENSES/`.

| Family | Persian label | Version / source | Files |
| --- | --- | --- | --- |
| Vazirmatn | وزیرمتن | [v33.003](https://github.com/rastikerdar/vazirmatn/releases/tag/v33.003) | `Vazirmatn-Regular.ttf`, `Vazirmatn-Bold.ttf` |
| Estedad | استعداد | [v8.5](https://github.com/aminabedi68/Estedad/releases/tag/8.5) | `Estedad-Regular.ttf`, `Estedad-Bold.ttf` |
| Sahel | ساحل | [v3.4.0](https://github.com/rastikerdar/sahel-font/releases/tag/v3.4.0) | `Sahel.ttf`, `Sahel-Bold.ttf` |

Bundled SHA-256 checksums:

| File | SHA-256 |
| --- | --- |
| `Vazirmatn-Regular.ttf` | `b69fd4c680b8f3f225feabcc655a2c585d97627b8f5f5c0f9985e894069f3a56` |
| `Vazirmatn-Bold.ttf` | `f635fdbea28f265de395ba83b4b1570dcf2f58d13c65469e61903b1c2d2ae723` |
| `Estedad-Regular.ttf` | `812996efdeff8fd68bb854fbb3db218886661fbfd50ed38a06d50bd14c1f3c7f` |
| `Estedad-Bold.ttf` | `7fa317abae24c82aef5a5816bba4be8b86b344bd740c600276bcb738e416dd76` |
| `Sahel.ttf` | `5de2fe8cd1995f10fb5a570b66e3ff40183f16bc8c692519b61e8c0281679675` |
| `Sahel-Bold.ttf` | `d714fa224c92bc51d0e477337ef69e8818c2eff8f41e6698de35639e3857ae7b` |

## Per-user Windows installation

- Installed only for the current user under `%LOCALAPPDATA%\Microsoft\Windows\Fonts`
  and registered at `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Fonts`.
- No administrator rights or system-wide changes are used.
- Ownership is tracked in `%ProgramData%\SubSync Studio\config\installed-fonts.json`.
- Existing user/system font families are never overwritten or claimed.
- `persian-subtitle-studio.exe --uninstall-fonts` removes only unchanged,
  application-owned files; the NSIS pre-uninstall hook invokes it.
- The same TTF files are served locally from the frontend bundle (`/fonts/`) for
  the appearance selector, live preview and JASSUB rendering, with no online
  font lookup at runtime.
