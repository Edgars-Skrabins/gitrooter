use std::collections::HashMap;
use std::hash::Hash;

const ANCHOR_CANDIDATES: usize = 200;

pub fn first_visible(scroll_y: f32, row_height: f32) -> usize {
    if scroll_y >= 0.0 || row_height <= 0.0 {
        return 0;
    }
    (-scroll_y / row_height).floor() as usize
}

pub fn anchor_shift<K: Eq + Hash>(before: &[K], after: &[K], first: usize) -> Option<isize> {
    let candidates: HashMap<&K, usize> = before
        .iter()
        .enumerate()
        .skip(first)
        .take(ANCHOR_CANDIDATES)
        .map(|(index, key)| (key, index))
        .collect();
    after
        .iter()
        .enumerate()
        .filter_map(|(index, key)| Some((*candidates.get(key)?, index)))
        .min_by_key(|(old, _)| *old)
        .map(|(old, new)| new as isize - old as isize)
}

pub fn shifted_scroll(scroll_y: f32, row_height: f32, rows: isize) -> f32 {
    if scroll_y >= 0.0 {
        return scroll_y;
    }
    (scroll_y - rows as f32 * row_height).min(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f32 = 28.0;

    #[test]
    fn the_first_visible_row_follows_the_scroll_offset() {
        assert_eq!(first_visible(0.0, ROW), 0);
        assert_eq!(first_visible(-27.0, ROW), 0);
        assert_eq!(first_visible(-28.0, ROW), 1);
        assert_eq!(first_visible(-290.0, ROW), 10);
        assert_eq!(first_visible(-290.0, 0.0), 0);
    }

    #[test]
    fn new_commits_above_shift_the_anchor_down() {
        let before = ["c", "b", "a"];
        let after = ["e", "d", "c", "b", "a"];
        assert_eq!(anchor_shift(&before, &after, 1), Some(2));
        assert_eq!(anchor_shift(&after, &before, 3), Some(-2));
        assert_eq!(anchor_shift(&before, &before, 2), Some(0));
    }

    #[test]
    fn a_vanished_anchor_falls_back_to_the_next_kept_commit() {
        let before = ["d", "c", "b", "a"];
        assert_eq!(anchor_shift(&before, &["x", "b", "a"], 1), Some(-1));
        assert_eq!(anchor_shift(&before, &["x", "y"], 0), None);
        assert_eq!(anchor_shift(&before, &["d"], 9), None);
    }

    #[test]
    fn the_scroll_offset_moves_with_the_anchor_except_at_the_top() {
        assert_eq!(shifted_scroll(-100.0, ROW, 2), -156.0);
        assert_eq!(shifted_scroll(-100.0, ROW, -1), -72.0);
        assert_eq!(shifted_scroll(-10.0, ROW, -1), 0.0);
        assert_eq!(shifted_scroll(0.0, ROW, 2), 0.0);
    }
}
