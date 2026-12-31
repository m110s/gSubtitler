//! Quality Check: flags per check and the fixes that change text (Chars per Line,
//! Line Count, Max Duration, invalid timestamps). The overlap and min duration fixes
//! live in `utils` (`fix_overlaps`, `fix_min_duration`). Shared by the GTK and the
//! Windows UI; every function logs what it changed, like before.

use crate::utils::{self, SubtitleEntry};

/// Limits from Preferences › QC.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_chars: usize,
    pub min_dur_ms: u64,
    pub max_dur_ms: u64,
    /// After a Chars per Line fix the check uses the hard limit (max_chars + 3), so
    /// lines the fix balanced to 43–45 chars do not show up as errors again.
    pub char_fix_applied: bool,
}

impl Limits {
    pub fn from_settings(char_fix_applied: bool) -> Self {
        let s = crate::settings::SETTINGS.lock().unwrap();
        Self {
            max_chars: s.max_chars_per_line as usize,
            min_dur_ms: s.min_subtitle_duration_ms as u64,
            max_dur_ms: s.max_subtitle_duration_ms as u64,
            char_fix_applied,
        }
    }

    pub fn hard_max(&self) -> usize {
        self.max_chars + 3
    }

    pub fn char_threshold(&self) -> usize {
        if self.char_fix_applied { self.hard_max() } else { self.max_chars }
    }
}

/// Filter modes of the QC filter panel (and of the row colouring).
pub const FILTER_ALL: u8 = 0;
pub const FILTER_OVERLAPS: u8 = 1;
pub const FILTER_LINES: u8 = 2;
pub const FILTER_CHARS: u8 = 3;
pub const FILTER_MIN_DUR: u8 = 4;
pub const FILTER_MAX_DUR: u8 = 5;
pub const FILTER_INVALID_TS: u8 = 6;

/// One flag per line and per check.
#[derive(Clone, Debug, Default)]
pub struct Flags {
    pub invalid_ts: Vec<bool>,
    pub overlap: Vec<bool>,
    pub lines: Vec<bool>,
    pub chars: Vec<bool>,
    pub min_dur: Vec<bool>,
    pub max_dur: Vec<bool>,
}

impl Flags {
    pub fn compute(entries: &[SubtitleEntry], limits: &Limits) -> Self {
        let invalid_ts: Vec<bool> = entries.iter().map(utils::is_invalid_timestamp).collect();
        let overlap = utils::overlap_flags(entries, utils::MIN_GAP_MS);
        let threshold = limits.char_threshold();
        let mut lines = vec![false; entries.len()];
        let mut chars = vec![false; entries.len()];
        let mut min_dur = vec![false; entries.len()];
        let mut max_dur = vec![false; entries.len()];
        for (i, e) in entries.iter().enumerate() {
            if invalid_ts[i] {
                continue;
            }
            lines[i] = e.text.lines().count() > 2;
            chars[i] = e.text.lines().any(|l| utils::visible_char_len(l) > threshold);
            let dur = e.end_ms.saturating_sub(e.start_ms);
            min_dur[i] = dur < limits.min_dur_ms;
            max_dur[i] = dur > limits.max_dur_ms;
        }
        Self { invalid_ts, overlap, lines, chars, min_dur, max_dur }
    }

    pub fn len(&self) -> usize {
        self.invalid_ts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.invalid_ts.is_empty()
    }

    pub fn any(&self, i: usize) -> bool {
        self.invalid_ts[i] || self.overlap[i] || self.lines[i] || self.chars[i] || self.min_dur[i] || self.max_dur[i]
    }

    /// Is line `i` marked under filter `mode` (FILTER_*)?
    pub fn flagged(&self, i: usize, mode: u8) -> bool {
        match mode {
            FILTER_OVERLAPS => self.overlap[i],
            FILTER_LINES => self.lines[i],
            FILTER_CHARS => self.chars[i],
            FILTER_MIN_DUR => self.min_dur[i],
            FILTER_MAX_DUR => self.max_dur[i],
            FILTER_INVALID_TS => self.invalid_ts[i],
            _ => self.any(i),
        }
    }

