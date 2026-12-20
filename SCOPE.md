# Slater scope (decided 2026-12-19)

Slater is the Rust port of Slate (Python/Tk). Python Slate keeps shipping until
Slater passes the redaction gate. Darkline (MIT/Apache-2.0) is a design and
code reference; we do not fork it.

## In
- Viewer: tabs, continuous scroll, zoom, search, outline/bookmarks, Pages|Outline panel.
- Pages per row: Auto, 1, 2, 4, 8, 16. Cover page alone (later, not Phase 0/1). No right to left.
- One dark UI theme, taken from Darkline. No light theme and no theme picker. A "Use dark pages" toggle (as in Darkline) recolours the page itself.
- Redaction with a verification gate (second reader, fail closed). Phase 0.
- Text editing of existing PDF text (last phase, but in scope).
- Forms fill, print, single-instance handoff.
- Highlight and note annotations.
- Page operations (reorder, rotate, delete, extract, merge, split), bookmark generation.
- ISO 32000 3D (U3D and PRC), via Darkline's `pdf3d` crate (MIT/Apache) for engineering drawings.
- CLI first: every feature is a `slater` command with JSON output before it has a button,
  so Levi and Fathom can drive it.
- Windows installer (Inno Setup) built by GitHub Actions; PDF and EPUB "Open with".

- Ebooks (EPUB, MOBI, FB2, XPS, CBZ) and plain images: read-only, through MuPDF.
- OCR in v1, through one engine: PaddleOCR (PP-OCR) models on `rten`, pure Rust, same on
  Windows and Linux. Models ship as files beside the exe (`models/`), not inside it.
  `slater ocr FILE` prints words with boxes and confidence as JSON, for Levi and Fathom.
  No Windows.Media.Ocr backend: one engine keeps results identical everywhere.

## Out
- Draw and stamp annotations.
- Forking or vendoring Darkline's UI toolkit (Rune), renderer (vello/hayro), MCP, i18n, mobile. (Darkline's reader-ocr is a reference for the OCR backend.)

## Rules
- Behaviour lives in `slater-core` (no UI); `app` only paints and takes input.
- `unsafe` only in one module.
- Windows CI is the only build that counts; WSL is for `cargo test` and the CLI.
- Redaction ports Slate's tests first; second reader is an independent engine (Poppler CLI,
  plus a raw stream sweep), decided when the gate is written.
