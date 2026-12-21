# Borrowed ideas and code

Slater is AGPL-3.0. Anything copied or closely followed is listed here with its
source and licence.

| Where | From | Licence | What |
|---|---|---|---|
| `crates/core/src/ocr_windows.rs` | Darkline `crates/ocr/src/windows.rs` | MIT or Apache-2.0 | How to call `Windows.Media.Ocr`: bitmap from a BGRA buffer, `RecognizeAsync`, words with boxes. Cut down and rewritten. |
| `crates/core/src/ocr.rs` | PdfCraft `crates/ocr` | MIT or Apache-2.0 | The idea of writing recognised text as an invisible layer. No code copied. |
| `crates/core/src/ocr.rs` (`HELVETICA`) | Adobe core font metrics (Helvetica AFM) | public data | Advance widths 0x20 to 0x7e, to scale hidden words to their boxes. |
| `crates/app/src/theme.rs`, `icons.rs` | Darkline `theme.json`, `rune-theme-opencode` icons | MIT or Apache-2.0 | Colour values and the shapes of its 16-unit icons, redrawn as painter calls. |
| `crates/core/src/layout.rs`, `app/src/tab.rs` | Darkline `view-core/layout.rs`, `arrange.rs` | MIT or Apache-2.0 | The page layout and the zoom ladder behaviour, reimplemented. |
| `crates/core/src/outline_view.rs` | Darkline `outline.rs`, `edit/bookmarks.rs` | MIT or Apache-2.0 | Which outline row is current, and the filter rule. |
