//! Average linkage that reaches the same merges without re-averaging every
//! pair of groups on every step.
//!
//! The first implementation recomputed each pair's average from its members
//! on every merge. Its cost grows with the cube of the founding rows, and under
//! the pass's work budget it refused a meeting at roughly 255 of them — twenty
//! to twenty-five minutes of meeting — which is also why the live window was
//! capped below that.
//!
//! This one keeps each block's sum and absolute sum (and, when founding gates
//! on a second matrix, that matrix's exact integer sum; see [`Gate`]), folds
//! them together in one sweep when two groups join, and caches per row an
//! upper bound on the best average that row can offer. A step reads the cached
//! bounds, refreshes only rows that could hold the winner, and averages members
//! only for pairs whose bounds reach the winner's value.
//!
//! # Why it still averages members at all
//!
//! The decisions must be the old ones exactly, ties included. The old code
//! averaged a block in f32, member by member in merge-history order, and that
//! rounding is what broke exact ties between groups of different sizes. A
//! faithful f64 sum does not reproduce it: on inputs drawn from a handful of
//! repeated values, 2.6–6.5% of prototype runs ended with different labels. So the
//! f64 mean is only an estimate with a proven error bound
//! ([`ROUNDING_PER_MAGNITUDE`]), and whenever that bound leaves the winner,
//! a rival or the threshold undecided, the pair is averaged the old way.

use super::{AttributionWork, ATTRIBUTION_LIMIT, MAX_ATTRIBUTION_ROWS};

/// How far the old f32 average of a block can sit from the block's exact
/// mean, per unit of the block's absolute sum.
///
/// Summing `m` terms left to right in f32 errs by at most `γ(m−1)·Σ|x|`
/// (Higham, *Accuracy and Stability of Numerical Algorithms*, eq. 4.4), with
/// `γ(k) = k·u / (1 − k·u)` and `u = 2⁻²⁴`, and the division by `m` rounds
/// once more. For the average that comes to at most `(64/63)·u·Σ|x|` while
/// `m ≤ 2¹⁸`. The f64 sums kept here are exact to about `2⁻³⁵` relative, so
/// 1.03 covers them and the arithmetic that applies the bound.
const ROUNDING_PER_MAGNITUDE: f64 = 1.03 / 16_777_216.0;

/// A quotient that underflows loses absolute rather than relative precision,
/// at most half of f32's smallest subnormal, 2⁻¹⁴⁹; this allows all of it.
const UNDERFLOW_SLACK: f64 = 1.401_298_464_324_817e-45;

/// Largest entry a bounded block may hold. 2¹⁸ terms this size cannot
/// overflow an f32 sum; a block holding a larger entry or `+inf` is averaged
/// exactly whenever it could matter, never bounded.
const BOUNDED_MAGNITUDE: f32 = 1.0e30;

// Two groups hold at most `n²/4` row pairs, and the bound above assumes 2¹⁸.
const _: () = assert!(MAX_ATTRIBUTION_ROWS <= 1_024);

const NO_PARTNER: usize = usize::MAX;

/// Similarities between two groups, in the direction the old scan read them:
/// rows of the earlier group against rows of the later one.
#[derive(Clone, Copy)]
struct Block {
    /// NaN once the block holds a cannot-link pair, a `-inf` or a NaN. The
    /// old scan skipped such a pair or averaged it to `-inf` or NaN, which
    /// never wins, so it is never merged.
    sum: f64,
    /// `+inf` once the block holds an entry too large to bound.
    magnitude: f64,
    /// The block's [`Gate`] scores in [`gate_units`]; unused without a gate.
    gate: i64,
}

/// A second score two groups must reach on average, over every pair of their rows, before
/// they may merge at all (LUM-0311). It is judged on the whole block, so one poor pair among
/// many no longer keeps two groups apart for good, as a `-inf` entry in the scores does.
#[derive(Clone, Copy)]
pub(super) struct Gate<'g> {
    pub matrix: &'g [Vec<f32>],
    pub floor: f32,
}

/// Gate scores are summed as integers, a millionth apart, so a block's sum is exact in
/// whatever order its rows joined — the reference sums them in another order and must
/// reach the same decisions. Clamped so `MAX_ATTRIBUTION_ROWS²/4` of them cannot overflow.
const GATE_SCALE: f64 = 1_048_576.0;
const GATE_LIMIT: i64 = 1 << 40;

