//! Auto-sync: aligns subtitle timing with detected speech (VAD segments).
//!
//! Scoring ("coverage"): speech is a 0/1 signal at 10 ms with its mean subtracted;
//! a subtitle scores the speech it covers, and the pause after it (up to 5 s)
//! scores the speech it covers with the opposite sign (weighted so that the
//! subtitle signal is zero-mean too). This uses pauses, which are what actually
//! pins dense dialogue down. Matching subtitle starts to VAD starts (the old method)
//! was barely above chance: ~18 % hits at the right offset vs ~14 % at a wrong one.
//!
//! Piecewise: dynamic programming over subtitles, one offset per subtitle, a
//! penalty per change. Changes are only allowed at pauses ≥ 1 s, and an offset
//! may only decrease by at most the pause length (otherwise lines would overlap).
//! Typical case: HDTV vs WEB rip — each act break differs by a few seconds
//! (Elementary S01: 4 breaks of ≈ −2.5 s per episode).
//!
//! The coverage score places subtitles ≈ 0.6 s early (subtitles stay up after
//! speech ends), so every result is refined with "anchors": a subtitle after a
//! ≥ 2 s pause vs. the nearest speech onset after ≥ 1.5 s of silence
//! (median of residuals within ±1.5 s).

use crate::utils::{PiecewiseResult, PiecewiseSegment};
use crate::waveform::VadSegment;

const RES_MS: f64 = 10.0;
/// Pause after a subtitle that counts as "should be silent".
const GAP_CAP_MS: f64 = 5000.0;
/// Offset changes (piecewise) only at pauses at least this long.
const JUMP_MIN_GAP_MS: f64 = 1000.0;
/// Penalty for each offset change (seconds of coverage score).
const JUMP_PENALTY: f64 = 8.0;
/// Piecewise search range around the global offset. As wide as the global search:
/// an extended cut adds scenes along the film (Limitless Extended: +1 s → +50 s), so
/// later parts can be far from the global (average) offset; ±20 s cut that off.
const PIECEWISE_RANGE_MS: i64 = 300_000;
const PIECEWISE_STEP_MS: i64 = 100;
/// Global search range.
const GLOBAL_RANGE_MS: i64 = 300_000;

/// Anchors: subtitle after a pause ≥ ANCHOR_SUB_GAP, speech onset after silence ≥ ANCHOR_SILENCE.
const ANCHOR_SUB_GAP_MS: u64 = 2000;
const ANCHOR_SILENCE_MS: u64 = 1500;
const ANCHOR_WINDOW_MS: f64 = 1500.0;
const ANCHOR_HIT_MS: f64 = 500.0;
const ANCHOR_MIN_COUNT: usize = 3;

/// Standard FPS conversions (from → to, label).
pub const FPS_PAIRS: &[(f64, f64, &str)] = &[
    (23.976, 25.0, "23.976→25"),
    (25.0, 23.976, "25→23.976"),
    (24.0, 25.0, "24→25"),
    (25.0, 24.0, "25→24"),
    (23.976, 24.0, "23.976→24"),
    (24.0, 23.976, "24→23.976"),
    (25.0, 29.97, "25→29.97"),
    (29.97, 25.0, "29.97→25"),
];

/// Speech signal prepared for fast interval sums.
pub struct SpeechMap {
    /// Prefix sums of (speech − mean) at RES_MS, with `pad` zero bins on both sides.
    cs: Vec<f64>,
    pad: i64,
    /// Speech onsets after ≥ ANCHOR_SILENCE_MS of silence (ms, sorted).
    strong_onsets: Vec<f64>,
}

