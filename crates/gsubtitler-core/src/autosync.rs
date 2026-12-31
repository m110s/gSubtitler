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
//! Lines may also be left out: a subtitle for a longer version has scenes the
//! video lacks, and their lines have no place (the offset falls by more than any
//! pause). Only where the offset falls by ≥ 5 s, and only lines that do not fit;
//! with none left out the plain DP result is used unchanged. Apply asks before
//! removing them.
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
/// Penalty for each line the piecewise DP leaves out (seconds of coverage score).
const DROP_PENALTY: f64 = 1.0;
/// Lines are left out only where the offset falls by at least this much. Smaller
/// falls keep every line: without this, 1–3 s jumps left out single real lines
/// (Elementary S06E05 AMZN, S01E20); cut scenes in A Touch of Frost are 5–105 s.
const DROP_MIN_FALL_MS: i64 = 5_000;
/// Bits of a DP back pointer that hold the offset index.
const BACK_J_BITS: u32 = 13;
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
#[derive(Debug)]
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
    fn anchor_residuals(&self, a: usize, b: usize, off: f64, skip: &[bool]) -> Vec<f64> {
        let mut r = Vec::new();
        for i in a.max(1)..b {
            if skip.get(i).copied().unwrap_or(false) {
                continue;
            }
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
    /// Lines marked in `skip` (left out) are ignored.
    fn refine(&self, a: usize, b: usize, off: i64, skip: &[bool]) -> i64 {
        let mut r = self.anchor_residuals(a, b, off as f64, skip);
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
    skip: &[bool],
    map: impl Fn(usize) -> f64,
) -> f64 {
    let (mut n, mut hit) = (0usize, 0usize);
    for i in range.start.max(1)..range.end.min(subs.len()) {
        if skip.get(i).copied().unwrap_or(false) {
            continue;
        }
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
    let off = sc.refine(0, subs.len(), off, &[]);
    let match_ratio = anchor_hit_ratio(subs, 0..subs.len(), sp, &[], |i| subs[i].0 as f64 * scale + off as f64);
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

/// Index of the largest value (first one on ties) and the value.
fn arg_max(v: &[f64]) -> (f64, usize) {
    v.iter().enumerate().fold((f64::MIN, 0), |acc, (j, &x)| if x > acc.0 { (x, j) } else { acc })
}

/// Line runs [a, b) that are left out (None) in a path.
fn left_out_runs(path: &[Option<i64>]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < path.len() {
        if path[i].is_some() {
            i += 1;
            continue;
        }
        let a = i;
        while i < path.len() && path[i].is_none() {
            i += 1;
        }
        runs.push((a, i));
    }
    runs
}

/// Dynamic programming: one offset per subtitle (offs[j]), a penalty per change,
/// and lines may be left out (DROP_PENALTY each) when the subtitle is for a longer
/// version: a cut scene with dialogue needs the offset to fall by more than any
/// pause allows, and without leaving its lines out the DP made up a far too early
/// start and climbed from it (A Touch of Frost S01E01 DVD subtitle on the WEB-DL:
/// first part −141 s instead of −10 s, lines piled up at 00:00:00).
///
/// With `allow_drops` false this is the plain DP (every line kept, an offset falls
/// at most by the pause before the line).
///
/// Returns the offset index per subtitle (None = left out) and the total score.
fn dp_path(sc: &Scorer, offs: &[i64], allow_drops: bool) -> (Vec<Option<usize>>, f64) {
    let n = sc.subs.len();
    let k = offs.len();
    assert!(k < 1 << BACK_J_BITS && n < 1 << (32 - BACK_J_BITS));
    // Back pointer: (line it came from + 1) << BACK_J_BITS | offset index there;
    // origin 0 = start (every line before it left out).
    let pack = |origin_plus1: usize, j: usize| ((origin_plus1 as u32) << BACK_J_BITS) | j as u32;
    let jmask = (1u32 << BACK_J_BITS) - 1;

    // Video-time grid for the "lines left out" carry: for each t, the best path
    // whose last kept line m ends by t, stored as B[m][j] + DROP_PENALTY·m so the
    // per-line penalty needs no update (prefix max over t, non-decreasing).
    let step = PIECEWISE_STEP_MS as f64;
    let (lo, hi) = sc.subs.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &(s, e)| {
        (lo.min(s as f64 * sc.scale), hi.max(e as f64 * sc.scale))
    });
    let t0 = lo + offs[0] as f64 - 2.0 * step;
    let tl = ((hi + offs[k - 1] as f64 - t0) / step).max(0.0) as usize + 4;
    let t_ceil = |ms: f64| (((ms - t0) / step).ceil().max(0.0) as usize).min(tl - 1);
    let t_floor = |ms: f64| (((ms - t0) / step).floor().max(0.0) as usize).min(tl - 1);
    let mut gv = vec![f64::MIN; tl];
    let mut go = vec![0u32; tl];

    let mut back = vec![0u32; n * k];
    let mut best: Vec<f64> = (0..k).map(|j| sc.score(0, offs[j] as f64)).collect();
    for (j, b) in back.iter_mut().take(k).enumerate() {
        *b = pack(0, j);
    }
    let mut row_max = vec![(f64::MIN, 0usize); n];
    row_max[0] = arg_max(&best);
    let mut prev2 = vec![f64::MIN; k]; // B[i − 2]
    let mut new = vec![0.0f64; k];
    let mut scores = vec![0.0f64; k];
    let mut prefix_max = vec![0.0f64; k];
    let mut prefix_arg = vec![0usize; k];
    for i in 1..n {
        if allow_drops && i >= 2 {
            // Paths that keep line i − 2 and leave out line i − 1 join the carry.
            let m = i - 2;
            let e = sc.subs[m].1 as f64 * sc.scale;
            // offs and the grid share the step, so offset j lands on t0e + j.
            let t0e = t_ceil(e + offs[0] as f64);
            let (mut run, mut run_o) = (f64::MIN, 0u32);
            for j in 0..k.min(tl - t0e) {
                let v = prev2[j] + DROP_PENALTY * m as f64;
                if v > run {
                    run = v;
                    run_o = pack(m + 1, j);
                }
                let t = t0e + j;
                if run > gv[t] {
                    gv[t] = run;
                    go[t] = run_o;
                }
            }
            // gv must stay a prefix max: carry `run` on until it is no longer higher.
            for t in (t0e + k).min(tl)..tl {
                if run <= gv[t] {
                    break;
                }
                gv[t] = run;
                go[t] = run_o;
            }
        }
        for (j, s) in scores.iter_mut().enumerate() {
            *s = sc.score(i, offs[j] as f64);
        }
        let gap = sc.gap_before(i);
        let can_jump = gap >= JUMP_MIN_GAP_MS;
        if can_jump {
            let mut cur = 0usize;
            for j in 0..k {
                if best[j] >= best[cur] {
                    cur = j;
                }
                prefix_max[j] = best[cur];
                prefix_arg[j] = cur;
            }
        }
        let tq0 = t_floor(sc.subs[i].0 as f64 * sc.scale + offs[0] as f64);
        let from_start = -DROP_PENALTY * i as f64 - JUMP_PENALTY;
        let row = &mut back[i * k..(i + 1) * k];
        let mut lim = 0usize;
        for j in 0..k {
            let (mut v, mut b) = (best[j], pack(i, j));
            if can_jump {
                // previous offset o' may be at most o + gap (decrease bounded by the pause)
                let max_prev = offs[j] as f64 + gap;
                while lim + 1 < k && (offs[lim + 1] as f64) <= max_prev {
                    lim += 1;
                }
                let jump = prefix_max[lim] - JUMP_PENALTY;
                if jump > v {
                    v = jump;
                    b = pack(i, prefix_arg[lim]);
                }
            }
            if allow_drops && i >= 2 {
                let t = (tq0 + j).min(tl - 1);
                if gv[t] > f64::MIN {
                    let d = gv[t] - DROP_PENALTY * (i - 1) as f64 - JUMP_PENALTY;
                    if d > v {
                        v = d;
                        b = go[t];
                    }
                }
            }
            if allow_drops && from_start > v {
                v = from_start;
                b = pack(0, 0);
            }
            new[j] = v + scores[j];
            row[j] = b;
        }
        std::mem::swap(&mut prev2, &mut best); // prev2 = B[i − 1]
        std::mem::swap(&mut best, &mut new); // best = B[i]
        row_max[i] = arg_max(&best);
    }
    // The last lines may be left out too.
    let (mut end, mut total) = (n - 1, row_max[n - 1].0);
    for (m, &(v, _)) in row_max.iter().enumerate().filter(|_| allow_drops) {
        let v = v - DROP_PENALTY * (n - 1 - m) as f64;
        if v > total {
            total = v;
            end = m;
        }
    }
    let mut path = vec![None; n];
    let (mut i, mut j) = (end, row_max[end].1);
    loop {
        path[i] = Some(j);
        let b = back[i * k + j];
        let origin = (b >> BACK_J_BITS) as usize;
        if origin == 0 {
            break;
        }
        i = origin - 1;
        j = (b & jmask) as usize;
    }
    (path, total)
}

/// Leaves out as few lines as possible: a left-out run keeps the lines that fit
/// next to its neighbours, and a run at either end or where the offset falls by
/// less than DROP_MIN_FALL_MS keeps all its lines (best split between the two
/// neighbouring offsets; they may overlap a little, as before).
fn settle_drops(sc: &Scorer, path: &mut [Option<i64>]) {
    let start = |i: usize| sc.subs[i].0 as f64 * sc.scale;
    let end = |i: usize| sc.subs[i].1 as f64 * sc.scale;
    let gap = crate::utils::MIN_GAP_MS as f64;
    for (a, b) in left_out_runs(path) {
        let (Some(o1), Some(o2)) = (a.checked_sub(1).and_then(|p| path[p]), path.get(b).copied().flatten())
        else {
            continue;
        };
        let (o1, o2) = (o1 as f64, o2 as f64);
        // Lines a..k at o1, k..l left out, l..b at o2: keep the most lines.
        let mut keep = (0usize, a, b); // nothing kept
        for k in a..=b {
            let prev_end = if k > a { end(k - 1) } else { end(a - 1) } + o1;
            for l in k..=b {
                let next_start = if l < b { start(l) } else { start(b) } + o2;
                if prev_end + gap > next_start {
                    continue;
                }
                let kept = (k - a) + (b - l);
                if kept > keep.0 {
                    keep = (kept, k, l);
                }
            }
        }
        let (_, k, l) = keep;
        for x in a..k {
            path[x] = Some(o1 as i64);
        }
        for x in l..b {
            path[x] = Some(o2 as i64);
        }
    }
    for (a, b) in left_out_runs(path) {
        let o1 = a.checked_sub(1).and_then(|p| path[p]);
        let o2 = path.get(b).copied().flatten();
        if let (Some(x), Some(y)) = (o1, o2) {
            if x - y >= DROP_MIN_FALL_MS {
                continue;
            }
        }
        let (Some(o1), Some(o2)) = (o1.or(o2), o2.or(o1)) else { continue };
        let split = (a..=b)
            .map(|k| {
                let s: f64 = (a..k).map(|x| sc.score(x, o1 as f64)).sum::<f64>()
                    + (k..b).map(|x| sc.score(x, o2 as f64)).sum::<f64>();
                (k, s)
            })
            .fold((a, f64::MIN), |acc, x| if x.1 > acc.1 { x } else { acc })
            .0;
        for x in a..split {
            path[x] = Some(o1);
        }
        for x in split..b {
            path[x] = Some(o2);
        }
    }
}

/// Segments (a, b, offset) of a path; left-out lines join the segment before them.
fn path_segments(path: &[Option<i64>]) -> Vec<(usize, usize, i64)> {
    let mut segs: Vec<(usize, usize, i64)> = Vec::new();
    for (i, o) in path.iter().enumerate() {
        match (o, segs.last_mut()) {
            (Some(o), Some(last)) if last.2 != *o => segs.push((i, i + 1, *o)),
            (_, Some(last)) => last.1 = i + 1,
            (Some(o), None) => segs.push((i, i + 1, *o)),
            (None, None) => segs.push((i, i + 1, 0)),
        }
    }
    segs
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
    let to_ms = |raw: Vec<Option<usize>>| -> Vec<Option<i64>> { raw.iter().map(|o| o.map(|j| offs[j])).collect() };
    // Both DPs at once (separate threads): the plain one is used when the other
    // finds no cut scene, exactly as before; lines that DP leaves out around small
    // jumps are only put back by a best split, which may overlap.
    let ((raw, mut total), plain) = std::thread::scope(|s| {
        let plain = s.spawn(|| dp_path(&sc, &offs, false));
        (dp_path(&sc, &offs, true), plain.join().unwrap())
    });
    let mut path = to_ms(raw);
    settle_drops(&sc, &mut path);
    if path.iter().all(Option::is_some) {
        path = to_ms(plain.0);
        total = plain.1;
    }
    let skip: Vec<bool> = path.iter().map(Option::is_none).collect();
    let mut segs = path_segments(&path);

    // Best single offset over a range of subtitles (left-out lines not counted),
    // among offsets in [lo, hi].
    let best_single = |a: usize, b: usize, lo: i64, hi: i64| -> (i64, f64) {
        offs.iter()
            .filter(|&&o| o >= lo && o <= hi)
            .map(|&o| (o, (a..b).filter(|&i| !skip[i]).map(|i| sc.score(i, o as f64)).sum::<f64>()))
            .fold((base, f64::MIN), |acc, x| if x.1 > acc.1 { x } else { acc })
    };
    // `base` is already the best single offset of this scale (±300 s search), so
    // only its neighbourhood is scored; the whole range took as long as the DP.
    // Every line counts here: a single offset leaves nothing out.
    let single = offs
        .iter()
        .filter(|&&o| (o - base).abs() <= 2_000)
        .map(|&o| (0..subs.len()).map(|i| sc.score(i, o as f64)).sum::<f64>())
        .fold(f64::MIN, f64::max);

    // Merge tiny segments (< 20 kept lines) and near-equal neighbours (< 0.5 s),
    // but never across left-out lines: those mark a cut scene.
    let hard = |at: usize| skip[at - 1];
    loop {
        let mut merged = false;
        for i in 0..segs.len() {
            if segs.len() < 2 {
                break;
            }
            let (a, b, o) = segs[i];
            let prev = i.checked_sub(1).filter(|_| !hard(a));
            let next = (i + 1 < segs.len()).then_some(i + 1).filter(|_| !hard(b));
            let j = match (prev, next) {
                (Some(p), Some(n)) => {
                    if (segs[p].2 - o).abs() <= (segs[n].2 - o).abs() { p } else { n }
                }
                (Some(p), None) => p,
                (None, Some(n)) => n,
                (None, None) => continue,
            };
            let kept = (a..b).filter(|&x| !skip[x]).count();
            if kept < 20 || (segs[j].2 - o).abs() < 500 {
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
    // Merging moved offsets: check again which lines still have no place.
    for &(a, b, o) in &segs {
        for x in a..b {
            path[x] = (!skip[x]).then_some(o);
        }
    }
    settle_drops(&sc, &mut path);
    let skip: Vec<bool> = path.iter().map(Option::is_none).collect();
    let segs = path_segments(&path);
    if segs.len() < 2 {
        return None;
    }

    let segments: Vec<PiecewiseSegment> = segs
        .iter()
        .map(|&(a, b, o)| {
            let off = sc.refine(a, b, o, &skip);
            let ratio =
                anchor_hit_ratio(subs, a..b, sp, &skip, |i| subs[i].0 as f64 * scale + off as f64);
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
    let match_ratio = anchor_hit_ratio(subs, 0..subs.len(), sp, &skip, |i| {
        let seg = segments.iter().find(|s| i < s.sub_end_idx).unwrap_or(segments.last().unwrap());
        subs[i].0 as f64 * scale + seg.offset_ms as f64
    });
    let n = segments.len();
    Some((
        PiecewiseResult {
            segments,
            match_ratio,
            num_discontinuities: n - 1,
            dropped: left_out_runs(&path),
        },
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

/// Applies a piecewise result. Left-out lines (`result.dropped`, scenes the video
/// does not have) are removed when `remove_dropped`; otherwise they move with the
/// part before them and overlap the next one (QC flags them). Keeps at least
/// `min_gap` ms where a part boundary moved lines closer (only the last line
/// before each boundary is shortened). Returns the number of removed lines.
pub fn apply_piecewise(
    entries: &mut Vec<crate::utils::SubtitleEntry>,
    result: &PiecewiseResult,
    remove_dropped: bool,
    min_gap: u64,
) -> usize {
    crate::utils::apply_piecewise_result(entries, result);
    let mut bounds: Vec<usize> = result.segments.iter().skip(1).map(|s| s.sub_start_idx).collect();
    let mut removed = 0;
    if remove_dropped {
        let len = entries.len();
        let mut runs: Vec<(usize, usize)> = result
            .dropped
            .iter()
            .map(|&(a, b)| (a.min(len), b.min(len)))
            .filter(|(a, b)| a < b)
            .collect();
        runs.sort_unstable();
        for i in bounds.iter_mut() {
            *i -= runs.iter().filter(|r| r.1 <= *i).map(|r| r.1 - r.0).sum::<usize>();
        }
        for &(a, b) in runs.iter().rev() {
            entries.drain(a..b);
            removed += b - a;
        }
        if removed > 0 {
            for (k, e) in entries.iter_mut().enumerate() {
                e.index = k as u32 + 1;
            }
        }
    }
    for i in bounds {
        if i == 0 || i >= entries.len() {
            continue;
        }
        let next_start = entries[i].start_ms;
        let prev = &mut entries[i - 1];
        if prev.end_ms + min_gap > next_start {
            prev.end_ms = next_start.saturating_sub(min_gap).max(prev.start_ms + 1);
        }
    }
    removed
}

/// Where the parts of a piecewise result start in the video. `base` = the lines Find
/// saw (before the result was applied).
pub fn part_starts(base: &[crate::utils::SubtitleEntry], result: &PiecewiseResult) -> Vec<u64> {
    result
        .segments
        .iter()
        .filter_map(|s| {
            let e = base.get(s.sub_start_idx)?;
            Some(((e.start_ms as f64 * s.scale) as i64 + s.offset_ms).max(0) as u64)
        })
        .collect()
}

/// How many spots `check_spots` gives.
pub const CHECK_SPOTS: usize = 6;

/// Lines worth a look to judge a sync: always `CHECK_SPOTS` of them (fewer only for a
/// shorter subtitle, more only when it has more parts), spread over the video, at least
/// one in every part (`parts` = start times from `part_starts`, empty = one part).
/// Lines after a pause are preferred, there it is easy to hear whether the text comes
/// on time. Returns line indices in order of time.
pub fn check_spots(entries: &[crate::utils::SubtitleEntry], parts: &[u64]) -> Vec<usize> {
    const PAUSE_MS: u64 = 1500;
    let mut lines: Vec<usize> = (0..entries.len()).filter(|&i| entries[i].end_ms > entries[i].start_ms).collect();
    lines.sort_by_key(|&i| entries[i].start_ms);
    let start = |k: usize| entries[lines[k]].start_ms;
    let Some(last) = lines.len().checked_sub(1) else { return Vec::new() };
    let (first, last) = (start(0), start(last));
    let mut bounds: Vec<u64> = parts.iter().copied().filter(|&p| p > first && p <= last).collect();
    bounds.insert(0, first);
    bounds.push(last + 1);
    bounds.sort_unstable();
    bounds.dedup();

    // One spot per part, the rest where the most time is left for each
    let lengths: Vec<f64> = bounds.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let mut counts = vec![1usize; lengths.len()];
    for _ in lengths.len()..CHECK_SPOTS {
        let share = |i: usize| lengths[i] / counts[i] as f64;
        let widest = (0..lengths.len()).max_by(|&a, &b| share(a).total_cmp(&share(b))).unwrap_or(0);
        counts[widest] += 1;
    }

    let mut spots: Vec<usize> = Vec::new();
    for (i, &n) in counts.iter().enumerate() {
        let step = lengths[i] / n as f64;
        for k in 0..n {
            let a = bounds[i] as f64 + step * k as f64;
            let middle = a + step / 2.0;
            let best = (0..lines.len())
                .filter(|&l| start(l) as f64 >= a && (start(l) as f64) < a + step)
                .min_by_key(|&l| {
                    let pause = l == 0 || entries[lines[l - 1]].end_ms + PAUSE_MS <= start(l);
                    (!pause, (start(l) as f64 - middle).abs() as u64)
                });
            spots.extend(best);
        }
    }
    // A long stretch without lines leaves its spot empty: use the line farthest from
    // the others instead
    while spots.len() < CHECK_SPOTS.min(lines.len()) {
        let distance = |l: usize| spots.iter().map(|&s| start(s).abs_diff(start(l))).min().unwrap_or(0);
        let Some(far) = (0..lines.len()).filter(|l| !spots.contains(l)).max_by_key(|&l| distance(l)) else { break };
        spots.push(far);
    }
    spots.sort_unstable();
    spots.into_iter().map(|l| lines[l]).collect()
}

/// How the lines around a line fit the speech, see `local_fit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// Not enough speech (or too much noise) to tell.
    Unsure,
    Good,
    Off,
}

/// Whether the subtitle fits the speech, separately for each line: the same score as the
/// search, over the lines within a minute. A single line says nothing (its start is often
/// a second away from detected speech in a perfect subtitle), a minute of them does.
///
/// Measured on a well-synced film (Unforgiven, 1067 lines): 0 % marked `Off`; with lines
/// 400–700 moved by ±2 s or 5 s, 95 % of those and none of the others.
pub fn local_fit(subs: &SubTimes, sp: &SpeechMap) -> Vec<Fit> {
    const HALF_WINDOW_MS: u64 = 60_000;
    const RANGE_MS: i64 = 10_000;
    const STEP_MS: i64 = 200;
    /// Shifts that count as "in place": the score prefers lines ≈ 0.6 s early.
    const IN_PLACE_MS: std::ops::RangeInclusive<i64> = -1000..=400;
    /// Another shift must be better by this much (seconds of coverage).
    const MARGIN: f64 = 3.0;
    /// Weakest best score that says anything.
    const MIN_SCORE: f64 = 4.0;
    /// Score in place per second of text: below the first the lines fit nowhere near
    /// here, below the second it is not clear.
    const BAD_QUALITY: f64 = 0.05;
    const GOOD_QUALITY: f64 = 0.12;
    /// Shorter runs of `Off` are noise.
    const MIN_RUN: usize = 3;

    let mut order: Vec<usize> = (0..subs.len()).collect();
    order.sort_by_key(|&i| subs[i].0);
    let sorted: Vec<(u64, u64)> = order.iter().map(|&i| (subs[i].0, subs[i].1.max(subs[i].0))).collect();
    let n = sorted.len();
    let scorer = Scorer::new(&sorted, sp, 1.0);

    // Best score of every line's window, in place and anywhere
    let mut windows = Vec::with_capacity(n);
    let (mut a, mut b) = (0, 0);
    for &(start, _) in &sorted {
        while sorted[a].0 + HALF_WINDOW_MS < start {
            a += 1;
        }
        while b < n && sorted[b].0 <= start + HALF_WINDOW_MS {
            b += 1;
        }
        windows.push((a, b));
    }
    let mut in_place = vec![f64::MIN; n];
    let mut anywhere = vec![f64::MIN; n];
    let mut sums = vec![0.0; n + 1];
    for off in (-RANGE_MS..=RANGE_MS).step_by(STEP_MS as usize) {
        for i in 0..n {
            sums[i + 1] = sums[i] + scorer.score(i, off as f64);
        }
        for (i, &(a, b)) in windows.iter().enumerate() {
            let score = sums[b] - sums[a];
            anywhere[i] = anywhere[i].max(score);
            if IN_PLACE_MS.contains(&off) {
                in_place[i] = in_place[i].max(score);
            }
        }
    }
    let mut text = vec![0.0; n + 1];
    for (i, &(start, end)) in sorted.iter().enumerate() {
        text[i + 1] = text[i] + (end - start) as f64 / 1000.0;
    }
    let mut fit: Vec<Fit> = (0..n)
        .map(|i| {
            let (a, b) = windows[i];
            let quality = in_place[i] / (text[b] - text[a]).max(0.001);
            if anywhere[i] >= MIN_SCORE && anywhere[i] - in_place[i] > MARGIN || quality < BAD_QUALITY {
                Fit::Off
            } else if quality < GOOD_QUALITY {
                Fit::Unsure
            } else {
                Fit::Good
            }
        })
        .collect();
    for run in fit.chunk_by_mut(|a, b| a == b) {
        if run[0] == Fit::Off && run.len() < MIN_RUN {
            run.fill(Fit::Unsure);
        }
    }
    let mut out = vec![Fit::Unsure; n];
    for (k, &i) in order.iter().enumerate() {
        out[i] = fit[k];
    }
    out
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

    fn entries_of(subs: &[(u64, u64)]) -> Vec<crate::utils::SubtitleEntry> {
        subs.iter()
            .enumerate()
            .map(|(i, &(s, e))| crate::utils::SubtitleEntry {
                index: i as u32 + 1,
                start_ms: s,
                end_ms: e,
                text: format!("line {i}"),
            })
            .collect()
    }

    #[test]
    fn check_spots_cover_every_part() {
        let entries = entries_of(&make_subs(500));
        let spots = check_spots(&entries, &[]);
        assert_eq!(spots.len(), CHECK_SPOTS, "{spots:?}");
        // After a pause, wherever the window has such a line
        for &i in &spots {
            assert!(entries[i].start_ms - entries[i - 1].end_ms >= 1500, "line {i}");
        }
        // A short last part still gets its own spot
        let last_part = entries[490].start_ms;
        let spots = check_spots(&entries, &[entries[0].start_ms, last_part]);
        assert!(spots.iter().any(|&i| i >= 490) && spots.len() == CHECK_SPOTS, "{spots:?}");
        // More parts than spots: one in each
        let starts: Vec<u64> = (0..8).map(|k| entries[k * 60].start_ms).collect();
        assert_eq!(check_spots(&entries, &starts).len(), 8);
        // A stretch without lines does not cost a spot
        let mut gap = make_subs(60);
        for l in &mut gap[30..] {
            l.0 += 1_800_000;
            l.1 += 1_800_000;
        }
        assert_eq!(check_spots(&entries_of(&gap), &[]).len(), CHECK_SPOTS);
        // Nothing to check, or only lines without a time
        assert!(check_spots(&[], &[]).is_empty());
        assert!(check_spots(&entries_of(&[(0, 0), (0, 0)]), &[]).is_empty());
        assert_eq!(check_spots(&entries_of(&[(1000, 2000)]), &[]), vec![0]);
    }

    #[test]
    fn local_fit_finds_the_wrong_part() {
        let subs = make_subs(600);
        let sp = SpeechMap::new(&speech(&subs, 1.0, |_| 0)).unwrap();
        assert!(local_fit(&subs, &sp).iter().all(|&f| f == Fit::Good));
        let mut moved = subs.clone();
        for l in &mut moved[200..400] {
            l.0 += 3000;
            l.1 += 3000;
        }
        let fit = local_fit(&moved, &sp);
        let off = |r: std::ops::Range<usize>| fit[r].iter().filter(|&&f| f == Fit::Off).count();
        assert!(off(230..370) == 140, "{}", off(230..370));
        assert_eq!(off(0..170) + off(430..600), 0);
        assert!(local_fit(&[], &sp).is_empty());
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
            result: PiecewiseResult { segments: Vec::new(), match_ratio: m, num_discontinuities: 1, dropped: Vec::new() },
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
        let seg = |a, b| PiecewiseSegment {
            sub_start_idx: a, sub_end_idx: b, offset_ms: 0, scale: 1.0,
            fps_label: String::new(), match_ratio: 0.0,
        };
        let r = PiecewiseResult {
            segments: vec![seg(0, 1), seg(1, 2)], match_ratio: 0.0, num_discontinuities: 1, dropped: Vec::new(),
        };
        let mut v = vec![e(0, 1000), e(1050, 2000)];
        assert_eq!(apply_piecewise(&mut v, &r, true, 80), 0);
        assert_eq!(v[0].end_ms, 970);

        // Left-out lines 1–2 at the end of the first part: removed, and the
        // boundary check then applies to line 0 and the former line 3.
        let r = PiecewiseResult {
            segments: vec![seg(0, 3), seg(3, 4)], match_ratio: 0.0, num_discontinuities: 1, dropped: vec![(1, 3)],
        };
        let mut v = vec![e(0, 1000), e(1100, 1500), e(1600, 1900), e(1020, 2000)];
        assert_eq!(apply_piecewise(&mut v, &r.clone(), false, 80), 0);
        assert_eq!(v.len(), 4);
        let mut v = vec![e(0, 1000), e(1100, 1500), e(1600, 1900), e(1020, 2000)];
        assert_eq!(apply_piecewise(&mut v, &r, true, 80), 2);
        assert_eq!(v.iter().map(|x| (x.start_ms, x.end_ms)).collect::<Vec<_>>(), vec![(0, 940), (1020, 2000)]);
    }

    #[test]
    fn leaves_out_lines_of_cut_scenes() {
        // Subtitle for a longer version: the video lacks two scenes with dialogue
        // (lines 120–135 and 260–279). Without leaving lines out, the offset could
        // not fall by more than a pause and the DP invented wrong parts.
        let subs = make_subs(400);
        let cut1 = (subs[136].0 - subs[120].0) as i64;
        let cut2 = (subs[280].0 - subs[260].0) as i64;
        let off = |i: usize| -> i64 {
            2_000 - if i >= 136 { cut1 } else { 0 } - if i >= 280 { cut2 } else { 0 }
        };
        let vad: Vec<VadSegment> = speech(&subs, 1.0, off)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !(120..136).contains(i) && !(260..280).contains(i))
            .map(|(_, v)| v)
            .collect();
        let sp = SpeechMap::new(&vad).unwrap();
        let g = find_offset(&subs, &sp).unwrap();
        let pw = find_piecewise(&subs, &sp, &g, None).unwrap();
        let r = &pw.result;
        assert_eq!(r.dropped.len(), 2, "{:?} {:?} cut {cut1} {cut2}", r.dropped, r.segments);
        // Lines that still fit next to the cut may stay; most of each scene goes.
        for (&(a, b), (ca, cb)) in r.dropped.iter().zip([(120, 136), (260, 280)]) {
            assert!(a >= ca && b == cb && b - a >= (cb - ca) / 2, "{:?}", r.dropped);
        }
        for s in &r.segments {
            let want = off(s.sub_end_idx - 1) + 100;
            assert!((s.offset_ms - want).abs() <= 100, "{:?}", r.segments);
        }
        assert!(r.segments.iter().any(|s| s.sub_start_idx == 136));
        assert!(r.segments.iter().any(|s| s.sub_start_idx == 280));
    }

    #[test]
    fn act_breaks_leave_nothing_out() {
        let subs = make_subs(400);
        let sp = SpeechMap::new(&speech(&subs, 1.0, |i| 1_000 - 2_500 * (i / 100) as i64)).unwrap();
        let g = find_offset(&subs, &sp).unwrap();
        assert!(find_piecewise(&subs, &sp, &g, None).unwrap().result.dropped.is_empty());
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
        let t_fit = std::time::Instant::now();
        let fit = local_fit(&subs, &sp);
        let share = |f: Fit| fit.iter().filter(|&&x| x == f).count() * 100 / fit.len().max(1);
        println!("fit as it is: good {}%, off {}%, unsure {}% ({:.0} ms)", share(Fit::Good), share(Fit::Off),
            share(Fit::Unsure), t_fit.elapsed().as_secs_f64() * 1000.0);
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
            let r = &pw.result;
            let n: usize = r.dropped.iter().map(|d| d.1 - d.0).sum();
            println!("dropped: {n} lines {:?}", r.dropped);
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
                apply_piecewise(&mut entries, r, true, MIN_GAP_MS);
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