/// One gate score in integer units; `None` for a score that is not a number at all.
pub(super) fn gate_units(x: f32) -> Option<i64> {
    if x.is_nan() {
        return None;
    }
    Some(((f64::from(x) * GATE_SCALE).round() as i64).clamp(-GATE_LIMIT, GATE_LIMIT))
}

/// The floor in the same units. A NaN floor admits nothing, as a NaN threshold does.
fn gate_floor_units(floor: f32) -> i64 {
    if floor.is_nan() {
        i64::MAX
    } else {
        gate_units(floor).expect("not NaN")
    }
}

/// What is known about the old average of one pair of groups.
enum Pair {
    /// Never merged.
    Barred,
    /// A pair of single rows averages to its own similarity exactly.
    Known(f32),
    /// The old average is at most this.
    AtMost(f64),
}

impl Pair {
    fn upper(&self) -> f64 {
        match *self {
            Pair::Barred => f64::NEG_INFINITY,
            Pair::Known(value) => f64::from(value),
            Pair::AtMost(upper) => upper,
        }
    }
}

/// Merge the globally best pair of groups while its average clears
/// `threshold`, exactly as re-averaging every pair on every step would.
///
/// Each step runs two passes. The first finds the pair with the greatest upper
/// bound and averages it exactly: the winner can be no lower, and when even
/// that bound misses the threshold the old scan would have stopped too. The
/// second repeats the old scan — rows in order, partners in order, replaced
/// only by a strictly greater average — over just the pairs whose bound
/// reaches that floor, so ties go to the earliest pair as they always did.
///
/// Work is charged per pair visited and per member pair averaged, so the
/// budget still tracks time. Cancellation is polled on entry, once per
/// constraint row and once per step, as before.
pub(super) fn average_linkage_matrix_cancellable(
    sim: &[Vec<f32>],
    threshold: f32,
    cannot_link: impl Fn(usize, usize) -> bool,
    work: &mut AttributionWork<'_>,
) -> Result<Vec<usize>, String> {
    average_linkage_gated_cancellable(sim, threshold, cannot_link, None, work)
}

/// [`average_linkage_matrix_cancellable`], where a pair of groups may merge only while the
/// average of `gate` over their rows also reaches its floor.
pub(super) fn average_linkage_gated_cancellable(
    sim: &[Vec<f32>],
    threshold: f32,
    cannot_link: impl Fn(usize, usize) -> bool,
    gate: Option<Gate<'_>>,
    work: &mut AttributionWork<'_>,
) -> Result<Vec<usize>, String> {
    let n = sim.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    work.spend(0)?;
    work.spend(n.saturating_mul(n))?;
    if n > MAX_ATTRIBUTION_ROWS
        || sim.iter().any(|row| row.len() != n)
        || gate.is_some_and(|g| g.matrix.len() != n || g.matrix.iter().any(|row| row.len() != n))
    {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    let mut linkage = Linkage::seed(sim, cannot_link, gate, work)?;
    loop {
        work.spend(0)?;
        let Some(top) = linkage.top_row(work)? else {
            break;
        };
        // A NaN threshold admits nothing: the old `best >= threshold` never held.
        if threshold.is_nan() || linkage.row_bound[top] < f64::from(threshold) {
            break;
        }
        let partner = linkage.row_partner[top];
        let first = match linkage.pair(top, partner) {
            Pair::Known(value) => value,
            Pair::AtMost(_) => linkage.evaluate(top, partner, work)?,
            Pair::Barred => f32::NAN,
        };
        let floor = if first >= threshold {
            f64::from(first)
        } else {
            f64::from(threshold)
        };
        let Some((a, b)) = linkage.select(floor, (top, partner, first), work)? else {
            break;
        };
        linkage.merge(a, b, work)?;
    }
    Ok(linkage.labels())
}

struct Linkage<'s> {
    sim: &'s [Vec<f32>],
    n: usize,
    /// `n × n`, indexed by each group's first row, which is also its lowest.
    blocks: Vec<Block>,
    /// Members in merge-history order: the order the old average summed them.
    members: Vec<Vec<usize>>,
    /// Groups still standing, lowest first — the old scan's order.
    live: Vec<usize>,
    /// At least the upper bound of every pair a row still leads.
    row_bound: Vec<f64>,
    /// The partner that set `row_bound`; the bound is exact while that pair
    /// still has it.
    row_partner: Vec<usize>,
    /// The gate's floor in [`gate_units`], when there is a gate.
    gate_floor: Option<i64>,
}

