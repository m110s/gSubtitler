//! Manual sync: the user puts lines where they are spoken. One placed line moves all the
//! others with it; with more of them each stays in its place and the time between them is
//! stretched evenly.
//!
//! The lines change at once. Every result is computed from the lines before the first
//! placed one (`base`), so a line can be placed again or let go without adding up errors,
//! and every step is kept, so undo and redo (which put back whole line lists) also bring
//! back the lines that were placed then.

use std::rc::Rc;

use crate::utils::{self, SubtitleEntry, SyncPoint};

/// Older steps are forgotten, like those of `history`.
const MAX_STEPS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// Index of the line.
    pub line: usize,
    /// Its start in `base` and where it was put.
    original_ms: u64,
    target_ms: u64,
    /// Shift it already had in `base` (the lines were edited after it was placed).
    before_ms: i64,
}

impl Placed {
    /// How far the line is from its time before the manual sync.
    pub fn shift_ms(&self) -> i64 {
        self.before_ms + self.target_ms as i64 - self.original_ms as i64
    }

    fn point(&self) -> SyncPoint {
        SyncPoint { subtitle_index: self.line, original_ms: self.original_ms, target_ms: self.target_ms }
    }
}

#[derive(Debug)]
struct Step {
    base: Rc<Vec<SubtitleEntry>>,
    /// In the order of their times.
    placed: Vec<Placed>,
    /// What they make of `base`.
    lines: Vec<SubtitleEntry>,
}

#[derive(Debug, Default)]
pub struct ManualSync {
    steps: Vec<Step>,
    /// The step the current lines come from.
    now: Option<usize>,
}

fn points(placed: &[Placed]) -> Vec<SyncPoint> {
    placed.iter().map(Placed::point).collect()
}

impl ManualSync {
    pub fn placed(&self) -> &[Placed] {
        self.now.map_or(&[], |i| &self.steps[i].placed)
    }

    pub fn find(&self, line: usize) -> Option<&Placed> {
        self.placed().iter().find(|p| p.line == line)
    }

    /// `line` put at `target_ms` together with those placed before. Err = the line it
    /// would change places with.
    fn with(&self, current: &[SubtitleEntry], line: usize, target_ms: u64) -> Result<Vec<Placed>, usize> {
        let base = self.now.map_or(current, |i| &self.steps[i].base);
        let original_ms = base[line].start_ms;
        let mut placed: Vec<Placed> = self.placed().iter().copied().filter(|p| p.line != line).collect();
        let before_ms = self.find(line).map_or_else(
            || {
                // Like its neighbours
                let mut one = vec![base[line].clone()];
                let shifts: Vec<SyncPoint> = placed
                    .iter()
                    .map(|p| SyncPoint { target_ms: p.original_ms.saturating_add_signed(p.before_ms), ..p.point() })
                    .collect();
                utils::apply_piecewise_sync(&mut one, &shifts);
                one[0].start_ms as i64 - original_ms as i64
            },
            |p| p.before_ms,
        );
        placed.push(Placed { line, original_ms, target_ms, before_ms });
        placed.sort_by_key(|p| (p.original_ms, p.line));
        for w in placed.windows(2) {
            if w[0].original_ms == w[1].original_ms || w[0].target_ms >= w[1].target_ms {
                return Err(if w[0].line == line { w[1].line } else { w[0].line });
            }
        }
        Ok(placed)
    }

    fn push(&mut self, base: Rc<Vec<SubtitleEntry>>, placed: Vec<Placed>, lines: Vec<SubtitleEntry>) {
        if self.steps.len() == MAX_STEPS {
            self.steps.remove(0);
        }
        self.steps.push(Step { base, placed, lines });
        self.now = Some(self.steps.len() - 1);
    }

    fn apply(&mut self, base: Rc<Vec<SubtitleEntry>>, placed: Vec<Placed>) -> Vec<SubtitleEntry> {
        let mut lines = base.to_vec();
        utils::apply_piecewise_sync(&mut lines, &points(&placed));
        self.push(base, placed, lines.clone());
        lines
    }

