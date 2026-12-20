# Slater rules

Slater stays small, readable and boring. These rules are checked by
`tools/check.sh`, which CI runs. Raising a limit is a written line in
`DECISIONS.md`, never a silent edit.

## Size
- Three crates: `core` (all PDF logic, no UI), `cli` (JSON commands), `app` (egui window).
  `pdf3d` becomes a fourth, vendored and unmodified, when 3D starts.
- Features are modules inside a crate, not crates.
- Limits for `src/` (tests excluded): core 8000 lines, app 10000, cli 2000; no file over 600.
- At most 15 direct dependencies. crates.io only: no git dependencies, no forks.
- A feature needs: a `core` function, a `--json` CLI command and a test before any button.
  Over 400 net lines needs a short design note first.

## Borrowing (Darkline, PdfCraft: MIT OR Apache-2.0)
- Copy code only for self-contained leaf code: `pdf3d` (vendored as is) and small pure
  math such as the pages-per-row layout.
- Everything else is rewritten over MuPDF from the design, with the borrowed tests.
- Never take: Rune, vello, hayro, the forked egui, MCP, OCR, i18n, mobile.
- Record every borrow in `THIRD_PARTY.md` (path, source, commit, licence) with one
  header line in the file. Audit icons and fonts before copying them.

## Comments
- Each module starts with a short `//!` header: what it owns, what it does not, and the
  invariant that breaks silently if violated.
- Comment why, units and coordinate space, ISO 32000 section numbers and failure behaviour.
- Do not narrate what code does, keep history, or leave commented-out code.
- Every `allow` carries a reason. Every `unsafe` carries its invariant.

## Safety and tests
- `unsafe_code` is forbidden in our crates; MuPDF is the only unsafe boundary.
- No `unwrap`, `expect` or `panic` in `core`.
- The redaction verifier must read with something other than MuPDF, or it is not independent.
- Property tests and fuzzing only where they pay: the redaction sweep and file parsing.
- Windows CI is the only build that counts.

## Versions
- Versions are dates: `YYMMDD.N.0` (for example `261219.0.0`). The first number is the day of
  the release; a second release the same day bumps `N`. `slater --version` prints it.
- Windows file-version fields hold 16-bit numbers, so the installer maps `261219.N` to
  `26.1219.N.0`.