impl<'s> Linkage<'s> {
    fn seed(
        sim: &'s [Vec<f32>],
        cannot_link: impl Fn(usize, usize) -> bool,
        gate: Option<Gate<'_>>,
        work: &mut AttributionWork<'_>,
    ) -> Result<Self, String> {
        let n = sim.len();
        let mut blocks = vec![
            Block {
                sum: 0.0,
                magnitude: 0.0,
                gate: 0,
            };
            n * n
        ];
        for (i, row) in blocks.chunks_mut(n).enumerate() {
            work.spend(0)?;
            for (j, block) in row.iter_mut().enumerate() {
                if i != j && cannot_link(i, j) {
                    block.sum = f64::NAN;
                }
                if let Some(gate) = gate {
                    // A gate score that is not a number bars its pair, as a NaN score does.
                    match gate_units(gate.matrix[i][j]) {
                        Some(units) => block.gate = units,
                        None => block.sum = f64::NAN,
                    }
                }
            }
        }
        let mut linkage = Self {
            sim,
            n,
            blocks,
            members: (0..n).map(|i| vec![i]).collect(),
            live: (0..n).collect(),
            row_bound: vec![f64::NEG_INFINITY; n],
            row_partner: vec![NO_PARTNER; n],
            gate_floor: gate.map(|g| gate_floor_units(g.floor)),
        };
        for (i, row) in sim.iter().enumerate() {
            work.spend(n)?;
            for (j, &x) in row.iter().enumerate() {
                let block = &mut linkage.blocks[i * n + j];
                if i == j || x.is_nan() || x == f32::NEG_INFINITY {
                    block.sum = f64::NAN;
                } else if block.sum.is_nan() {
                    continue;
                } else if x.abs() <= BOUNDED_MAGNITUDE {
                    block.sum = f64::from(x);
                    block.magnitude = f64::from(x.abs());
                } else {
                    block.magnitude = f64::INFINITY;
                }
            }
            linkage.refresh_row(i);
        }
        Ok(linkage)
    }

    fn pair(&self, a: usize, b: usize) -> Pair {
        let block = self.blocks[a * self.n + b];
        if block.sum.is_nan() {
            return Pair::Barred;
        }
        if let Some(floor) = self.gate_floor {
            let size = (self.members[a].len() * self.members[b].len()) as i64;
            if block.gate < floor.saturating_mul(size) {
                return Pair::Barred;
            }
        }
        if block.magnitude == f64::INFINITY {
            return Pair::AtMost(f64::INFINITY);
        }
        let size = self.members[a].len() * self.members[b].len();
        if size == 1 {
            return Pair::Known(block.sum as f32);
        }
        Pair::AtMost(
            block.sum / size as f64 + block.magnitude * ROUNDING_PER_MAGNITUDE + UNDERFLOW_SLACK,
        )
    }

    /// The old average, by the old arithmetic: f32, left to right, members in
    /// merge-history order.
    fn evaluate(&self, a: usize, b: usize, work: &mut AttributionWork<'_>) -> Result<f32, String> {
        let (left, right) = (&self.members[a], &self.members[b]);
        work.spend(left.len() * right.len())?;
        let mut acc = 0.0f32;
        for &i in left {
            for &j in right {
                acc += self.sim[i][j];
            }
        }
        Ok(acc / (left.len() * right.len()) as f32)
    }

    fn attained(&self, a: usize) -> bool {
        let b = self.row_partner[a];
        b != NO_PARTNER
            && !self.members[b].is_empty()
            && self.pair(a, b).upper() == self.row_bound[a]
    }

    /// The later groups a row pairs with, in scan order.
    fn partners(&self, a: usize) -> &[usize] {
        &self.live[self.live.partition_point(|&t| t <= a)..]
    }

    /// Recompute one row's bound over every pair it still leads.
    fn refresh_row(&mut self, a: usize) {
        let (mut bound, mut partner) = (f64::NEG_INFINITY, NO_PARTNER);
        for &b in self.partners(a) {
            let upper = self.pair(a, b).upper();
            if upper > bound {
                (bound, partner) = (upper, b);
            }
        }
        self.row_bound[a] = bound;
        self.row_partner[a] = partner;
    }

