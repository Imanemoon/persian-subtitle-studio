# Phase 3B: Offline Image-Subtitle OCR Gate

**Decision: BLOCKED.** No embedded image-subtitle format is enabled. The installed tools can identify and decode several bitmap subtitle codecs, but the available experiments did not establish a safe production path that extracts each event, yields independently verified bitmap/timestamp data, and creates trustworthy SRT cue ends. PGS remains explicitly unavailable; VobSub and DVB also remain unsupported.

## What the repository currently guarantees

- FFprobe records each subtitle stream's global index, codec, language/title tags, and default/forced dispositions. Codec classification recognizes PGS, DVD/VobSub, DVB, and XSub as image subtitles; recognition is not support.
- Image-only Persian tracks are classified as `ImageSubtitleFound`. They are not placed in the text-track extraction plan. The user-facing status and skip reason now state that automatic conversion is unavailable.
- The existing embedded-track extraction command accepts text streams only. No image track is routed through FFmpeg's text-to-SRT conversion.
- HardSub OCR remains separate and unchanged. Its Tesseract adapter verifies the bundled `fas`/`eng` models and their hashes, then applies HardSub-specific candidate and confidence rules. It does not expose a full sequence of timed subtitle cues or an image-subtitle quality policy.
- No new synchronization, output placement, or replacement path was added. Existing no-overwrite and validation safeguards remain the only placement path.

## Format assessment

| Format | Evidence obtained | Decision and exact gap |
|---|---|---|
| **PGS** | The Phase 3A synthetic work verified simple bitmap decoding and tested stream selection. It did not establish cue-end semantics: extracted SUP loses Matroska `BlockDuration`, FFmpeg's tested API exposed no usable subtitle end, and no second independent renderer validated presentation ends. | **Unavailable.** Do not use `BlockDuration`, packet duration, or video duration as a cue end. The Phase 3A timing gate remains open. |
| **VobSub / DVD subtitles** | The installed FFmpeg 8.0 build reports a `dvdsub` decoder/encoder. A capability-only probe converted the Phase 3A PGS synthetic stream to DVD-subtitle Matroska, then MKVToolNix extracted an `.idx`/`.sub` pair. The generated track had three packets at 1, 2, and 4 seconds; FFprobe reported each packet duration as `4294967295` in a 1/1000 time base. The input PGS events did not have verified ends, so this derived file is not a VobSub timing fixture and does not establish DVD SPU start/stop behavior. | **Unsupported.** No standards-validated VobSub fixture with known SPU display/stop controls was decoded and compared against an independent renderer. The derived experiment cannot validate palette, event-end, or extraction semantics. |
| **DVB subtitles** | The installed FFmpeg 8.0 build reports a `dvbsub` decoder/encoder. A capability-only conversion of the same PGS input emitted non-monotonic DTS warnings and out-of-range PTS values `1.000000, 4294968.295000, 4294968.295000, 4294969.295000, 4294969.295000, 4294971.295000` seconds, reflecting the unknown/unbounded source duration. This output is not a valid DVB page-composition test. | **Unsupported.** No conformant DVB transport-stream fixture was created or independently checked for page, region, CLUT/object composition, PTS, or timeout/end behavior. |
| **XSub** | It is classified as image-based, but no extraction, decoding, or timing experiment was performed. | **Unsupported and unevaluated.** |

Capability probes were run with the app's installed FFmpeg 8.0 essentials build, MKVToolNix `mkvextract` 103.0, and Tesseract 5.5.3 with local Persian and English models. Decoder presence, successful stream copying, and acceptance by a muxer are not format-validation evidence. MKVToolNix is installed on this development machine but is not an application-managed decoder dependency.

The temporary experiments used only synthetic PGS fixtures from the Phase 3A evidence workspace. The PGS-to-VobSub/DVB conversions were exploratory negative checks, not standards-conformant acceptance fixtures. No real media, online OCR, or external subtitle service was used. No fixture or generated media was added to the repository.