impl SpeechMap {
    pub fn new(vad: &[VadSegment]) -> Option<Self> {
        let end = vad.iter().map(|s| s.end_ms).max()?;
        if vad.len() < 20 || end == 0 {
            return None;
        }
        let n = (end as f64 / RES_MS) as usize + 1;
        let mut sp = vec![0.0f64; n];
        for s in vad {
            let a = (s.start_ms as f64 / RES_MS) as usize;
            let b = ((s.end_ms as f64 / RES_MS) as usize).min(n);
            for v in sp.iter_mut().take(b).skip(a) {
                *v = 1.0;
            }
        }
        let mean = sp.iter().sum::<f64>() / n as f64;
        // Covers the farthest piecewise offset (global ± piecewise range) + a margin.
        let pad = ((GLOBAL_RANGE_MS + PIECEWISE_RANGE_MS + 120_000) as f64 / RES_MS) as i64;
        // Outside the audio counts as silence (−mean), not as neutral 0: with zero
        // padding, lines over a quiet stretch the VAD missed (E22 cold open) scored
        // better shifted off the start of the video than anywhere inside it, so
        // the first piecewise segment ran to the range limit and was clamped to 0.
        let mut cs = Vec::with_capacity(n + 2 * pad as usize + 1);
        cs.push(0.0);
        let mut acc = 0.0;
        for _ in 0..pad {
            acc -= mean;
            cs.push(acc);
        }
        for v in &sp {
            acc += v - mean;
            cs.push(acc);
        }
        for _ in 0..pad {
            acc -= mean;
            cs.push(acc);
        }

        let mut sorted: Vec<&VadSegment> = vad.iter().collect();
        sorted.sort_by_key(|s| s.start_ms);
        let mut strong_onsets = Vec::new();
        let mut prev_end: Option<u64> = None;
        for s in sorted {
            let silence = prev_end.map_or(u64::MAX, |p| s.start_ms.saturating_sub(p));
            if silence >= ANCHOR_SILENCE_MS {
                strong_onsets.push(s.start_ms as f64);
            }
            prev_end = Some(prev_end.map_or(s.end_ms, |p| p.max(s.end_ms)));
        }
        Some(Self { cs, pad, strong_onsets })
    }

    #[inline]
    fn idx(&self, ms: f64) -> usize {
        let i = (ms / RES_MS).floor() as i64 + self.pad;
        i.clamp(0, self.cs.len() as i64 - 1) as usize
    }

    /// Σ (speech − mean) over [a, b) in seconds.
    #[inline]
    fn cov(&self, a: f64, b: f64) -> f64 {
        if b <= a {
            return 0.0;
        }
        (self.cs[self.idx(b)] - self.cs[self.idx(a)]) * RES_MS / 1000.0
    }

    /// Nearest strong onset to `t` (signed: onset − t).
    fn nearest_onset(&self, t: f64) -> Option<f64> {
        let o = &self.strong_onsets;
        let j = o.partition_point(|&v| v < t);
        let mut best: Option<f64> = None;
        for k in [j.wrapping_sub(1), j] {
            if let Some(&v) = o.get(k) {
                let d = v - t;
                if best.map_or(true, |b: f64| d.abs() < b.abs()) {
                    best = Some(d);
                }
            }
        }
        best
    }
}

/// Subtitle timing input: (start_ms, end_ms), in file order.
pub type SubTimes = [(u64, u64)];

/// Per-subtitle scorer for one scale.
struct Scorer<'a> {
    subs: &'a SubTimes,
    sp: &'a SpeechMap,
    scale: f64,
    /// Weight of the pause after each subtitle (zero-mean subtitle signal).
    gap_weight: f64,
}

impl<'a> Scorer<'a> {
    fn new(subs: &'a SubTimes, sp: &'a SpeechMap, scale: f64) -> Self {
        let first = subs.first().map_or(0, |s| s.0);
        let last = subs.iter().map(|s| s.1).max().unwrap_or(0);
        let span = (last.saturating_sub(first)).max(1) as f64;
        let dur: f64 = subs.iter().map(|s| s.1.saturating_sub(s.0) as f64).sum();
        let duty = (dur / span).clamp(0.01, 0.95);
        Self { subs, sp, scale, gap_weight: duty / (1.0 - duty) }
    }

    /// Score of subtitle `i` shifted by `off` ms.
    #[inline]
    fn score(&self, i: usize, off: f64) -> f64 {
        let (s, e) = self.subs[i];
        let next = self.subs.get(i + 1).map_or(e + 1000, |n| n.0);
        let g = (next as f64).min(e as f64 + GAP_CAP_MS);
        let s = s as f64 * self.scale + off;
        let e2 = e as f64 * self.scale + off;
        let g = g * self.scale + off;
        self.sp.cov(s, e2) - self.gap_weight * self.sp.cov(e2, g)
    }

    fn total(&self, off: f64) -> f64 {
        (0..self.subs.len()).map(|i| self.score(i, off)).sum()
    }

    /// Pause before subtitle `i` (scaled ms).
    fn gap_before(&self, i: usize) -> f64 {
        if i == 0 {
            return f64::MAX;
        }
        (self.subs[i].0 as f64 - self.subs[i - 1].1 as f64) * self.scale
    }

    /// Best single offset: coarse 200 ms over ±range around `center`, then 10 ms.
    fn best_offset(&self, center: i64, range: i64) -> (i64, f64) {
        let mut best = (center, f64::MIN);
        let mut o = center - range;
        while o <= center + range {
            let t = self.total(o as f64);
            if t > best.1 {
                best = (o, t);
            }
            o += 200;
        }
        let c = best.0;
        for o in (c - 300..=c + 300).step_by(10) {
            let t = self.total(o as f64);
            if t > best.1 {
                best = (o, t);
            }
        }
        best
    }