    /// Puts the start of `line` at `target_ms`; returns the new lines. Err = the placed
    /// line it would change places with.
    pub fn place(&mut self, current: &[SubtitleEntry], line: usize, target_ms: u64) -> Result<Vec<SubtitleEntry>, usize> {
        let placed = self.with(current, line, target_ms)?;
        let base = match self.now {
            Some(i) => self.steps[i].base.clone(),
            None => {
                let base = Rc::new(current.to_vec());
                // Undo comes back to it
                self.push(base.clone(), Vec::new(), current.to_vec());
                base
            }
        };
        Ok(self.apply(base, placed))
    }

    /// Start and end of every line if `line` was put at `target_ms`.
    pub fn preview(&self, current: &[SubtitleEntry], line: usize, target_ms: u64) -> Option<Vec<(u64, u64)>> {
        let points = points(&self.with(current, line, target_ms).ok()?);
        let base = self.now.map_or(current, |i| &self.steps[i].base);
        Some(base.iter().map(|e| (utils::remap_time(e.start_ms, &points), utils::remap_time(e.end_ms, &points))).collect())
    }

    /// Lets go of a placed line: the others decide where it is. Returns the new lines.
    pub fn release(&mut self, line: usize) -> Option<Vec<SubtitleEntry>> {
        self.find(line)?;
        let step = &self.steps[self.now?];
        let placed = step.placed.iter().copied().filter(|p| p.line != line).collect();
        Some(self.apply(step.base.clone(), placed))
    }

    /// All lines were moved by `ms` (`current` = the lines after it), the placed ones too.
    pub fn shift(&mut self, current: &[SubtitleEntry], ms: i64) {
        let Some(step) = self.now.map(|i| &self.steps[i]).filter(|s| !s.placed.is_empty()) else { return };
        let mut placed = step.placed.clone();
        for p in &mut placed {
            p.target_ms = p.target_ms.saturating_add_signed(ms);
        }
        self.push(step.base.clone(), placed, current.to_vec());
    }

    /// The lines changed. An edit keeps the placed lines where they are; anything else
    /// (undo, auto sync) leaves only those that belong to exactly these lines.
    pub fn follow(&mut self, current: &[SubtitleEntry], edit: bool) {
        if self.now.is_some_and(|i| self.steps[i].lines == current) {
            return;
        }
        if let Some(i) = self.steps.iter().rposition(|s| s.lines == current) {
            self.now = Some(i);
            return;
        }
        let Some(step) = self.now.take().map(|i| &self.steps[i]).filter(|s| edit && !s.placed.is_empty()) else { return };
        let same = step.lines.len() == current.len();
        let mut placed: Vec<Placed> = step
            .placed
            .iter()
            .filter_map(|p| {
                let start = step.lines[p.line].start_ms;
                // Lines were added or removed: the one that starts where it did
                let line = if same { p.line } else { current.iter().position(|e| e.start_ms == start)? };
                let now = current[line].start_ms;
                Some(Placed { line, original_ms: now, target_ms: now, before_ms: p.shift_ms() })
            })
            .collect();
        placed.dedup_by_key(|p| p.line);
        if !placed.is_empty() {
            self.push(Rc::new(current.to_vec()), placed, current.to_vec());
        }
    }

