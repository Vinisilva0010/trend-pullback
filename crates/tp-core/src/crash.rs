//! Crash-risk thermometer: one daily score from 0 to 100.
//!
//! The score only confirms stress that is already visible in price,
//! volatility, the yield curve and the dollar. The history test
//! (`tp crash-study`, `research/crash-risk.md`) shows it was low at the
//! peaks of 2000, 2007, 2020, 2022 and 2026, so it does not predict a
//! crash and must not drive alerts or orders. It is observation only:
//! the 50-60 band is the middle of a fall (the worst forward year), and
//! 70 or more has behaved like capitulation, not like a warning.
//!
//! Components and weights (fixed before the test, not fitted):
//! drawdown of the S&P 500 from its 3-year high 25, distance below the
//! 200-day average 15, 20-day realized volatility 15, VIX level 20,
//! VIX against VIX3M 10, 10-year minus 5-year yield 10, 60-day dollar
//! change 5. A missing component is dropped and the rest is rescaled.
//! Credit spreads, valuation, breadth, semiconductors and crypto are
//! left out on purpose: no free historical source the project already
//! uses covers them without survivorship or short-history bias.

use crate::indicators::as_f64;

/// Aligned daily series, one entry per S&P 500 session. `None` where a
/// series has no value that day (VIX3M only starts in 2006).
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    pub spx: &'a [f64],
    pub vix: &'a [Option<f64>],
    pub vix3m: &'a [Option<f64>],
    /// 10-year yield minus 5-year yield, in percentage points.
    pub curve: &'a [Option<f64>],
    /// Dollar index close.
    pub dollar: &'a [Option<f64>],
}

/// One day of the thermometer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    pub value: f64,
    /// Label of the component that contributed most points today.
    pub top: &'static str,
}

/// Reading band of a score.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Calm,
    Attention,
    Stress,
    Crash,
}

impl Band {
    #[must_use]
    pub fn of(value: f64) -> Self {
        if value >= 70.0 {
            Self::Crash
        } else if value >= 50.0 {
            Self::Stress
        } else if value >= 30.0 {
            Self::Attention
        } else {
            Self::Calm
        }
    }

    #[must_use]
    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Calm => "calmo",
            Self::Attention => "atenção",
            Self::Stress => "estresse",
            Self::Crash => "crash",
        }
    }
}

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

