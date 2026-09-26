//! The linkage must make exactly the decisions of the implementation it
//! replaced, for every input. That implementation is kept here as the
//! definition of the answer, and the replacement is compared with it on the
//! inputs most likely to separate them: exact ties, holes, constraints,
//! asymmetric matrices and values that overflow an f32 sum.

use super::*;

/// The implementation `linkage` replaced, unchanged: every pair of groups
/// re-averaged from its members on every merge.
fn reference(
    sim: &[Vec<f32>],
    threshold: f32,
    cannot_link: impl Fn(usize, usize) -> bool,
    work: &mut AttributionWork<'_>,
) -> Result<Vec<usize>, String> {
    let n = sim.len();
    if n == 0 {
        return Ok(Vec::new());
    }
    work.spend(0)?;
    work.spend(n.saturating_mul(n))?;
    if n > MAX_ATTRIBUTION_ROWS || sim.iter().any(|row| row.len() != n) {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    let mut blocked = vec![vec![false; n]; n];
    for (i, row) in blocked.iter_mut().enumerate() {
        work.spend(0)?;
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = i != j && cannot_link(i, j);
        }
    }
    let mut members: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    loop {
        work.spend(0)?;
        let mut best = f32::NEG_INFINITY;
        let mut pair = None;
        for a in 0..members.len() {
            for b in (a + 1)..members.len() {
                work.spend(
                    members[a]
                        .len()
                        .saturating_mul(members[b].len())
                        .saturating_mul(2),
                )?;
                if members[a]
                    .iter()
                    .any(|&i| members[b].iter().any(|&j| blocked[i][j]))
                {
                    continue;
                }
                let mut acc = 0.0f32;
                for &i in &members[a] {
                    for &j in &members[b] {
                        acc += sim[i][j];
                    }
                }
                let avg = acc / (members[a].len() * members[b].len()) as f32;
                if avg > best {
                    best = avg;
                    pair = Some((a, b));
                }
            }
        }
        match pair {
            Some((a, b)) if best >= threshold => {
                let moved = members.remove(b);
                members[a].extend(moved);
            }
            _ => break,
        }
    }
    let mut labels = vec![0usize; n];
    for (c, mem) in members.iter().enumerate() {
        for &i in mem {
            labels[i] = c;
        }
    }
    Ok(labels)
}

fn never() -> bool {
    false
}

/// The reference's cost is the point of the replacement, so it is not held to
/// the replacement's budget when it defines an answer.
fn unlimited() -> AttributionWork<'static> {
    AttributionWork {
        remaining: usize::MAX,
        cancelled: &never,
        until_poll: 256,
    }
}

/// xorshift64*: seeded and reproducible without a new dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    fn chance(&mut self, p: f32) -> bool {
        self.unit() < p
    }

    /// Roughly standard normal, from uniforms alone so every platform draws
    /// the same matrices.
    fn normal(&mut self) -> f32 {
        ((0..4).map(|_| self.unit()).sum::<f32>() - 2.0) * 1.732
    }

    fn pick<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len())]
    }
}

struct Case {
    sim: Vec<Vec<f32>>,
    cannot: Vec<Vec<bool>>,
    threshold: f32,
}

type Draw = fn(&mut Rng) -> Case;

fn matrix<T: Copy>(
    n: usize,
    symmetric: bool,
    mut entry: impl FnMut(usize, usize) -> T,
) -> Vec<Vec<T>> {
    let mut m: Vec<Vec<T>> = Vec::with_capacity(n);
    for i in 0..n {
        let row = (0..n)
            .map(|j| {
                if symmetric && j < i {
                    m[j][i]
                } else {
                    entry(i, j)
                }
            })
            .collect();
        m.push(row);
    }
    m
}

fn links(rng: &mut Rng, n: usize, p: f32, symmetric: bool) -> Vec<Vec<bool>> {
    matrix(n, symmetric, |_, _| rng.chance(p))
}

/// Continuous scores with implausible pairs pushed to `-inf`: the founding
/// matrix's shape, sometimes asymmetric.
fn uniform(rng: &mut Rng) -> Case {
    let n = rng.below(49);
    let symmetric = rng.chance(0.75);
    let sim = matrix(n, symmetric, |_, _| {
        if rng.chance(0.05) {
            f32::NEG_INFINITY
        } else {
            rng.unit() * 4.0 - 1.0
        }
    });
    Case {
        cannot: links(rng, n, 0.05, symmetric),
        threshold: rng.pick(&[f32::NEG_INFINITY, -1.0, 0.0, 0.5, 1.0, 1.25, 1.5, 2.0]),
        sim,
    }
}

/// A few repeated values, so groups of different sizes tie exactly and only
/// the old f32 rounding decides between them.
fn discrete(rng: &mut Rng) -> Case {
    const PALETTE: [f32; 5] = [0.1, 0.2, 0.3, 0.7, 1.1];
    let n = 1 + rng.below(40);
    let palette = &PALETTE[..2 + rng.below(4)];
    let sim = matrix(n, true, |_, _| rng.pick(palette));
    Case {
        cannot: links(rng, n, 0.03, true),
        threshold: rng.pick(&[0.1, 0.25, 0.5, 0.7, 0.9]),
        sim,
    }
}