## Required evidence before enabling a format

1. **VobSub:** generate an isolated, standards-conformant IDX/SUB fixture with known SPU start and stop display controls, multiple events, replacement/clear behavior, and a final event. Independently validate the extracted pair, composed bitmap pixels, palette, event order, and exact start/end times with a second implementation. Reject malformed or ambiguous controls.
2. **DVB:** generate a conformant synthetic transport stream with known service/page identifiers, page/region/CLUT/object state, PTS, timeout, clear/replacement, and a final event. Compare incremental extraction, bitmap composition, and event start/end behavior against an independent DVB subtitle implementation.
3. **PGS:** resolve the separate Phase 3A timing/conformance blocker. Do not treat either VobSub or DVB behavior as a substitute for PGS timing evidence.
4. For any candidate format, add deterministic synthetic tests for stream selection, malformed events, timestamp ambiguity/order, duplicate-image OCR reuse, cancellation, bounded resources, and no-overwrite placement. Evaluate track-level OCR confidence on labelled Persian, mixed Persian/English, RTL, and multiline fixtures before accepting results.

Until those checks pass, Local only, Recommended, and Complete must all leave embedded image tracks unavailable and continue their existing behavior. They must not treat a failed or unsupported image track as a usable local sync input. No HardSub policy, worker limit, provider behavior, or preset semantics changed in this gate.

## Reproduction of the capability-only conversion probes

On the Windows experiment machine, set `PHASE3A_SPIKE_ROOT` to the preserved synthetic evidence workspace. The commands below copy no source evidence and write all generated files to a fresh temporary directory:

```powershell
$SpikeRoot = $env:PHASE3A_SPIKE_ROOT
if ([string]::IsNullOrWhiteSpace($SpikeRoot)) { throw 'Set PHASE3A_SPIKE_ROOT to the preserved synthetic evidence workspace.' }
$Ffmpeg = Join-Path $env:ProgramData 'SubSync Studio\data\tools\ffmpeg\ffmpeg.exe'
$Ffprobe = Join-Path $env:ProgramData 'SubSync Studio\data\tools\ffmpeg\ffprobe.exe'
$Mkvextract = Join-Path $env:ProgramFiles 'MKVToolNix\mkvextract.exe'
$Fixture = Join-Path $SpikeRoot 'independent-validation\corrected-fixtures\closure-run\mixed-track-order.mkv'
$Work = Join-Path $env:TEMP ("phase3b-format-probe-" + [guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $Work | Out-Null

$Dvd = Join-Path $Work 'dvdsub.mkv'
& $Ffmpeg -hide_banner -loglevel warning -i $Fixture -map 0:0 -c:s dvdsub -metadata:s:s:0 language=fas -y $Dvd
if ($LASTEXITCODE -ne 0) { throw 'DVD subtitle capability probe failed.' }
& $Ffprobe -v error -show_entries 'stream=codec_name,time_base:packet=pts,pts_time,duration,duration_time' -select_streams s -of json $Dvd
$Idx = Join-Path $Work 'extracted.idx'
& $Mkvextract tracks $Dvd "0:$Idx"

$Dvb = Join-Path $Work 'dvbsub.mkv'
& $Ffmpeg -hide_banner -loglevel warning -i $Fixture -map 0:0 -c:s dvbsub -metadata:s:s:0 language=fas -y $Dvb
if ($LASTEXITCODE -ne 0) { throw 'DVB subtitle capability probe failed.' }
& $Ffprobe -v error -show_entries 'stream=codec_name,time_base:packet=pts,pts_time,duration,duration_time' -select_streams s -of json $Dvb
```

The VobSub output is expected to extract as a paired `.idx`/`.sub`; its probe output shows the unbounded `4294967295` packet durations inherited from this input. The DVB conversion emits non-monotonic timestamp warnings and unusable out-of-range event times. These results explain why the probes do not authorize format support. Remove only the new `$Work` directory after inspection.
