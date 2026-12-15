//! Equity capitulation score and cash ladders (block 2 of the crash
//! proposal). Separate from the crypto capitulation study and from the
//! crash-risk thermometer: this measures how exhausted selling looks,
//! not how risky the market is.
//!
//! History test (`tp capitulation-ladder-study`,
//! `research/capitulation.md`, 1990-2026, no lookahead): the ladders
//! cut the worst portfolio drawdown against buying everything at the
//! first signal in the deep crashes (2000, 2008) and bought at a better
//! average price, but they leave cash uninvested in shallow falls and
//! trail buying everything in fast recoveries (2020). Few episodes,
//! no clean pass in both periods: observation only, no alert, no order.
//! The conservative ladder is the reference line in the daily report
//! because it had the smallest worst drawdown of the three.
//!
//! Components and weights (fixed before the test, not fitted):
//! drawdown from the 3-year high 25, VIX percentile over the trailing
//! 5 years 20, RSI(14) 15, VIX against VIX3M 10, distance below the
//! 200-day average 10, fall speed (20/60 sessions) 10, share of SPY
//! volume on down days over 10 sessions 10 (SPY starts in 1993).
//! A missing component is dropped and the rest is rescaled.
//! Breadth, put/call and credit spreads are left out: no free
//! historical source the project already uses covers them without
//! survivorship bias.

use crate::indicators::as_f64;

/// Aligned daily series, one entry per S&P 500 session.
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    pub spx: &'a [f64],
    pub vix: &'a [Option<f64>],
    pub vix3m: &'a [Option<f64>],
    /// SPY traded volume (`None` before 1993 or on missing days).
    pub spy_volume: &'a [Option<f64>],
}

/// One day of the capitulation score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    pub value: f64,
    /// Drawdown from the 3-year high, in percent (positive = below).
    pub drawdown: f64,
    /// Label of the component that contributed most points today.
    pub top: &'static str,
}

/// One rung of a cash ladder: buy `fraction` of the cash when the
/// drawdown and the capitulation score are both at or above the marks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rung {
    pub drawdown: f64,
    pub score: f64,
    pub fraction: f64,
}

/// The three ladders tested in `research/capitulation.md`.
pub const CONSERVATIVE: &[Rung] = &[
    Rung { drawdown: 15.0, score: 50.0, fraction: 0.20 },
    Rung { drawdown: 25.0, score: 60.0, fraction: 0.20 },
    Rung { drawdown: 35.0, score: 70.0, fraction: 0.20 },
    Rung { drawdown: 45.0, score: 80.0, fraction: 0.20 },
    Rung { drawdown: 55.0, score: 90.0, fraction: 0.20 },
];
/// Middle ladder: four equal tranches starting earlier.
pub const BALANCED: &[Rung] = &[
    Rung { drawdown: 10.0, score: 45.0, fraction: 0.25 },
    Rung { drawdown: 20.0, score: 55.0, fraction: 0.25 },
    Rung { drawdown: 30.0, score: 65.0, fraction: 0.25 },
    Rung { drawdown: 40.0, score: 75.0, fraction: 0.25 },
];
/// Front-loaded ladder: most of the cash in the first two tranches.
pub const FRONT_LOADED: &[Rung] = &[
    Rung { drawdown: 10.0, score: 40.0, fraction: 0.40 },
    Rung { drawdown: 20.0, score: 55.0, fraction: 0.30 },
    Rung { drawdown: 30.0, score: 70.0, fraction: 0.20 },
    Rung { drawdown: 45.0, score: 85.0, fraction: 0.10 },
];

/// Piecewise-linear map through `(x, points)` anchors, clamped at the ends.
fn ramp(x: f64, anchors: &[(f64, f64)]) -> f64 {
    if x <= anchors[0].0 {
        return anchors[0].1;
    }
    for pair in anchors.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    anchors[anchors.len() - 1].1
}

/// Wilder RSI(14) for every day (`None` before it exists).
fn rsi(closes: &[f64]) -> Vec<Option<f64>> {
    let mut out = vec![None; closes.len()];
    let (mut gain, mut loss) = (0.0, 0.0);
    for i in 1..closes.len() {
        let change = closes[i] - closes[i - 1];
        let (g, l) = (change.max(0.0), (-change).max(0.0));
        if i <= 14 {
            gain += g / 14.0;
            loss += l / 14.0;
        } else {
            gain = (gain * 13.0 + g) / 14.0;
            loss = (loss * 13.0 + l) / 14.0;
        }
        if i >= 14 {
            out[i] = Some(if loss == 0.0 {
                100.0
            } else {
                100.0 - 100.0 / (1.0 + gain / loss)
            });
        }
    }
    out
}