    /// The row with the highest cached bound, refreshed until that bound
    /// belongs to a pair that still has it — so the pair it names has the
    /// greatest upper bound of all. `None` when no pair may merge.
    fn top_row(&mut self, work: &mut AttributionWork<'_>) -> Result<Option<usize>, String> {
        loop {
            work.spend(self.live.len())?;
            let mut top = self.live[0];
            for &a in &self.live[1..] {
                if self.row_bound[a] > self.row_bound[top] {
                    top = a;
                }
            }
            if self.row_bound[top] == f64::NEG_INFINITY {
                return Ok(None);
            }
            if self.attained(top) {
                return Ok(Some(top));
            }
            let pairs = self.partners(top).len();
            if pairs > 0 {
                work.spend(pairs)?;
            }
            self.refresh_row(top);
        }
    }

    /// The old scan's choice among the pairs that could reach `floor`, or
    /// `None` when none does. `known` is a pair already averaged this step.
    fn select(
        &mut self,
        floor: f64,
        known: (usize, usize, f32),
        work: &mut AttributionWork<'_>,
    ) -> Result<Option<(usize, usize)>, String> {
        work.spend(self.live.len())?;
        let mut best: Option<(f32, usize, usize)> = None;
        for (at, &a) in self.live.iter().enumerate() {
            let partners = &self.live[at + 1..];
            let beat = best.map_or(f32::NEG_INFINITY, |(value, ..)| value);
            if partners.is_empty()
                || self.row_bound[a] < floor
                || self.row_bound[a] <= f64::from(beat)
            {
                continue;
            }
            work.spend(partners.len())?;
            let (mut bound, mut partner) = (f64::NEG_INFINITY, NO_PARTNER);
            for &b in partners {
                let pair = self.pair(a, b);
                let upper = pair.upper();
                if upper > bound {
                    (bound, partner) = (upper, b);
                }
                let beat = best.map_or(f32::NEG_INFINITY, |(value, ..)| value);
                if upper < floor || upper <= f64::from(beat) {
                    continue;
                }
                let value = match pair {
                    Pair::Barred => continue,
                    Pair::Known(value) => value,
                    Pair::AtMost(_) if (a, b) == (known.0, known.1) => known.2,
                    Pair::AtMost(_) => self.evaluate(a, b, work)?,
                };
                if value > beat && f64::from(value) >= floor {
                    best = Some((value, a, b));
                }
            }
            self.row_bound[a] = bound;
            self.row_partner[a] = partner;
        }
        Ok(best.map(|(_, a, b)| (a, b)))
    }

    /// Fold `b` into `a` (`a < b`), as the old `members.remove(b)` did.
    fn merge(&mut self, a: usize, b: usize, work: &mut AttributionWork<'_>) -> Result<(), String> {
        if let Ok(at) = self.live.binary_search(&b) {
            self.live.remove(at);
        }
        let moved = std::mem::take(&mut self.members[b]);
        self.members[a].extend(moved);
        work.spend(self.live.len())?;
        let n = self.n;
        let (mut bound, mut partner) = (f64::NEG_INFINITY, NO_PARTNER);
        for &t in &self.live {
            if t == a {
                continue;
            }
            for (from, into) in [(b * n + t, a * n + t), (t * n + b, t * n + a)] {
                let moved = self.blocks[from];
                let block = &mut self.blocks[into];
                block.sum += moved.sum;
                block.magnitude += moved.magnitude;
                block.gate += moved.gate;
            }
            if t > a {
                let upper = self.pair(a, t).upper();
                if upper > bound {
                    (bound, partner) = (upper, t);
                }
            } else {
                // Row `t` lost its pair with `b` and its pair with `a` moved.
                // Keep its bound an upper bound; a fall is found when the row
                // is next consulted.
                let upper = self.pair(t, a).upper();
                if upper > f64::NEG_INFINITY && upper >= self.row_bound[t] {
                    self.row_bound[t] = upper;
                    self.row_partner[t] = a;
                }
            }
        }
        self.row_bound[a] = bound;
        self.row_partner[a] = partner;
        Ok(())
    }

    fn labels(&self) -> Vec<usize> {
        let mut labels = vec![0usize; self.n];
        for (label, &group) in self.live.iter().enumerate() {
            for &i in &self.members[group] {
                labels[i] = label;
            }
        }
        labels
    }
}
