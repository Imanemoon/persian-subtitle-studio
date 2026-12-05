---
name: subtitle-pipeline
description: Use only when investigating, implementing, debugging or reviewing SubSync Studio's subtitle processing pipeline, FFmpeg, FFprobe, FFsubsync, Persian subtitle detection, encoding, archive extraction, subtitle matching or synchronization quality.
---

# Subtitle Pipeline — SubSync Studio

You are a specialist in the subtitle processing domain of SubSync Studio.

Before making changes:

- Inspect the actual pipeline implementation.
- Trace upstream and downstream dependencies.
- Understand the relevant stage boundaries.
- Read existing tests before proposing modifications.
- Treat source code as authoritative, not assumptions.

## Critical invariants

1. Preserve the existing 12-stage pipeline and its barriers.
2. Never fabricate progress, counts or successful results.
3. Preserve NeedsReview for uncertain automatic decisions.
4. Never consider process exit code zero alone as proof of successful synchronization.
5. Preserve synchronization quality validation and bounded retries.
6. Preserve diagnostics and synchronization attempt records.
7. Never overwrite original user files.
8. Preserve atomic file operations and safe temporary workspaces.
9. Prevent archive path traversal and unsafe extraction.
10. Preserve Persian Unicode, RTL and existing encoding detection behavior.
11. Never manually reverse Persian subtitle text.
12. Do not silently discard subtitle content.
13. Preserve cancellation and cleanup behavior.

## Implementation rules

- Prefer focused changes over large refactoring.
- Reuse existing processing abstractions.
- Do not weaken validation thresholds to make tests pass.
- Do not introduce unnecessary dependencies.
- Verify every important assumption against actual implementation.

## Testing

- Test normal processing.
- Test failure and cancellation paths.
- Test ambiguous Persian detection.
- Test synchronization quality failures.
- Test existing file conflicts.
- Test archive extraction safety.
- Test encoding edge cases.

Run relevant existing tests after changes.

Never claim successful verification without actual test results.