fn components(
    input: &Inputs<'_>,
    rsi: &[Option<f64>],
    i: usize,
    drawdown: f64,
) -> Vec<(&'static str, f64, f64)> {
    let closes = input.spx;
    let last = closes[i];
    let mut out = vec![(
        "queda desde o topo",
        ramp(
            drawdown,
            &[(0.0, 0.0), (10.0, 25.0), (20.0, 55.0), (35.0, 85.0), (50.0, 100.0)],
        ),
        25.0,
    )];
    if let Some(vix) = input.vix.get(i).copied().flatten() {
        let history: Vec<f64> = input.vix[i.saturating_sub(1260)..i]
            .iter()
            .flatten()
            .copied()
            .collect();
        if history.len() > 250 {
            let below = history.iter().filter(|v| **v < vix).count();
            let pct = as_f64(below) / as_f64(history.len()) * 100.0;
            out.push((
                "VIX no percentil histórico",
                ramp(
                    pct,
                    &[(50.0, 0.0), (80.0, 30.0), (90.0, 55.0), (97.0, 85.0), (99.5, 100.0)],
                ),
                20.0,
            ));
        }
        if let Some(vix3m) = input.vix3m.get(i).copied().flatten().filter(|v| *v > 0.0) {
            out.push((
                "VIX curto acima do longo",
                ramp(
                    vix / vix3m,
                    &[(0.85, 0.0), (0.95, 30.0), (1.0, 55.0), (1.1, 85.0), (1.25, 100.0)],
                ),
                10.0,
            ));
        }
    }
    if let Some(value) = rsi[i] {
        out.push((
            "RSI sobrevendido",
            ramp(value, &[(20.0, 100.0), (30.0, 70.0), (40.0, 35.0), (50.0, 0.0)]),
            15.0,
        ));
    }
    let ma = closes[i - 199..=i].iter().sum::<f64>() / 200.0;
    if ma > 0.0 {
        let below = -(last / ma - 1.0) * 100.0;
        out.push((
            "abaixo da média de 200 dias",
            ramp(below, &[(-5.0, 0.0), (0.0, 30.0), (10.0, 70.0), (20.0, 100.0)]),
            10.0,
        ));
    }
    if i >= 60 && closes[i - 20] > 0.0 && closes[i - 60] > 0.0 {
        let fall20 = -(last / closes[i - 20] - 1.0) * 100.0;
        let fall60 = -(last / closes[i - 60] - 1.0) * 100.0;
        let speed = ramp(fall20, &[(2.0, 0.0), (5.0, 35.0), (10.0, 70.0), (18.0, 100.0)])
            .max(ramp(
                fall60,
                &[(5.0, 0.0), (10.0, 35.0), (20.0, 70.0), (35.0, 100.0)],
            ));
        out.push(("velocidade da queda", speed, 10.0));
    }
    if i >= 10 {
        let volumes: Vec<Option<f64>> = input.spy_volume[i - 9..=i].to_vec();
        if volumes.iter().all(|v| v.is_some_and(|v| v > 0.0)) {
            let total: f64 = volumes.iter().flatten().sum();
            let down: f64 = (i - 9..=i)
                .filter(|j| closes[*j] < closes[j - 1])
                .filter_map(|j| input.spy_volume[j])
                .sum();
            if total > 0.0 {
                out.push((
                    "volume nos dias de queda",
                    ramp(
                        down / total * 100.0,
                        &[(45.0, 0.0), (55.0, 35.0), (65.0, 70.0), (80.0, 100.0)],
                    ),
                    10.0,
                ));
            }
        }
    }
    out
}

/// Score of every day (`None` before 200 sessions of history).
#[must_use]
pub fn scores(input: &Inputs<'_>) -> Vec<Option<Score>> {
    let rsi = rsi(input.spx);
    (0..input.spx.len())
        .map(|i| {
            if i < 199 || input.spx[i] <= 0.0 {
                return None;
            }
            let peak = input.spx[i.saturating_sub(755)..=i]
                .iter()
                .copied()
                .fold(f64::MIN, f64::max);
            if peak <= 0.0 {
                return None;
            }
            let drawdown = -(input.spx[i] / peak - 1.0) * 100.0;
            let parts = components(input, &rsi, i, drawdown);
            let weight: f64 = parts.iter().map(|p| p.2).sum();
            if weight <= 0.0 {
                return None;
            }
            let value = parts.iter().map(|p| p.1 * p.2).sum::<f64>() / weight;
            let top = parts
                .iter()
                .max_by(|a, b| (a.1 * a.2).total_cmp(&(b.1 * b.2)))
                .map_or("", |p| p.0);
            Some(Score {
                value,
                drawdown,
                top,
            })
        })
        .collect()
}

