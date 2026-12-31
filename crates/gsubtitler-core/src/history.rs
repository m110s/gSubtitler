//! Undo / redo of the subtitle lines.
//!
//! The history keeps whole copies of the line list (about 1000 short lines, so a few
//! hundred kB for a full history). Every change is reported AFTER it happened with
//! `record`, which keeps the previous list as an undo step. Shared by both UIs.

use std::rc::Rc;

use crate::utils::SubtitleEntry;

/// Repeated presses of this one are a single step ("+0.1 s" pressed ten times).
pub const SHIFT_LABEL: &str = "Shift All Lines";

/// Older steps are forgotten.
const MAX_STEPS: usize = 50;

#[derive(Clone, Debug, Default)]
struct State {
    entries: Rc<Vec<SubtitleEntry>>,
    /// `qc::Limits::char_fix_applied` that belongs to these lines.
    char_fix_applied: bool,
}

#[derive(Debug)]
struct Step {
    label: String,
    state: State,
}

/// What an undo / redo puts back.
#[derive(Debug)]
pub struct Restored {
    /// Name of the change that was undone or done again ("Auto Sync").
    pub label: String,
    pub entries: Rc<Vec<SubtitleEntry>>,
    pub char_fix_applied: bool,
}

#[derive(Debug, Default)]
pub struct History {
    current: State,
    saved: Rc<Vec<SubtitleEntry>>,
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl History {
    /// A subtitle was loaded (or closed): forget every step.
    pub fn reset(&mut self, entries: &[SubtitleEntry]) {
        let entries = Rc::new(entries.to_vec());
        *self = Self {
            saved: entries.clone(),
            current: State { entries, char_fix_applied: false },
            undo: Vec::new(),
            redo: Vec::new(),
        };
    }

    /// The lines were changed by `label`. Returns false (and adds no step) when they
    /// are the same as before.
    pub fn record(&mut self, label: &str, entries: &[SubtitleEntry], char_fix_applied: bool) -> bool {
        if self.current.entries.as_slice() == entries {
            self.current.char_fix_applied = char_fix_applied;
            return false;
        }
        let new = State { entries: Rc::new(entries.to_vec()), char_fix_applied };
        if label == SHIFT_LABEL && self.redo.is_empty() && self.undo_label() == Some(SHIFT_LABEL) {
            self.current = new;
            // Shifted there and back: nothing left to undo
            if self.undo.last().is_some_and(|s| s.state.entries == self.current.entries) {
                self.undo.pop();
            }
            return true;
        }
        let old = std::mem::replace(&mut self.current, new);
        self.undo.push(Step { label: label.to_string(), state: old });
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// The current lines were written to the file.
    pub fn mark_saved(&mut self) {
        self.saved = self.current.entries.clone();
    }

    /// Do the current lines differ from the file?
    pub fn is_modified(&self) -> bool {
        self.saved != self.current.entries
    }

    /// The lines as they are in the file.
    pub fn saved(&self) -> &[SubtitleEntry] {
        &self.saved
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|s| s.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|s| s.label.as_str())
    }

    pub fn undo(&mut self) -> Option<Restored> {
        let step = self.undo.pop()?;
        let old = std::mem::replace(&mut self.current, step.state);
        self.redo.push(Step { label: step.label.clone(), state: old });
        Some(self.restored(step.label))
    }

    pub fn redo(&mut self) -> Option<Restored> {
        let step = self.redo.pop()?;
        let old = std::mem::replace(&mut self.current, step.state);
        self.undo.push(Step { label: step.label.clone(), state: old });
        Some(self.restored(step.label))
    }

    fn restored(&self, label: String) -> Restored {
        Restored {
            label,
            entries: self.current.entries.clone(),
            char_fix_applied: self.current.char_fix_applied,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(starts: &[u64]) -> Vec<SubtitleEntry> {
        starts
            .iter()
            .enumerate()
            .map(|(i, &s)| SubtitleEntry { index: i as u32 + 1, start_ms: s, end_ms: s + 1000, text: "x".into() })
            .collect()
    }

    #[test]
    fn undo_and_redo_walk_the_steps() {
        let mut h = History::default();
        let (a, b, c) = (lines(&[0, 2000]), lines(&[500, 2500]), lines(&[500]));
        h.reset(&a);
        assert!(h.undo_label().is_none() && !h.is_modified());
        assert!(h.record("Auto Sync", &b, false));
        assert!(h.record("Delete Line", &c, true));
        assert_eq!(h.undo_label(), Some("Delete Line"));

        let r = h.undo().unwrap();
        assert_eq!((r.label.as_str(), &*r.entries, r.char_fix_applied), ("Delete Line", &b, false));
        assert_eq!(h.redo_label(), Some("Delete Line"));
        assert_eq!(*h.undo().unwrap().entries, a);
        assert!(h.undo().is_none() && !h.is_modified());

        assert_eq!(*h.redo().unwrap().entries, b);
        let r = h.redo().unwrap();
        assert!(*r.entries == c && r.char_fix_applied);
        assert!(h.redo().is_none());
    }

    #[test]
    fn a_new_change_forgets_redo_and_no_change_adds_nothing() {
        let mut h = History::default();
        h.reset(&lines(&[0]));
        assert!(!h.record("Edit Line", &lines(&[0]), false));
        assert!(h.undo_label().is_none());
        h.record("Edit Line", &lines(&[1]), false);
        h.undo();
        h.record("Edit Line", &lines(&[2]), false);
        assert!(h.redo_label().is_none());
    }

    #[test]
    fn shifts_in_a_row_are_one_step() {
        let mut h = History::default();
        h.reset(&lines(&[1000]));
        h.record("Edit Line", &lines(&[1001]), false);
        for t in [1101, 1201, 1301] {
            h.record(SHIFT_LABEL, &lines(&[t]), false);
        }
        assert_eq!(*h.undo().unwrap().entries, lines(&[1001]));
        assert_eq!(*h.redo().unwrap().entries, lines(&[1301]));
        // Back where the shifts began: the step is gone
        h.record(SHIFT_LABEL, &lines(&[1001]), false);
        assert_eq!(h.undo_label(), Some("Edit Line"));
    }

    #[test]
    fn modified_follows_the_saved_lines() {
        let mut h = History::default();
        h.reset(&lines(&[0]));
        h.record("Edit Line", &lines(&[1]), false);
        assert!(h.is_modified());
        h.mark_saved();
        assert!(!h.is_modified());
        h.undo();
        assert!(h.is_modified());
        h.redo();
        assert!(!h.is_modified());
    }

    #[test]
    fn old_steps_are_dropped() {
        let mut h = History::default();
        h.reset(&lines(&[0]));
        for i in 1..=(MAX_STEPS as u64 + 10) {
            h.record("Edit Line", &lines(&[i]), false);
        }
        let mut n = 0;
        while h.undo().is_some() {
            n += 1;
        }
        assert_eq!(n, MAX_STEPS);
    }
}