    /// Anchor residuals (onset − subtitle start) for subtitles [a, b) at offset `off`.
    fn anchor_residuals(&self, a: usize, b: usize, off: f64) -> Vec<f64> {
        let mut r = Vec::new();
        for i in a.max(1)..b {
            if self.subs[i].0.saturating_sub(self.subs[i - 1].1) < ANCHOR_SUB_GAP_MS {
                continue;
            }
            let t = self.subs[i].0 as f64 * self.scale + off;
            if let Some(d) = self.sp.nearest_onset(t) {
                if d.abs() <= ANCHOR_WINDOW_MS {
                    r.push(d);
                }
            }
        }
        r
    }

    /// Offset corrected by the median anchor residual (when there are enough anchors).
    fn refine(&self, a: usize, b: usize, off: i64) -> i64 {
        let mut r = self.anchor_residuals(a, b, off as f64);
        if r.len() < ANCHOR_MIN_COUNT {
            return off;
        }
        r.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let m = r.len();
        let med = if m % 2 == 1 { r[m / 2] } else { (r[m / 2 - 1] + r[m / 2]) / 2.0 };
        off + med.round() as i64
    }
}

/// Fraction of anchor subtitles (after a ≥ 2 s pause) whose start is within
/// ±500 ms of a speech onset, for the given per-subtitle mapping.
fn anchor_hit_ratio(
    subs: &SubTimes,
    range: std::ops::Range<usize>,
    sp: &SpeechMap,
    map: impl Fn(usize) -> f64,
) -> f64 {
    let (mut n, mut hit) = (0usize, 0usize);
    for i in range.start.max(1)..range.end.min(subs.len()) {
        if subs[i].0.saturating_sub(subs[i - 1].1) < ANCHOR_SUB_GAP_MS {
            continue;
        }
        n += 1;
        if sp.nearest_onset(map(i)).map_or(false, |d| d.abs() <= ANCHOR_HIT_MS) {
            hit += 1;
        }
    }
    if n == 0 { 0.0 } else { hit as f64 / n as f64 }
}

/// Global (single offset, fixed scale) result.
#[derive(Debug, Clone)]
pub struct GlobalSync {
    pub offset_ms: i64,
    pub scale: f64,
    /// "" for scale 1.0, else e.g. "25→23.976".
    pub fps_label: String,
    /// Coverage score (higher = better), comparable between scales.
    pub score: f64,
    /// Anchor hit ratio (0–1), shown as "% match".
    pub match_ratio: f64,
}

fn global_for_scale(subs: &SubTimes, sp: &SpeechMap, scale: f64, label: &str) -> GlobalSync {
    let sc = Scorer::new(subs, sp, scale);
    let (off, score) = sc.best_offset(0, GLOBAL_RANGE_MS);
    let off = sc.refine(0, subs.len(), off);
    let match_ratio = anchor_hit_ratio(subs, 0..subs.len(), sp, |i| subs[i].0 as f64 * scale + off as f64);
    GlobalSync { offset_ms: off, scale, fps_label: label.to_string(), score, match_ratio }
}

/// Best pure offset (scale 1.0).
pub fn find_offset(subs: &SubTimes, sp: &SpeechMap) -> Option<GlobalSync> {
    if subs.len() < 10 {
        return None;
    }
    Some(global_for_scale(subs, sp, 1.0, ""))
}

