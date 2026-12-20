//! What the Outline panel lists and highlights, as pure functions over the
//! table of contents, so the rules are tested without a window. Modelled on
//! Darkline's outline: one highlighted row, folding, and a filter that keeps
//! the matching rows with the headings above them.
//!
//! Owns: which row is current, which rows are listed, which rows can fold.
//! Does not own: drawing, or remembering a click (the window keeps that).

use crate::doc::OutlineItem;

/// The one row to highlight when `page` is showing: the last entry at or before
/// the page, preferring the nearest page, so a bookmark that points back to an
/// early page cannot shadow the section you are actually in. Entries that
/// point nowhere never count.
pub fn current_row(items: &[OutlineItem], page: usize) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (i, p) in items.iter().enumerate().filter_map(|(i, o)| o.page.filter(|&p| p <= page).map(|p| (i, p))) {
        if best.is_none_or(|(_, bp)| p >= bp) {
            best = Some((i, p));
        }
    }
    best.map(|(i, _)| i)
}

/// Whether row `r` has rows nested under it.
pub fn has_children(items: &[OutlineItem], r: usize) -> bool {
    items.get(r + 1).zip(items.get(r)).is_some_and(|(next, me)| next.level > me.level)
}

/// Rows to list. `open[r]` says whether row `r`'s children show. With a
/// non-empty `filter` (case-insensitive substring), folding is ignored and the
/// rows that match are listed with their ancestors.
pub fn listed(items: &[OutlineItem], open: &[bool], filter: &str) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        let mut out = Vec::new();
        let mut hidden_below: Option<usize> = None;
        for (i, o) in items.iter().enumerate() {
            if let Some(level) = hidden_below {
                if o.level > level {
                    continue;
                }
                hidden_below = None;
            }
            out.push(i);
            if has_children(items, i) && !open.get(i).copied().unwrap_or(true) {
                hidden_below = Some(o.level);
            }
        }
        return out;
    }
    let hit: Vec<bool> = items.iter().map(|o| o.title.to_lowercase().contains(&needle)).collect();
    let mut keep = hit.clone();
    // Walk backwards so each match marks the nearest shallower row above it, and so on up.
    for i in (0..items.len()).rev() {
        if keep[i] {
            let mut level = items[i].level;
            for j in (0..i).rev() {
                if level == 0 {
                    break;
                }
                if items[j].level < level {
                    keep[j] = true;
                    level = items[j].level;
                }
            }
        }
    }
    (0..items.len()).filter(|&i| keep[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(level: usize, title: &str, page: Option<usize>) -> OutlineItem {
        OutlineItem { level, title: title.into(), page, top: None }
    }

    fn book() -> Vec<OutlineItem> {
        vec![
            item(0, "Cover", Some(0)),
            item(0, "Part One", Some(2)),
            item(1, "Chapter 1", Some(2)),
            item(1, "Chapter 2", Some(5)),
            item(0, "Part Two", Some(9)),
            item(1, "Chapter 3", Some(9)),
        ]
    }

    #[test]
    fn exactly_one_row_is_current_even_when_several_share_a_page() {
        // Part One and Chapter 1 both start on page 2: the later, deeper one wins.
        assert_eq!(current_row(&book(), 2), Some(2));
        assert_eq!(current_row(&book(), 3), Some(2));
        assert_eq!(current_row(&book(), 5), Some(3));
        assert_eq!(current_row(&book(), 9), Some(5));
    }

    #[test]
    fn a_bookmark_pointing_back_does_not_shadow_the_current_section() {
        let mut b = book();
        b.push(item(0, "Back to start", Some(0)));
        assert_eq!(current_row(&b, 6), Some(3));
    }

    #[test]
    fn entries_that_point_nowhere_are_never_current() {
        let b = vec![item(0, "Dead", None), item(0, "Real", Some(4))];
        assert_eq!(current_row(&b, 1), None);
        assert_eq!(current_row(&b, 4), Some(1));
    }

    #[test]
    fn folding_hides_children_only_under_a_closed_row() {
        let b = book();
        let all_open = vec![true; b.len()];
        assert_eq!(listed(&b, &all_open, ""), vec![0, 1, 2, 3, 4, 5]);
        let mut open = all_open;
        open[1] = false;
        assert_eq!(listed(&b, &open, ""), vec![0, 1, 4, 5]);
    }

    #[test]
    fn the_filter_lists_matches_with_their_ancestors_and_ignores_folding() {
        let b = book();
        let mut open = vec![true; b.len()];
        open[4] = false;
        assert_eq!(listed(&b, &open, "chapter 3"), vec![4, 5]);
        assert_eq!(listed(&b, &open, "CHAPTER"), vec![1, 2, 3, 4, 5]);
        assert!(listed(&b, &open, "zzz").is_empty());
    }
}