/// State of one ladder in the current fall episode. An episode resets
/// when the drawdown comes back under 5%: rungs already fired in this
/// episode do not fire again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LadderState {
    /// Rungs already fired in the current episode.
    pub fired: usize,
    /// Cash fraction already released in the current episode.
    pub released: f64,
    /// Next rung waiting, if any.
    pub next: Option<Rung>,
}

/// Walks the whole history and returns the ladder state of the last day.
#[must_use]
pub fn ladder_state(all: &[Option<Score>], ladder: &[Rung]) -> LadderState {
    let mut fired = 0;
    for score in all.iter().flatten() {
        if score.drawdown < 5.0 {
            fired = 0;
        }
        while fired < ladder.len()
            && score.drawdown >= ladder[fired].drawdown
            && score.value >= ladder[fired].score
        {
            fired += 1;
        }
    }
    LadderState {
        fired,
        released: ladder[..fired].iter().map(|r| r.fraction).sum(),
        next: ladder.get(fired).copied(),
    }
}

/// One component of today's score, for the dashboard bars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Component {
    pub label: &'static str,
    /// Points of this component alone, 0-100.
    pub points: f64,
    pub weight: f64,
}

/// Components of the last day, in the fixed order of the study.
#[must_use]
pub fn components_today(input: &Inputs<'_>) -> Vec<Component> {
    let n = input.spx.len();
    if n < 200 || input.spx[n - 1] <= 0.0 {
        return Vec::new();
    }
    let peak = input.spx[n.saturating_sub(756)..n]
        .iter()
        .copied()
        .fold(f64::MIN, f64::max);
    if peak <= 0.0 {
        return Vec::new();
    }
    let drawdown = -(input.spx[n - 1] / peak - 1.0) * 100.0;
    components(input, &rsi(input.spx), n - 1, drawdown)
        .into_iter()
        .map(|(label, points, weight)| Component { label, points, weight })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn flat(n: usize, v: f64) -> Vec<Option<f64>> {
        vec![Some(v); n]
    }

    #[test]
    fn calm_scores_low_and_capitulation_scores_high() {
        let rising: Vec<f64> = (0..500).map(|i| 100.0 * 1.001_f64.powi(i)).collect();
        let input = Inputs {
            spx: &rising,
            vix: &flat(500, 12.0),
            vix3m: &flat(500, 14.0),
            spy_volume: &flat(500, 1_000_000.0),
        };
        let calm = scores(&input)[499].unwrap();
        assert!(calm.value < 15.0, "{calm:?}");
        assert!(calm.drawdown < 1.0, "{calm:?}");

        // Flat, then a fast 40% fall with panic VIX and down-day volume.
        let mut falling: Vec<f64> = vec![100.0; 400];
        falling.extend((1..=60).map(|i| 100.0 * 0.9915_f64.powi(i)));
        let n = falling.len();
        let mut vix = flat(400, 15.0);
        vix.extend(flat(60, 70.0));
        let input = Inputs {
            spx: &falling,
            vix: &vix,
            vix3m: &flat(n, 45.0),
            spy_volume: &flat(n, 2_000_000.0),
        };
        let cap = scores(&input)[n - 1].unwrap();
        assert!(cap.drawdown > 35.0, "{cap:?}");
        assert!(cap.value > 70.0, "{cap:?}");
    }

    #[test]
    fn ladder_fires_once_per_episode_and_resets() {
        let day = |value: f64, drawdown: f64| {
            Some(Score {
                value,
                drawdown,
                top: "",
            })
        };
        let all = vec![
            day(60.0, 16.0), // rung 1
            day(65.0, 26.0), // rung 2
            day(65.0, 26.0), // same marks: nothing new
            day(10.0, 2.0),  // recovered: reset
            day(55.0, 16.0), // rung 1 again in the new episode
        ];
        let state = ladder_state(&all, CONSERVATIVE);
        assert_eq!(state.fired, 1);
        assert!((state.released - 0.20).abs() < 1e-9);
        assert_eq!(state.next, Some(CONSERVATIVE[1]));
    }

    #[test]
    fn no_score_before_the_average_exists() {
        let closes = vec![100.0; 250];
        let input = Inputs {
            spx: &closes,
            vix: &flat(250, 20.0),
            vix3m: &flat(250, 20.0),
            spy_volume: &flat(250, 1.0),
        };
        let out = scores(&input);
        assert!(out[198].is_none());
        assert!(out[199].is_some());
    }
}