fn all_equal(rng: &mut Rng) -> Case {
    let n = 1 + rng.below(40);
    let value = rng.pick(&[1.0f32, 0.7, 0.1, 1.1, -0.3, 2.5, 0.0]);
    let p = rng.pick(&[0.0, 0.05]);
    Case {
        sim: vec![vec![value; n]; n],
        cannot: links(rng, n, p, true),
        threshold: rng.pick(&[value, value - 0.25, value + 0.25, f32::NEG_INFINITY]),
    }
}

/// Speaker-shaped scores: see [`speakers`].
fn clustered(rng: &mut Rng) -> Case {
    let n = 2 + rng.below(59);
    let voices = 1 + rng.below(6);
    let (sim, _) = speakers(rng, n, voices, 0.01);
    Case {
        cannot: links(rng, n, 0.02, true),
        threshold: rng.pick(&[FOUND_Z, CORROBORATE_Z, ASSIGN_Z, 2.5]),
        sim,
    }
}

/// Everything production never sends: NaN, both infinities, sums that
/// overflow f32, subnormals, signed zeros, asymmetry in the scores and in the
/// constraints, and thresholds of NaN and infinity.
fn hostile(rng: &mut Rng) -> Case {
    let n = 1 + rng.below(20);
    let special = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        3.0e38,
        -3.0e38,
        1.0e35,
        -1.0e35,
        1.0e30,
        1.000_001e30,
        1.0e-40,
        -1.0e-40,
        -0.0,
        0.0,
    ];
    let sim = matrix(n, false, |_, _| {
        if rng.chance(0.4) {
            rng.pick(&special)
        } else {
            rng.unit() * 4.0 - 2.0
        }
    });
    Case {
        cannot: links(rng, n, 0.05, false),
        threshold: rng.pick(&[
            f32::NAN,
            f32::NEG_INFINITY,
            f32::INFINITY,
            -1.0,
            0.0,
            1.0,
            3.0e38,
        ]),
        sim,
    }
}

/// Rows of one voice score around z 3 against each other; rows of different
/// voices score around 0, or `-inf` where the raw cosine floor rejects them.
/// Returns the scores and each row's voice.
fn speakers(
    rng: &mut Rng,
    n: usize,
    voices: usize,
    same_voice_holes: f32,
) -> (Vec<Vec<f32>>, Vec<usize>) {
    let voice: Vec<usize> = (0..n).map(|_| rng.below(voices)).collect();
    let sim = matrix(n, true, |i, j| {
        let same = voice[i] == voice[j];
        if rng.chance(if same { same_voice_holes } else { 0.3 }) {
            f32::NEG_INFINITY
        } else if same {
            3.0 + 0.7 * rng.normal()
        } else {
            0.7 * rng.normal()
        }
    });
    (sim, voice)
}

#[test]
fn decisions_match_the_reference_on_every_kind_of_input() {
    let cases: usize = std::env::var("LUMEN_LINKAGE_EQUIVALENCE_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300);
    let kinds: [(&str, Draw); 5] = [
        ("uniform", uniform),
        ("discrete", discrete),
        ("all-equal", all_equal),
        ("clustered", clustered),
        ("hostile", hostile),
    ];
    for (seed, (kind, draw)) in kinds.into_iter().enumerate() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed as u64 + 1));
        for index in 0..cases {
            let case = draw(&mut rng);
            let cannot = |i: usize, j: usize| case.cannot[i][j];
            let want = reference(&case.sim, case.threshold, cannot, &mut unlimited());
            let got = average_linkage_matrix_cancellable(
                &case.sim,
                case.threshold,
                cannot,
                &mut AttributionWork::new(&never),
            );
            assert_eq!(
                got,
                want,
                "{kind} case {index}: n={} threshold={}",
                case.sim.len(),
                case.threshold
            );
        }
    }
}

#[test]
fn a_full_row_limit_of_founders_fits_the_budget_the_reference_exhausts() {
    let mut rng = Rng(0x5EED_0287);
    let (sim, voice) = speakers(&mut rng, MAX_ATTRIBUTION_ROWS, 6, 0.0);
    let labels = average_linkage_matrix_cancellable(
        &sim,
        FOUND_Z,
        |_, _| false,
        &mut AttributionWork::new(&never),
    )
    .expect("the row limit's worth of founders fits the linkage budget");
    for (i, (&label, &speaker)) in labels.iter().zip(&voice).enumerate() {
        for (&other_label, &other_speaker) in labels.iter().zip(&voice).skip(i + 1) {
            assert_eq!(label == other_label, speaker == other_speaker);
        }
    }
    assert_eq!(
        reference(
            &sim,
            FOUND_Z,
            |_, _| false,
            &mut AttributionWork::new(&never)
        )
        .unwrap_err(),
        ATTRIBUTION_LIMIT
    );

    // One voice for the whole meeting: every step merges, down to one group.
    let (sim, _) = speakers(&mut rng, MAX_ATTRIBUTION_ROWS, 1, 0.0);
    let labels = average_linkage_matrix_cancellable(
        &sim,
        FOUND_Z,
        |_, _| false,
        &mut AttributionWork::new(&never),
    )
    .expect("a monologue's founders fit the linkage budget");
    assert!(labels.iter().all(|&label| label == 0));
}
