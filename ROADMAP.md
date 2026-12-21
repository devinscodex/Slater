# Slater roadmap

What to build next, in the order that makes the reader stronger first. Every item
follows RULES.md: a function in `slater-core`, a JSON command in `slater`, a test,
then a button. Sources are for designs and behaviour, not code to copy: Darkline
(MIT or Apache-2.0), PdfCraft (MIT or Apache-2.0), SumatraPDF (GPLv3 with some BSD;
it is also built on MuPDF, so its behaviour is a good guide for what MuPDF gives us).

## Done
Tabs, Outline and Pages panels, grid views, zoom ladder, theme colours, editable
shortcuts, text selection and copy, Page Up/Down, double-click to open a page alone,
redaction with verification, `info`, `render`, `text`, `outline`, `redact` commands.

## Reader quality of life (next)
1. **Find in document** (Ctrl+F): `Doc::search(page, needle)` returns boxes
   (MuPDF has it); highlight hits, next and previous, count. Darkline and Sumatra both.
2. **Links**: click internal links to jump, external links to open (ask first).
   MuPDF gives the link list per page.
3. **Remember place**: last page and zoom per file, restored on open (Sumatra, Darkline).
4. **Go back / forward** after jumps from the outline or a link (Darkline `nav.rs`).
5. **Keyboard**: arrows to scroll, Space for next page, Ctrl+Home/End, F11 full screen.
6. **Select**: double-click selects a word, triple-click a line, Ctrl+A a page; selection across pages.
7. **Presentation mode** (F5): one page filling the screen, arrows to move (Sumatra, Darkline).
8. **Reading modes**: continuous or single-page, page gaps, rotate view (Sumatra).
9. **Print** (Windows first, as Darkline's `print/windows.rs`).
10. **Recent files shelf** with first-page thumbnails on the home page.
11. **Open from anywhere**: single-instance hand-off, "Open with" registration, drag onto a tab.
12. **Document info**: title, author, page size, file size, and a properties dialog.
13. **Dark pages that keep pictures in colour** (recolour only pages that are mostly text).

## Editing (the PdfCraft model: organise, combine, split, save safely)
In: `core::assemble` (lopdf page assembler, chosen by the bake-off) with `slater merge|extract|split|pages`; every output is rendered and compared page by page with its sources, and a failed check removes the copy. Still to do below: the Pages panel organise mode, undo, insert pages from another file, copies of a page, signed and encrypted files.
All edits work on a copy and write atomically, as the redaction gate does. Undo is a
history of steps per tab.
1. **Organise pages**: reorder by drag, rotate, delete, insert blank, extract.
   Thumbnails already exist; this becomes a mode of the Pages panel.
2. **Merge** several PDFs into one, each file getting a bookmark with its own nested
   (`slater merge OUT A B C`). `lopdf` or MuPDF's page grafting; to be checked which is simpler.
3. **Split** every n pages, or before chosen pages.
4. **Bookmarks editor**: add, rename, move, delete (the Outline panel becomes editable);
   auto-generate from headings, as Slate's `outline.py` does.
5. **Annotations**: highlight, underline, note, saved into the file (round-trips in other readers).
6. **Forms**: fill and save AcroForm fields.
7. **Compress / optimise** and **password** (open, set, remove).
8. **Metadata** editing.
9. **Redaction** is already in; add the pixel-uniformity check and the stricter sweep from RULES.

## OCR
In: `slater ocr SRC OUT` reads pages that have no text with PaddleOCR PP-OCRv6 small on `rten` (bake-off winner: word F1 0.87 on clean scans, reads a rotated page) and writes an invisible text layer; models (38 MB) are downloaded once and checked by SHA-256. Pages that already have text, or Slater's mark, are skipped. In the window: menu item (Ctrl+Shift+R), a "Recognize this file" button in the find bar when a search finds nothing, a "No text" badge on scan thumbnails, a bottom progress strip with Cancel, a one-time download confirm, and a Settings > Text recognition page. The result is always a new file the reader names. Still to do: a language choice, curved or touching lines, rotated pages that carry a /Rotate entry.

Scanned pages have no text, so search, selection and the CLI see nothing. Plan from
the earlier notes: PaddleOCR via ONNX for portability, models downloaded on first use
(Darkline downloads 31 MB the same way), a hidden text layer written into the PDF so
the result works in every reader, `slater ocr FILE OUT`. This is the biggest dependency
decision (ONNX runtime), so it needs a spike and a size check before commit.

## Later or cut
3D (held until a sample file), text editing in place (last), right to left and
translations (cut in SCOPE.md).

## Build profile (measured 2026-12-21, Linux, 24 cores)
Thin LTO, 16 codegen units and debuginfo stripping, taken from Tern's workspace, against the default release profile: clean build 44 s to 59 s; slater-app 22.3 MB to 21.3 MB; slater CLI 25.4 MB to 25.5 MB; OCR of one scan unchanged within noise (5.0 s vs 5.0 s; the odd 2.3 s runs appear with both builds). Kept for the smaller app exe; it is not a speed-up. `rten` is built at opt-level 3 in dev builds, because the unoptimised network is unusably slow.

## Open items (pinned 2026-12-21)
1. CI build time: the first thin-LTO run took about 30 min against about 5 before. Test the profile on its own; revert if it is the cause.
2. `crates/core/src/ocr_windows.rs` is unreferenced and still in the repo. Needs `fossil rm` by Devin (the agent's deny rules block it).
3. Pages-panel organise mode: buttons for merge, split, extract, reorder, rotate, delete and insert blank on `core::assemble`, with an undo pick-list applied at save.
4. Not verified on Windows: the native save dialog, the progress strip and Cancel during a multi-page read, the model download, and OCR timing and memory on the Framework 13.
5. Assembler gaps: layer merging has no test; copies of one page are refused; signed files are not detected; tag tree and page labels are dropped on purpose.
6. OCR gaps: no language choice, pages with a /Rotate entry are skipped, curved or touching lines are not split.
7. Still owed from feedback: Outline/TOC check on Windows, tab close control, whether EPUBs still pause on drop, whether dark pages should leave covers and photos in colour.
8. Later: remaining Settings pages, CI Node 20 warning, 3D (held until a PRC sample exists), vendored patched hayro (needs a RULES.md amendment).
9. Python Slate (separate repo, last pushed `39754a4`): Settings not modal or reduced to dark/light, Read does not fit width, notes button, right toolbar buttons too small, annotation buttons, Fit width and Columns, page-delete leak and bookmarks dropped on merge (found by the bake-off).