/// Best FPS conversion + offset (scale ≠ 1.0).
pub fn find_fps(subs: &SubTimes, sp: &SpeechMap) -> Option<GlobalSync> {
    if subs.len() < 10 {
        return None;
    }
    // Independent searches over ±300 s each: one thread per pair (1.6 s → 0.25 s
    // on a 2 h film with 2700 lines).
    std::thread::scope(|s| {
        let handles: Vec<_> = FPS_PAIRS
            .iter()
            .map(|&(from, to, label)| s.spawn(move || global_for_scale(subs, sp, to / from, label)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect::<Vec<_>>()
    })
    .into_iter()
    .max_by(|a, b| a.score.partial_cmp(&b.score).unwrap())
}

/// Piecewise result plus the numbers used to decide whether it is worth it.
#[derive(Debug, Clone)]
pub struct PiecewiseFound {
    pub result: PiecewiseResult,
    /// DP total / best global result (offset or FPS, any scale; 1.0 = no gain).
    pub gain: f64,
}

/// Dynamic programming: one offset per subtitle (offsets[k]), penalty per change.
/// Returns segments as (start_idx, end_idx, offset_ms) and the total score.
fn dp_segments(sc: &Scorer, offs: &[i64]) -> (Vec<(usize, usize, i64)>, f64) {
    let n = sc.subs.len();
    let k = offs.len();
    let mut scores = vec![0.0f64; k];
    let mut best: Vec<f64> = (0..k).map(|j| sc.score(0, offs[j] as f64)).collect();
    // back[i*k + j] = offset index of subtitle i−1 on the best path ending at (i, j)
    let mut back = vec![0u16; n * k];
    for (j, b) in back.iter_mut().take(k).enumerate() {
        *b = j as u16;
    }
    let mut prefix_max = vec![0.0f64; k];
    let mut prefix_arg = vec![0usize; k];
    for i in 1..n {
        for (j, s) in scores.iter_mut().enumerate() {
            *s = sc.score(i, offs[j] as f64);
        }
        let gap = sc.gap_before(i);
        let row = &mut back[i * k..(i + 1) * k];
        if gap >= JUMP_MIN_GAP_MS {
            let mut cur = 0usize;
            for j in 0..k {
                if best[j] >= best[cur] {
                    cur = j;
                }
                prefix_max[j] = best[cur];
                prefix_arg[j] = cur;
            }
            let mut new = vec![0.0f64; k];
            let mut lim = 0usize;
            for j in 0..k {
                // previous offset o' may be at most o + gap (decrease bounded by the pause)
                let max_prev = offs[j] as f64 + gap;
                while lim + 1 < k && (offs[lim + 1] as f64) <= max_prev {
                    lim += 1;
                }
                let stay = best[j];
                let jump = prefix_max[lim] - JUMP_PENALTY;
                if jump > stay {
                    new[j] = jump;
                    row[j] = prefix_arg[lim] as u16;
                } else {
                    new[j] = stay;
                    row[j] = j as u16;
                }
            }
            for j in 0..k {
                best[j] = new[j] + scores[j];
            }
        } else {
            for j in 0..k {
                row[j] = j as u16;
                best[j] += scores[j];
            }
        }
    }
    let (mut j, total) = best
        .iter()
        .enumerate()
        .fold((0usize, f64::MIN), |acc, (j, &v)| if v > acc.1 { (j, v) } else { acc });
    let mut path = vec![0usize; n];
    for i in (0..n).rev() {
        path[i] = j;
        j = back[i * k + j] as usize;
    }
    let mut segs = Vec::new();
    let mut st = 0usize;
    for i in 1..=n {
        if i == n || path[i] != path[i - 1] {
            segs.push((st, i, offs[path[st]]));
            st = i;
        }
    }
    (segs, total)
}

fn piecewise_for_scale(
    subs: &SubTimes,
    sp: &SpeechMap,
    scale: f64,
    label: &str,
    base: i64,
) -> Option<(PiecewiseResult, f64, f64)> {
    let sc = Scorer::new(subs, sp, scale);
    let offs: Vec<i64> = (base - PIECEWISE_RANGE_MS..=base + PIECEWISE_RANGE_MS)
        .step_by(PIECEWISE_STEP_MS as usize)
        .collect();
    let (mut segs, total) = dp_segments(&sc, &offs);

    // Best single offset over a range of subtitles, among offsets in [lo, hi].
    let best_single = |a: usize, b: usize, lo: i64, hi: i64| -> (i64, f64) {
        offs.iter()
            .filter(|&&o| o >= lo && o <= hi)
            .map(|&o| (o, (a..b).map(|i| sc.score(i, o as f64)).sum::<f64>()))
            .fold((base, f64::MIN), |acc, x| if x.1 > acc.1 { x } else { acc })
    };
    // `base` is already the best single offset of this scale (±300 s search), so
    // only its neighbourhood is scored; the whole range took as long as the DP.
    let single = best_single(0, subs.len(), base - 2_000, base + 2_000).1;

    // Merge tiny segments (< 20 lines) and near-equal neighbours (< 0.5 s).
    loop {
        let mut merged = false;
        for i in 0..segs.len() {
            if segs.len() < 2 {
                break;
            }
            let (a, b, o) = segs[i];
            let j = match (i.checked_sub(1), (i + 1 < segs.len()).then_some(i + 1)) {
                (Some(p), Some(n)) => {
                    if (segs[p].2 - o).abs() <= (segs[n].2 - o).abs() { p } else { n }
                }
                (Some(p), None) => p,
                (None, Some(n)) => n,
                (None, None) => break,
            };
            if b - a < 20 || (segs[j].2 - o).abs() < 500 {
                let (lo, hi) = (i.min(j), i.max(j));
                let (sa, sb) = (segs[lo].0, segs[hi].1);
                // The merged offset lies around the two parts' offsets; searching
                // the whole ±300 s for every merge would be slow.
                let (oa, ob) = (segs[lo].2.min(segs[hi].2), segs[lo].2.max(segs[hi].2));
                let (off, _) = best_single(sa, sb, oa - 1_000, ob + 1_000);
                segs.splice(lo..=hi, [(sa, sb, off)]);
                merged = true;
                break;
            }
        }
        if !merged {
            break;
        }
    }
    if segs.len() < 2 {
        return None;
    }

    let segments: Vec<PiecewiseSegment> = segs
        .iter()
        .map(|&(a, b, o)| {
            let off = sc.refine(a, b, o);
            let ratio = anchor_hit_ratio(subs, a..b, sp, |i| subs[i].0 as f64 * scale + off as f64);
            PiecewiseSegment {
                sub_start_idx: a,
                sub_end_idx: b,
                offset_ms: off,
                scale,
                fps_label: label.to_string(),
                match_ratio: ratio,
            }
        })
        .collect();
    let match_ratio = anchor_hit_ratio(subs, 0..subs.len(), sp, |i| {
        let seg = segments.iter().find(|s| i < s.sub_end_idx).unwrap_or(segments.last().unwrap());
        subs[i].0 as f64 * scale + seg.offset_ms as f64
    });
    let n = segments.len();
    Some((
        PiecewiseResult { segments, match_ratio, num_discontinuities: n - 1 },
        total,
        single,
    ))
}

/// Piecewise sync around the best global result(s). Tries scale 1.0 and, when
/// given, the best FPS scale; the FPS scale is used only if clearly better (> 3 %).
pub fn find_piecewise(
    subs: &SubTimes,
    sp: &SpeechMap,
    offset: &GlobalSync,
    fps: Option<&GlobalSync>,
) -> Option<PiecewiseFound> {
    if subs.len() < 60 {
        return None;
    }
    let (plain, scaled) = std::thread::scope(|s| {
        let scaled = s.spawn(|| fps.and_then(|f| piecewise_for_scale(subs, sp, f.scale, &f.fps_label, f.offset_ms)));
        let plain = piecewise_for_scale(subs, sp, 1.0, "", offset.offset_ms);
        (plain, scaled.join().unwrap())
    });
    let pick = match (plain, scaled) {
        (Some(p), Some(s)) => {
            if s.1 > p.1 * 1.03 { s } else { p }
        }
        (Some(p), None) => p,
        (None, Some(s)) => s,
        (None, None) => return None,
    };
    let (result, total, single) = pick;
    // Gain against the best global result of any scale, not just the same scale:
    // DP at a wrong FPS scale beats that scale's single offset by a lot while
    // still being worse than the plain offset (Limitless UNRATED: "+37 %").
    let best_global = [Some(single), Some(offset.score), fps.map(|f| f.score)]
        .into_iter()
        .flatten()
        .fold(f64::MIN, f64::max);
    Some(PiecewiseFound { result, gain: if best_global > 0.0 { total / best_global } else { 0.0 } })
}

/// Which auto-sync result Find selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Offset,
    Fps,
    Piecewise,
}

/// FPS + offset is preferred over the plain offset when its score is clearly higher.
pub fn fps_is_better(offset: &GlobalSync, fps: Option<&GlobalSync>) -> bool {
    fps.is_some_and(|f| f.score > offset.score * 1.05)
}

/// The option Find selects (same rule in the app and in `real_file_autosync`).
///
/// Piecewise wins with a score gain ≥ 5 % and a better "% match" (> 5 points), or
/// with a much better "% match" (≥ 15 points) and a small score gain (≥ 3 %). The
/// gain is measured against the best global result, so subtitles that one offset
/// or FPS fits stay at ≤ 3 % (23 already synced or constant-offset subtitles on
/// Elementary, Limitless, Antz, The Mosquito Bowl). Real cases: Elementary S01E05
/// RARBG subtitle (−1.5 s for 14 min, then 0: gain 6 %, match 44 → 51 % over FPS,
/// which drifts 0.5 s off), S06E05 AMZN WEB-DL on a RARBG WEBRip (dense dialogue,
/// ±1 s jumps: gain 7 %, match 27 → 51 %, piecewise right on 93 % of lines within
/// 1 s vs 56 % for the offset).
pub fn choose(offset: &GlobalSync, fps: Option<&GlobalSync>, pw: Option<&PiecewiseFound>) -> Choice {
    let fps_better = fps_is_better(offset, fps);
    let best_match = match fps {
        Some(f) if fps_better => f.match_ratio,
        _ => offset.match_ratio,
    };
    let pw_better = pw.is_some_and(|p| {
        let m = p.result.match_ratio;
        (p.gain >= 1.05 && m > best_match + 0.05) || (p.gain >= 1.03 && m >= best_match + 0.15)
    });
    if pw_better {
        Choice::Piecewise
    } else if fps_better {
        Choice::Fps
    } else {
        Choice::Offset
    }
}

/// Keep at least `min_gap` ms between lines where a piecewise boundary moved them
/// closer (only touches the last line before each boundary).
pub fn fix_boundary_overlaps(
    entries: &mut [crate::utils::SubtitleEntry],
    result: &PiecewiseResult,
    min_gap: u64,
) {
    for seg in result.segments.iter().skip(1) {
        let i = seg.sub_start_idx;
        if i == 0 || i >= entries.len() {
            continue;
        }
        let next_start = entries[i].start_ms;
        let prev = &mut entries[i - 1];
        if prev.end_ms + min_gap > next_start {
            prev.end_ms = next_start.saturating_sub(min_gap).max(prev.start_ms + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic pseudo-random subtitles: (start, end) with 0.1–3 s gaps,
    /// a 6 s pause every 100 lines (act break).
    fn make_subs(n: usize) -> Vec<(u64, u64)> {
        let mut seed = 12345u64;
        let mut rnd = |m: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % m
        };
        let mut t = 30_000u64;
        let mut v = Vec::new();
        for i in 0..n {
            if i > 0 && i % 100 == 0 {
                t += 6000;
            }
            let dur = 1200 + rnd(3000);
            v.push((t, t + dur));
            t += dur + 100 + rnd(2900);
        }
        v
    }

    /// Speech for each subtitle: starts 100 ms later, ends 300 ms earlier,
    /// shifted by `off(i)` and scaled by `scale`.
    fn speech(subs: &[(u64, u64)], scale: f64, off: impl Fn(usize) -> i64) -> Vec<VadSegment> {
        subs.iter()
            .enumerate()
            .map(|(i, &(s, e))| VadSegment {
                start_ms: ((s as f64 * scale) as i64 + 100 + off(i)) as u64,
                end_ms: ((e as f64 * scale) as i64 - 300 + off(i)) as u64,
                confidence: 1.0,
            })
            .collect()
    }

    #[test]
    fn finds_plain_offset() {
        let subs = make_subs(400);
        let sp = SpeechMap::new(&speech(&subs, 1.0, |_| 12_300)).unwrap();
        let off = find_offset(&subs, &sp).unwrap();
        assert!((off.offset_ms - 12_400).abs() <= 100, "{}", off.offset_ms);
        assert!(off.match_ratio > 0.9);
        let pw = find_piecewise(&subs, &sp, &off, None);
        assert!(pw.is_none(), "{:?}", pw.map(|p| p.result.segments.len()));
    }

    #[test]
    fn finds_fps_conversion() {
        // Subtitle timed for 25 fps, video 23.976 fps → stretch by 25/23.976.
        let subs = make_subs(400);
        let sp = SpeechMap::new(&speech(&subs, 25.0 / 23.976, |_| -1_000)).unwrap();
        let off = find_offset(&subs, &sp).unwrap();
        let fps = find_fps(&subs, &sp).unwrap();
        assert_eq!(fps.fps_label, "23.976→25");
        assert!((fps.offset_ms - -900).abs() <= 100, "{}", fps.offset_ms);
        assert!(fps.score > off.score * 1.05);
    }

    #[test]
    fn finds_act_breaks() {
        // −2.5 s at every act break (lines 100, 200, 300), like HDTV vs WEB rips.
        let subs = make_subs(400);
        let step = |i: usize| -> i64 { 1_000 - 2_500 * (i / 100) as i64 };
        let sp = SpeechMap::new(&speech(&subs, 1.0, step)).unwrap();
        let off = find_offset(&subs, &sp).unwrap();
        let pw = find_piecewise(&subs, &sp, &off, None).unwrap();
        let segs = &pw.result.segments;
        assert_eq!(segs.len(), 4, "{segs:?}");
        for (k, s) in segs.iter().enumerate() {
            assert_eq!(s.sub_start_idx, k * 100);
            assert!((s.offset_ms - (step(k * 100) + 100)).abs() <= 100, "{segs:?}");
        }
        assert!(pw.gain > 1.15);
        assert!(pw.result.match_ratio > off.match_ratio + 0.05);
    }

    #[test]
    fn finds_extended_cut_far_from_global_offset() {
        // Theatrical subtitle on an extended cut: added scenes push later parts
        // +18 s, +36 s, +54 s (Limitless: +1 s → +50 s). With the old ±20 s range
        // around the global offset the last parts were out of reach.
        let subs = make_subs(400);
        let step = |i: usize| -> i64 { 1_000 + 18_000 * (i / 100) as i64 };
        let sp = SpeechMap::new(&speech(&subs, 1.0, step)).unwrap();
        let off = find_offset(&subs, &sp).unwrap();
        let pw = find_piecewise(&subs, &sp, &off, None).unwrap();
        let segs = &pw.result.segments;
        assert_eq!(segs.len(), 4, "{segs:?}");
        for (k, s) in segs.iter().enumerate() {
            assert_eq!(s.sub_start_idx, k * 100);
            assert!((s.offset_ms - (step(k * 100) + 100)).abs() <= 100, "{segs:?}");
        }
        assert!(pw.gain > 1.15);
    }

    #[test]
    fn choice_rule() {
        let g = |score: f64, m: f64| GlobalSync { offset_ms: 0, scale: 1.0, fps_label: String::new(), score, match_ratio: m };
        let pw = |gain: f64, m: f64| PiecewiseFound {
            result: PiecewiseResult { segments: Vec::new(), match_ratio: m, num_discontinuities: 1 },
            gain,
        };
        let off = g(900.0, 0.27);
        // Values from real files (see `choose`).
        assert_eq!(choose(&off, Some(&g(905.0, 0.35)), Some(&pw(1.07, 0.51))), Choice::Piecewise); // S06E05 AMZN
        assert_eq!(choose(&off, None, Some(&pw(1.02, 0.50))), Choice::Offset); // gain too small
        assert_eq!(choose(&off, None, Some(&pw(1.04, 0.39))), Choice::Offset); // small gain, +12 points only
        assert_eq!(choose(&g(941.0, 0.31), Some(&g(993.0, 0.44)), Some(&pw(1.06, 0.51))), Choice::Piecewise); // S01E05 RARBG
        assert_eq!(choose(&g(1000.0, 0.50), None, Some(&pw(1.03, 0.48))), Choice::Offset); // S01E02 RARBG
        assert_eq!(choose(&off, None, Some(&pw(1.38, 0.66))), Choice::Piecewise); // HDTV act breaks
        assert_eq!(choose(&off, None, Some(&pw(1.20, 0.30))), Choice::Offset); // gain without match
        assert_eq!(choose(&off, Some(&g(1000.0, 0.56)), Some(&pw(0.95, 0.55))), Choice::Fps); // Limitless YIFY
        assert_eq!(choose(&off, Some(&g(1000.0, 0.43)), Some(&pw(1.04, 0.55))), Choice::Fps); // small gain, +12 points over FPS → FPS
    }

    #[test]
    fn silent_opening_is_not_pushed_off_the_start() {
        // E22: a dense cold open (45 lines from 3 s, no pauses) whose quiet speech
        // the VAD misses, then the episode 5 s early with a −2.5 s act break.
        // With zero padding outside the audio, the silent lines scored best shifted
        // before 0 → a separate first segment at the range limit, clamped to 0:00.
        let mut subs: Vec<(u64, u64)> = (0..45u64).map(|i| (3_000 + i * 3_100, 3_000 + i * 3_100 + 3_000)).collect();
        subs.extend(make_subs(400).iter().map(|&(s, e)| (s + 115_000, e + 115_000)));
        let off = |i: usize| -> i64 { if i < 245 { -5_000 } else { -7_500 } };
        let vad: Vec<VadSegment> = speech(&subs, 1.0, off).into_iter().skip(45).collect();
        let sp = SpeechMap::new(&vad).unwrap();
        let g = find_offset(&subs, &sp).unwrap();
        let pw = find_piecewise(&subs, &sp, &g, None).unwrap();
        let segs = &pw.result.segments;
        assert_eq!(segs.len(), 2, "{segs:?}");
        assert_eq!(segs[0].sub_start_idx, 0);
        assert!((segs[0].offset_ms - -4_900).abs() <= 100, "{segs:?}");
        assert_eq!(segs[1].sub_start_idx, 245);
    }

    #[test]
    fn boundary_overlap_is_trimmed() {
        use crate::utils::SubtitleEntry;
        let e = |s, en| SubtitleEntry { index: 0, start_ms: s, end_ms: en, text: String::new() };
        let mut v = vec![e(0, 1000), e(1050, 2000)];
        let seg = |a, b| PiecewiseSegment {
            sub_start_idx: a, sub_end_idx: b, offset_ms: 0, scale: 1.0,
            fps_label: String::new(), match_ratio: 0.0,
        };
        let r = PiecewiseResult { segments: vec![seg(0, 1), seg(1, 2)], match_ratio: 0.0, num_discontinuities: 1 };
        fix_boundary_overlaps(&mut v, &r, 80);
        assert_eq!(v[0].end_ms, 970);
    }
}

/// Real-file check:
/// `GSUB_SYNC_SRT=/x.srt GSUB_SYNC_VAD=/x.json cargo test --release real_file_autosync -- --ignored --nocapture`
/// (VAD JSON = `[[start_ms, end_ms, confidence], ...]`, from `dump_vad` in waveform).
#[cfg(test)]
mod real_file {
    use super::*;
    use crate::utils::*;

    #[test]
    #[ignore]
    fn real_file_autosync() {
        let srt = std::env::var("GSUB_SYNC_SRT").expect("GSUB_SYNC_SRT");
        let vad = std::env::var("GSUB_SYNC_VAD").expect("GSUB_SYNC_VAD");
        let data = std::fs::read(&srt).unwrap();
        let enc = detect_subtitle_encoding(&data).encoding;
        let mut entries = parse_srt(&decode_bytes(&data, &enc).unwrap());
        // GSUB_SYNC_QC=1: apply QC timing fixes first (overlaps, min/max duration).
        if std::env::var("GSUB_SYNC_QC").is_ok() {
            fix_overlaps(&mut entries, MIN_GAP_MS, 1000);
            fix_min_duration(&mut entries, 1000, MIN_GAP_MS, 42);
            for e in entries.iter_mut() {
                e.end_ms = e.end_ms.min(e.start_ms + 6000);
            }
            println!("QC applied: {} lines", entries.len());
        }
        let rows: Vec<(u64, u64, f32)> =
            serde_json::from_str(&std::fs::read_to_string(&vad).unwrap()).unwrap();
        let vad: Vec<VadSegment> = rows
            .into_iter()
            .map(|(s, e, c)| VadSegment { start_ms: s, end_ms: e, confidence: c })
            .collect();
        let subs: Vec<(u64, u64)> = entries.iter().map(|e| (e.start_ms, e.end_ms)).collect();
        let t = std::time::Instant::now();
        let sp = SpeechMap::new(&vad).unwrap();
        let off = find_offset(&subs, &sp).unwrap();
        let fps = find_fps(&subs, &sp).unwrap();
        let pw = find_piecewise(&subs, &sp, &off, Some(&fps));
        println!("time {:.2}s", t.elapsed().as_secs_f64());
        println!("offset: {:+} ms score {:.0} match {:.0}%", off.offset_ms, off.score, off.match_ratio * 100.0);
        println!("fps {}: {:+} ms score {:.0} match {:.0}%", fps.fps_label, fps.offset_ms, fps.score, fps.match_ratio * 100.0);
        if let Some(pw) = &pw {
            println!("piecewise: gain {:.0}% match {:.0}%", (pw.gain - 1.0) * 100.0, pw.result.match_ratio * 100.0);
            for s in &pw.result.segments {
                println!("  [{:4}..{:4}) {:+} ms {}", s.sub_start_idx, s.sub_end_idx, s.offset_ms, s.fps_label);
            }
        }
        // Same choice as the app's Find (window/mod.rs), then Apply.
        let choice = choose(&off, Some(&fps), pw.as_ref());
        let (pw_better, fps_better) = (choice == Choice::Piecewise, choice == Choice::Fps);
        let chosen = match choice { Choice::Piecewise => "piecewise", Choice::Fps => "fps", Choice::Offset => "offset" };
        println!("chosen: {chosen}");
        // GSUB_SYNC_OUT=/x.json: applied timings as [[start, end, text], ...].
        if let Ok(out) = std::env::var("GSUB_SYNC_OUT") {
            if pw_better {
                let r = &pw.as_ref().unwrap().result;
                apply_piecewise_result(&mut entries, r);
                fix_boundary_overlaps(&mut entries, r, MIN_GAP_MS);
            } else if fps_better {
                apply_linear_sync(&mut entries, fps.offset_ms, fps.scale);
            } else {
                apply_global_offset(&mut entries, off.offset_ms);
            }
            let rows: Vec<(u64, u64, &str)> = entries.iter().map(|e| (e.start_ms, e.end_ms, e.text.as_str())).collect();
            std::fs::write(out, serde_json::to_string(&rows).unwrap()).unwrap();
        }
    }
}

