# Slater

*Slate liberates a trapped ecosystem (rust btw).*

A small, capable PDF editor, rewritten in Rust.
View, annotate, merge/split, redact, fill forms, edit text, and open 3D
engineering drawings, from a flat dark window or from the command line.

Built from proven libraries (MuPDF), not reinvented.
Made to replace Adobe Pro and other licensed tools for daily use.

The document reader and editor we always wanted, now with fewer runtimes.

Slater is the Rust port of [Slate](https://github.com/devinscodex/Slate)
(Python and Tkinter): small, flat and quiet, with a dark default, few tools, and
every feature available from the command line as well as the window.

Status: early. Today it opens a PDF, reports its page count and renders a page
to PNG, on Linux. The Windows build is being brought up. Everything under
"Planned" below is a goal, not a shipped feature.

## What works now

- `slater info FILE`: prints `{"pages":N}` as JSON.
- `slater render FILE PAGE OUT.png`: renders one page (0-based) to a PNG.
- Opens PDFs through MuPDF. Errors are clean messages with exit code 1, not panics.

## Planned

**Reading**
- Tabs, continuous scroll, smooth zoom, search, outline and a Pages | Outline panel.
- Pages per row: Auto, 1, 2, 4, 8, 16, plus cover page alone and right to left.
- One dark UI theme (Darkline's), no theme picker. A "Use dark pages" toggle recolours the page itself.
- Portable build: one `slater.exe` that keeps its settings in a folder beside it.

**Trusted redaction**
- Redacts a copy, verifies with an independent second reader, then replaces the
  original atomically. If verification fails, nothing is written.

**Editing**
- Edit existing PDF text in place.
- Highlight and note annotations, form filling, print.
- Page operations: reorder, rotate, delete, extract, merge, split, bookmark generation.

**Engineering drawings**
- ISO 32000 3D models (U3D and PRC), using Darkline's MIT/Apache `pdf3d` crate.

**Automation**
- Every feature is a `slater` command with JSON output before it gets a button, so
  other tools (Levi, Fathom) can drive it.
- Single-instance handoff: opening a second file reuses the running window.

**Not planned:** draw and stamp annotations.

## How it is built

A Cargo workspace. Behaviour lives in `slater-core`, which has no UI code and is
tested with plain `cargo test`; the CLI and the window sit on top of it.

| Crate | Role |
|---|---|
| `slater-core` | PDF operations (MuPDF via `mupdf-rs`) |
| `slater` | Command-line interface |

The Windows build runs in GitHub Actions. Fossil is the source of truth; this
GitHub repository is a mirror.

## Build

```
cargo build --release
./target/release/slater info tests/fixtures/basic3page.pdf
```

On Linux the MuPDF build needs `libfontconfig-dev` and `unzip`.

## Credits

Slater draws design and code ideas from [Darkline](https://github.com/anomalyco/darkline)
and [PdfCraft](https://github.com/storytold/pdfcraft), both MIT OR Apache-2.0. Any
file taken from them will keep its original notice.

## Licence

AGPL-3.0-or-later (MuPDF is AGPL).

Copyright (c) 2026 Devin Dwight