    /// Lines with any error (the QC badge).
    pub fn total(&self) -> usize {
        (0..self.len()).filter(|&i| self.any(i)).count()
    }

    /// Lines marked under filter `mode`.
    pub fn count(&self, mode: u8) -> usize {
        (0..self.len()).filter(|&i| self.flagged(i, mode)).count()
    }
}

/// Result of a Chars per Line / Line Count fix.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextFix {
    /// Lines rebalanced (or joined into one line).
    pub fixed: usize,
    /// Lines split into two subtitles.
    pub split: usize,
    /// Too long and too short to split.
    pub unfixable: usize,
}

impl TextFix {
    pub fn changed(&self) -> bool {
        self.fixed > 0 || self.split > 0
    }

    /// Toast text, same wording as before.
    pub fn message(&self) -> String {
        let (fixed, split, unfixable) = (self.fixed, self.split, self.unfixable);
        if split > 0 && unfixable > 0 {
            format!("Fixed {}, split {} into 2 subs, {} unfixable", fixed, split, unfixable)
        } else if split > 0 {
            format!("Fixed {}, split {} into 2 subs", fixed, split)
        } else if unfixable > 0 {
            format!("Fixed {} lines, {} too long to auto-fix", fixed, unfixable)
        } else {
            format!("Fixed {} line{}", fixed, if fixed == 1 { "" } else { "s" })
        }
    }
}

/// Shortest subtitle that may be split into two (each half ≈ 1.25 s).
pub const MIN_SPLIT_MS: u64 = 2500;

/// Chars per Line fix: lines over `max_chars` → one line if it fits, else two balanced
/// lines within the hard limit (Algo 1), else two subtitles (Algo 2).
pub fn fix_char_counts(entries: &mut Vec<SubtitleEntry>, max_chars: usize) -> TextFix {
    fix_text(entries, max_chars, "qc:fix-chars", |e| e.text.lines().any(|l| utils::visible_char_len(l) > max_chars))
}

/// Line Count fix: subtitles with 3+ lines, same algorithms as Chars per Line.
pub fn fix_line_counts(entries: &mut Vec<SubtitleEntry>, max_chars: usize) -> TextFix {
    fix_text(entries, max_chars, "qc:fix-lines", |e| e.text.lines().count() > 2)
}

fn fix_text(
    entries: &mut Vec<SubtitleEntry>,
    max_chars: usize,
    tag: &str,
    needs_fix: impl Fn(&SubtitleEntry) -> bool,
) -> TextFix {
    let hard_max = max_chars + 3;
    app_log!("[{}] Starting fix (limit={}, hard_max={})...", tag, max_chars, hard_max);
    let mut report = TextFix::default();
    let mut splits: Vec<(usize, String, u64, u64)> = Vec::new();
    for (idx, entry) in entries.iter_mut().enumerate() {
        if !needs_fix(entry) {
            continue;
        }
        let line_count = entry.text.lines().count();
        let full_text: String = entry.text.lines().collect::<Vec<_>>().join(" ");
        let total_len = utils::char_len(&full_text);
        if total_len <= max_chars {
            entry.text = full_text;
            app_log!("[{}] #{} ({} lines, {}ch) → single line", tag, idx + 1, line_count, total_len);
            report.fixed += 1;
            continue;
        }
        // Algo 1: two balanced lines within hard_max (lengths in chars, byte index back)
        if let Some(split_pos) = utils::best_balanced_split(&full_text, hard_max) {
            let line1 = &full_text[..split_pos];
            let line2 = &full_text[split_pos + 1..];
            app_log!(
                "[{}] #{} ({} lines) Algo1 → L1={}ch L2={}ch",
                tag, idx + 1, line_count, utils::char_len(line1), utils::char_len(line2)
            );
            entry.text = format!("{}\n{}", line1, line2);
            report.fixed += 1;
        } else {
            let duration = entry.end_ms.saturating_sub(entry.start_ms);
            if duration >= MIN_SPLIT_MS {
                app_log!("[{}] #{} ({}ch) queued for Algo2 split (duration={}ms)", tag, idx + 1, total_len, duration);
                splits.push((idx, full_text, entry.start_ms, entry.end_ms));
            } else {
                app_log!(
                    "[{}] #{} UNFIXABLE ({}ch, duration={}ms < {}ms min for split)",
                    tag, idx + 1, total_len, duration, MIN_SPLIT_MS
                );
                report.unfixable += 1;
            }
        }
    }
    // Algo 2 from the end, so earlier indices stay valid
    if !splits.is_empty() {
        for (idx, full_text, start_ms, end_ms) in splits.into_iter().rev() {
            if split_entry(entries, idx, &full_text, start_ms, end_ms, hard_max, tag) {
                report.split += 1;
            } else {
                report.unfixable += 1;
            }
        }
        renumber(entries);
    }
    app_log!("[{}] Done: {} rebalanced, {} split into 2 subs, {} unfixable", tag, report.fixed, report.split, report.unfixable);
    report
}