    /// Forgets which lines are placed; they stay where they are.
    pub fn release_all(&mut self) {
        self.now = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(starts: &[u64]) -> Vec<SubtitleEntry> {
        starts
            .iter()
            .enumerate()
            .map(|(i, &s)| SubtitleEntry { index: i as u32 + 1, start_ms: s, end_ms: s + 1000, text: format!("line {i}") })
            .collect()
    }

    fn starts(lines: &[SubtitleEntry]) -> Vec<u64> {
        lines.iter().map(|e| e.start_ms).collect()
    }

    fn shifts(m: &ManualSync) -> Vec<(usize, i64)> {
        m.placed().iter().map(|p| (p.line, p.shift_ms())).collect()
    }

    const BASE: [u64; 5] = [10_000, 20_000, 30_000, 40_000, 50_000];

    #[test]
    fn one_line_moves_all_and_a_second_stretches_between() {
        let mut m = ManualSync::default();
        let one = m.place(&lines(&BASE), 1, 21_000).unwrap();
        assert_eq!(starts(&one), [11_000, 21_000, 31_000, 41_000, 51_000]);
        // The fourth line, 2 s later than it is now
        let two = m.place(&one, 3, 43_000).unwrap();
        assert_eq!(starts(&two), [11_000, 21_000, 32_000, 43_000, 53_000]);
        assert_eq!(shifts(&m), [(1, 1000), (3, 3000)]);
        // Placed again: no errors add up
        let back = m.place(&two, 3, 41_000).unwrap();
        assert_eq!(back, one);
        // Let go of both
        assert_eq!(m.release(3).unwrap(), one);
        assert_eq!(starts(&m.release(1).unwrap()), BASE);
        assert!(m.placed().is_empty() && m.release(1).is_none());
    }

    #[test]
    fn placed_lines_keep_their_order() {
        let mut m = ManualSync::default();
        let one = m.place(&lines(&BASE), 1, 21_000).unwrap();
        assert_eq!(m.place(&one, 2, 20_500), Err(1));
        assert_eq!(m.place(&one, 0, 21_000), Err(1));
        assert!(m.preview(&one, 2, 20_500).is_none());
        assert_eq!(shifts(&m), [(1, 1000)]);
    }

    #[test]
    fn preview_is_what_place_gives() {
        let mut m = ManualSync::default();
        let base = lines(&BASE);
        let seen = m.preview(&base, 2, 29_000).unwrap();
        let one = m.place(&base, 2, 29_000).unwrap();
        assert_eq!(seen, one.iter().map(|e| (e.start_ms, e.end_ms)).collect::<Vec<_>>());
        let seen = m.preview(&one, 4, 52_500).unwrap();
        let two = m.place(&one, 4, 52_500).unwrap();
        assert_eq!(seen, two.iter().map(|e| (e.start_ms, e.end_ms)).collect::<Vec<_>>());
    }

    #[test]
    fn undo_and_redo_bring_the_placed_lines_back() {
        let mut m = ManualSync::default();
        let base = lines(&BASE);
        let one = m.place(&base, 1, 21_000).unwrap();
        let two = m.place(&one, 3, 43_000).unwrap();
        m.follow(&one, false);
        assert_eq!(shifts(&m), [(1, 1000)]);
        m.follow(&base, false);
        assert!(m.placed().is_empty());
        m.follow(&two, false);
        assert_eq!(shifts(&m), [(1, 1000), (3, 3000)]);
        // Something else entirely (auto sync)
        m.follow(&lines(&[1, 2, 3, 4, 5]), false);
        assert!(m.placed().is_empty());
        m.follow(&two, false);
        assert_eq!(m.placed().len(), 2);
    }

    #[test]
    fn placed_lines_survive_edits() {
        let mut m = ManualSync::default();
        let one = m.place(&lines(&BASE), 1, 21_000).unwrap();
        let mut edited = one.clone();
        edited[4].text = "other".into();
        m.follow(&edited, true);
        assert_eq!(shifts(&m), [(1, 1000)]);
        // The first line is deleted: the placed one is now the first
        let less = edited[1..].to_vec();
        m.follow(&less, true);
        assert_eq!(shifts(&m), [(0, 1000)]);
        // It still holds: only what follows is stretched
        let two = m.place(&less, 2, 43_000).unwrap();
        assert_eq!(starts(&two), [21_000, 32_000, 43_000, 53_000]);
        assert_eq!(shifts(&m), [(0, 1000), (2, 3000)]);
        // The placed line itself is deleted
        m.follow(&two[1..], true);
        assert_eq!(shifts(&m), [(1, 3000)]);
    }

    #[test]
    fn a_shift_moves_the_placed_lines() {
        let mut m = ManualSync::default();
        let mut now = m.place(&lines(&BASE), 1, 21_000).unwrap();
        now = m.place(&now, 3, 43_000).unwrap();
        let by = utils::shift_all(&mut now, 100);
        m.shift(&now, by);
        m.follow(&now, true);
        assert_eq!(shifts(&m), [(1, 1100), (3, 3100)]);
        let again = m.place(&now, 3, 43_100).unwrap();
        assert_eq!(again, now);
    }
}