/// Components of day `i` as `(label, points 0-100, weight)`.
fn components(input: &Inputs<'_>, i: usize) -> Vec<(&'static str, f64, f64)> {
    let closes = &input.spx[..=i];
    let last = closes[i];
    let mut out = Vec::new();
    if last > 0.0 {
        let peak = closes[i.saturating_sub(755)..]
            .iter()
            .copied()
            .fold(f64::MIN, f64::max);
        if peak > 0.0 {
            let dd = -(last / peak - 1.0) * 100.0;
            out.push((
                "queda desde o topo",
                ramp(dd, &[(0.0, 0.0), (5.0, 20.0), (10.0, 45.0), (20.0, 75.0), (35.0, 100.0)]),
                25.0,
            ));
        }
        if i >= 199 {
            let ma = closes[i - 199..=i].iter().sum::<f64>() / 200.0;
            if ma > 0.0 {
                let below = -(last / ma - 1.0) * 100.0;
                out.push((
                    "abaixo da média de 200 dias",
                    ramp(below, &[(-5.0, 0.0), (0.0, 30.0), (10.0, 70.0), (20.0, 100.0)]),
                    15.0,
                ));
            }
        }
        if i >= 20 && closes[i - 20..=i].iter().all(|c| *c > 0.0) {
            let rets: Vec<f64> = (i - 19..=i)
                .map(|j| (closes[j] / closes[j - 1]).ln())
                .collect();
            let mean = rets.iter().sum::<f64>() / as_f64(rets.len());
            let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>()
                / as_f64(rets.len());
            let vol = var.sqrt() * 252.0_f64.sqrt() * 100.0;
            out.push((
                "volatilidade realizada",
                ramp(vol, &[(10.0, 0.0), (20.0, 40.0), (35.0, 75.0), (60.0, 100.0)]),
                15.0,
            ));
        }
    }
    if let Some(vix) = input.vix.get(i).copied().flatten() {
        out.push((
            "VIX",
            ramp(vix, &[(12.0, 0.0), (20.0, 35.0), (30.0, 65.0), (45.0, 90.0), (70.0, 100.0)]),
            20.0,
        ));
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
    if let Some(curve) = input.curve.get(i).copied().flatten() {
        out.push((
            "curva de juros invertida",
            ramp(curve, &[(-1.0, 100.0), (-0.5, 80.0), (0.0, 50.0), (1.0, 15.0), (1.5, 0.0)]),
            10.0,
        ));
    }
    if i >= 60
        && let (Some(now), Some(before)) = (
            input.dollar.get(i).copied().flatten(),
            input.dollar.get(i - 60).copied().flatten(),
        )
        && before > 0.0
    {
        let change = (now / before - 1.0) * 100.0;
        out.push((
            "dólar subindo",
            ramp(change, &[(-3.0, 0.0), (0.0, 25.0), (3.0, 65.0), (6.0, 100.0)]),
            5.0,
        ));
    }
    out
}

/// Score of every day (`None` before 200 sessions of history).
#[must_use]
pub fn scores(input: &Inputs<'_>) -> Vec<Option<Score>> {
    (0..input.spx.len())
        .map(|i| {
            if i < 199 {
                return None;
            }
            let parts = components(input, i);
            let weight: f64 = parts.iter().map(|p| p.2).sum();
            if weight <= 0.0 {
                return None;
            }
            let value = parts.iter().map(|p| p.1 * p.2).sum::<f64>() / weight;
            let top = parts
                .iter()
                .max_by(|a, b| (a.1 * a.2).total_cmp(&(b.1 * b.2)))
                .map_or("", |p| p.0);
            Some(Score { value, top })
        })
        .collect()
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
    if input.spx.len() < 200 {
        return Vec::new();
    }
    components(input, input.spx.len() - 1)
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
    fn calm_market_scores_low_and_crash_scores_high() {
        let rising: Vec<f64> = (0..400).map(|i| 100.0 * 1.001_f64.powi(i)).collect();
        let input = Inputs {
            spx: &rising,
            vix: &flat(400, 12.0),
            vix3m: &flat(400, 14.0),
            curve: &flat(400, 1.5),
            dollar: &flat(400, 100.0),
        };
        let calm = scores(&input)[399].unwrap();
        assert!(calm.value < 10.0, "{calm:?}");
        assert_eq!(Band::of(calm.value), Band::Calm);

        let mut falling: Vec<f64> = (0..300).map(|_| 100.0).collect();
        falling.extend((1..=100).map(|i| 100.0 * 0.99_f64.powi(i)));
        let input = Inputs {
            spx: &falling,
            vix: &flat(400, 60.0),
            vix3m: &flat(400, 45.0),
            curve: &flat(400, -0.5),
            dollar: &flat(400, 110.0),
        };
        let crash = scores(&input)[399].unwrap();
        assert!(crash.value > 80.0, "{crash:?}");
        assert_eq!(Band::of(crash.value), Band::Crash);
    }

    #[test]
    fn missing_components_are_rescaled_not_zeroed() {
        let rising: Vec<f64> = (0..400).map(|_| 100.0).collect();
        let none = vec![None; 400];
        let input = Inputs {
            spx: &rising,
            vix: &none,
            vix3m: &none,
            curve: &none,
            dollar: &none,
        };
        // Only price components remain: at the high, on the average, no
        // volatility. Drawdown 0, average 30, volatility 0, rescaled.
        let s = scores(&input)[399].unwrap();
        assert!((s.value - 30.0 * 15.0 / 55.0).abs() < 1e-9, "{s:?}");
        assert_eq!(s.top, "abaixo da média de 200 dias");
    }

    #[test]
    fn no_score_before_the_average_exists() {
        let closes = vec![100.0; 250];
        let input = Inputs {
            spx: &closes,
            vix: &flat(250, 20.0),
            vix3m: &flat(250, 20.0),
            curve: &flat(250, 0.0),
            dollar: &flat(250, 100.0),
        };
        let out = scores(&input);
        assert!(out[198].is_none());
        assert!(out[199].is_some());
    }

    #[test]
    fn bands() {
        assert_eq!(Band::of(0.0), Band::Calm);
        assert_eq!(Band::of(30.0), Band::Attention);
        assert_eq!(Band::of(50.0), Band::Stress);
        assert_eq!(Band::of(70.0), Band::Crash);
    }
}