/// Algo 2: split the text at the space nearest its middle into two subtitles, each
/// half of the time (80 ms apart); "..." marks the cut when it is not at punctuation.
/// Returns false when the text has no space.
pub fn split_entry(
    entries: &mut Vec<SubtitleEntry>,
    idx: usize,
    full_text: &str,
    start_ms: u64,
    end_ms: u64,
    hard_max: usize,
    log_tag: &str,
) -> bool {
    let duration = end_ms - start_ms;
    let mid_ms = start_ms + duration / 2;
    let Some(split_pos) = utils::space_nearest_middle(full_text) else {
        app_log!("[{}] #{} UNFIXABLE (no space found in text)", log_tag, idx + 1);
        return false;
    };
    let mut text1 = full_text[..split_pos].to_string();
    let mut text2 = full_text[split_pos + 1..].to_string();
    let last_char = text1.trim_end().chars().last().unwrap_or(' ');
    if !matches!(last_char, '.' | '!' | '?' | ',' | ';' | ':' | '-' | '…') {
        text1.push_str("...");
        text2 = format!("...{}", text2);
    }
    text1 = utils::rebalance_to_two_lines(&text1, hard_max);
    text2 = utils::rebalance_to_two_lines(&text2, hard_max);
    app_log!(
        "[{}] #{} Algo2 → split into 2 subs: \"{}\" ({}ch, {}ms) + \"{}\" ({}ch, {}ms)",
        log_tag, idx + 1,
        text1.replace('\n', " | "), utils::char_len(&text1), mid_ms - start_ms,
        text2.replace('\n', " | "), utils::char_len(&text2), end_ms - mid_ms - utils::MIN_GAP_MS
    );
    entries[idx].text = text1;
    entries[idx].end_ms = mid_ms;
    entries.insert(
        idx + 1,
        SubtitleEntry { index: 0, start_ms: mid_ms + utils::MIN_GAP_MS, end_ms, text: text2 },
    );
    true
}

/// Max Duration fix: trim the end. Returns the number of trimmed subtitles.
pub fn fix_max_duration(entries: &mut [SubtitleEntry], max_ms: u64) -> usize {
    app_log!("[qc:fix-max-dur] Starting max duration fix (limit={}ms)...", max_ms);
    let mut count = 0;
    for (i, e) in entries.iter_mut().enumerate() {
        let dur = e.end_ms.saturating_sub(e.start_ms);
        if dur > max_ms {
            let old_end = e.end_ms;
            e.end_ms = e.start_ms + max_ms;
            app_log!("[qc:fix-max-dur] #{} {}ms → {}ms (trimmed {}ms)", i + 1, old_end, e.end_ms, dur - max_ms);
            count += 1;
        }
    }
    app_log!("[qc:fix-max-dur] Fixed {} subs", count);
    count
}

/// Delete subtitles at 00:00:00,000 → 00:00:00,000. Returns how many.
pub fn remove_invalid_timestamps(entries: &mut Vec<SubtitleEntry>) -> usize {
    let before = entries.len();
    entries.retain(|e| !utils::is_invalid_timestamp(e));
    let removed = before - entries.len();
    if removed > 0 {
        renumber(entries);
        app_log!("[qc:fix-invalid-ts] Deleted {} subs with 00:00:00,000 timestamps", removed);
    }
    removed
}

/// Result of `fix_all`: lines with any error before and after it.
#[derive(Clone, Copy, Debug)]
pub struct FixAll {
    pub before: usize,
    pub after: usize,
}

impl FixAll {
    pub fn message(&self) -> String {
        let s = |n: usize| if n == 1 { "" } else { "s" };
        if self.after == 0 {
            format!("Fixed {} line{}", self.before, s(self.before))
        } else if self.after >= self.before {
            format!("{} line{} left to fix by hand", self.after, s(self.after))
        } else {
            let fixed = self.before - self.after;
            format!("Fixed {} line{}, {} left to fix by hand", fixed, s(fixed), self.after)
        }
    }
}

/// Every fix, in the order in which none of them brings back an error of an earlier
/// one: text first (it may split lines), then gaps, short lines (they grow into the
/// gaps or join a neighbour) and last the maximum, which only trims ends. The caller
/// must use `char_fix_applied = true` for the checks after it.
pub fn fix_all(entries: &mut Vec<SubtitleEntry>, limits: &Limits) -> FixAll {
    let before = Flags::compute(entries, limits).total();
    remove_invalid_timestamps(entries);
    fix_line_counts(entries, limits.max_chars);
    fix_char_counts(entries, limits.max_chars);
    utils::fix_overlaps(entries, utils::MIN_GAP_MS, limits.min_dur_ms);
    utils::fix_min_duration(entries, limits.min_dur_ms, utils::MIN_GAP_MS, limits.max_chars);
    fix_max_duration(entries, limits.max_dur_ms);
    let after = Flags::compute(entries, &Limits { char_fix_applied: true, ..*limits }).total();
    app_log!("[qc:fix-all] {} lines with errors before, {} after", before, after);
    FixAll { before, after }
}

/// Index = position + 1.
pub fn renumber(entries: &mut [SubtitleEntry]) {
    for (i, e) in entries.iter_mut().enumerate() {
        e.index = i as u32 + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(start: u64, end: u64, text: &str) -> SubtitleEntry {
        SubtitleEntry { index: 0, start_ms: start, end_ms: end, text: text.into() }
    }

    #[test]
    fn flags_and_counts() {
        let entries = vec![
            e(0, 0, "bad"),
            e(1000, 1500, "short"),
            e(1520, 9000, "a\nb\nc"),
            e(10_000, 12_000, "this line is certainly longer than forty two characters"),
        ];
        let limits = Limits { max_chars: 42, min_dur_ms: 1000, max_dur_ms: 6000, char_fix_applied: false };
        let f = Flags::compute(&entries, &limits);
        assert!(f.invalid_ts[0]);
        assert!(f.min_dur[1] && f.overlap[1] && f.overlap[2]);
        assert!(f.lines[2] && f.max_dur[2]);
        assert!(f.chars[3]);
        assert_eq!(f.total(), 4);
        assert_eq!(f.count(FILTER_CHARS), 1);
    }

    #[test]
    fn fix_all_leaves_no_errors_and_is_stable() {
        let mut entries = vec![
            e(0, 0, "leftover"),
            e(1000, 1500, "short"),
            e(4000, 14_000, "a\nb\nc"),
            e(14_010, 17_000, "this line is certainly longer than forty two characters"),
            e(16_500, 19_000, "overlaps the line before"),
        ];
        let limits = Limits { max_chars: 42, min_dur_ms: 1000, max_dur_ms: 6000, char_fix_applied: false };
        let r = fix_all(&mut entries, &limits);
        assert_eq!((r.before, r.after), (5, 0), "{entries:#?}");
        assert_eq!(entries.len(), 4);
        let once = entries.clone();
        fix_all(&mut entries, &limits);
        assert_eq!(entries, once);
    }

    #[test]
    fn long_line_is_rebalanced_or_split() {
        let mut entries = vec![
            e(0, 3000, "This is a fairly long subtitle line that needs two lines"),
            e(4000, 7000, "word ".repeat(30).trim()),
        ];
        let r = fix_char_counts(&mut entries, 42);
        assert_eq!(r.fixed, 1);
        assert_eq!(r.split, 1);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].index, 3);
        assert!(entries[0].text.contains('\n'));
    }
}
