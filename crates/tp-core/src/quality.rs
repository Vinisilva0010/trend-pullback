//! Quality score for buying a crash (block 3 of the crash proposal):
//! which companies come back strong, from annual fundamentals only.
//!
//! History test (`tp quality-study`, `research/quality-recovery.md`,
//! EDGAR filings published before each entry, 2011-2025 falls): the
//! score did NOT separate recovery. Among stocks down at least 20%,
//! the 70+ band (89 of 114 observations, the score saturates on the
//! large-cap survivors of the trade list) returned a median +76.6% in
//! 36 months, the 55-70 band +119.8%, and the few low-score survivors
//! rebounded hardest. The universe has no bankrupt or delisted names,
//! so every return is overstated: observation only, no alert, no order.
//!
//! Components and weights (fixed before the test, not fitted): free
//! cash flow margin 20, return on invested capital 20, net debt over
//! EBITDA 20, gross margin level and stability 15, interest coverage
//! 10, revenue growth 10, capex intensity 5. A missing component is
//! dropped and the rest rescaled; under half the weight present, no
//! score. Banks and insurers report few of these concepts and usually
//! get no score, which is honest rather than a made-up number.

/// Annual fundamentals of one company, latest filed year. Money values
/// in the filing currency; ratios are derived here.
#[derive(Debug, Clone, Default)]
pub struct Fundamentals {
    pub revenue: Option<f64>,
    /// Gross margin of the last up-to-three filed years, oldest first.
    pub gross_margins: Vec<f64>,
    pub operating_cash_flow: Option<f64>,
    pub capex: Option<f64>,
    pub operating_income: Option<f64>,
    pub cash: Option<f64>,
    /// Total debt (long plus short term).
    pub debt: Option<f64>,
    pub equity: Option<f64>,
    pub interest_expense: Option<f64>,
    pub depreciation: Option<f64>,
    /// Revenue compound growth per year over the filed history.
    pub revenue_growth: Option<f64>,
}

/// One quality score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    pub value: f64,
    /// Label of the component that contributed most points.
    pub top: &'static str,
}

/// Piecewise-linear map through `(x, points)` anchors, clamped.
fn anchors(x: f64, pts: &[(f64, f64)]) -> f64 {
    if x <= pts[0].0 {
        return pts[0].1;
    }
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
    }
    pts[pts.len() - 1].1
}

/// Scores one company, or `None` when revenue is missing or under half
/// the component weight can be computed from filed data.
#[must_use]
pub fn score(f: &Fundamentals) -> Option<Score> {
    let revenue = f.revenue.filter(|r| *r > 0.0)?;
    let mut parts: Vec<(&'static str, f64, f64)> = Vec::new();
    if let (Some(ocf), Some(capex)) = (f.operating_cash_flow, f.capex) {
        parts.push((
            "caixa livre",
            anchors(
                (ocf - capex) / revenue,
                &[(-0.10, 0.0), (0.0, 8.0), (0.10, 16.0), (0.20, 20.0)],
            ),
            20.0,
        ));
    }
    let debt = f.debt.unwrap_or(0.0);
    if let (Some(op), Some(equity)) = (f.operating_income, f.equity) {
        let capital = equity + debt - f.cash.unwrap_or(0.0);
        if capital > 0.0 {
            parts.push((
                "retorno sobre capital",
                anchors(
                    op / capital,
                    &[(0.0, 0.0), (0.05, 8.0), (0.15, 16.0), (0.25, 20.0)],
                ),
                20.0,
            ));
        }
    }
    if let Some(&margin) = f.gross_margins.last() {
        let level = anchors(
            margin,
            &[(0.0, 0.0), (0.10, 2.0), (0.30, 6.0), (0.50, 9.0), (0.70, 10.0)],
        );
        let spread = if f.gross_margins.len() > 1 {
            let mean = f.gross_margins.iter().sum::<f64>() / f.gross_margins.len() as f64;
            let var = f
                .gross_margins
                .iter()
                .map(|m| (m - mean) * (m - mean))
                .sum::<f64>()
                / f.gross_margins.len() as f64;
            var.sqrt()
        } else {
            0.05
        };
        let stability = anchors(spread, &[(0.0, 5.0), (0.02, 5.0), (0.05, 3.0), (0.10, 0.0)]);
        parts.push(("margem bruta", level + stability, 15.0));
    }
    if let Some(op) = f.operating_income {
        let ebitda = op + f.depreciation.unwrap_or(0.0);
        let points = if ebitda > 0.0 {
            anchors(
                (debt - f.cash.unwrap_or(0.0)) / ebitda,
                &[(-1.0, 20.0), (0.0, 20.0), (1.0, 16.0), (2.0, 12.0), (3.0, 7.0), (5.0, 0.0)],
            )
        } else {
            0.0
        };
        parts.push(("dívida líquida", points, 20.0));
        if let Some(interest) = f.interest_expense {
            let points = if interest > 0.0 {
                anchors(
                    op / interest,
                    &[(0.0, 0.0), (1.0, 0.0), (2.0, 4.0), (5.0, 8.0), (10.0, 10.0)],
                )
            } else {
                10.0
            };
            parts.push(("cobertura de juros", points, 10.0));
        }
    }
    if let Some(growth) = f.revenue_growth {
        parts.push((
            "crescimento de receita",
            anchors(
                growth,
                &[(-0.05, 0.0), (0.0, 4.0), (0.05, 7.0), (0.15, 10.0)],
            ),
            10.0,
        ));
    }
    if let Some(capex) = f.capex {
        parts.push((
            "capex sobre receita",
            anchors(
                capex / revenue,
                &[(0.0, 5.0), (0.03, 5.0), (0.08, 3.0), (0.15, 1.0), (0.25, 0.0)],
            ),
            5.0,
        ));
    }
    let weight: f64 = parts.iter().map(|p| p.2).sum();
    if weight < 50.0 {
        return None;
    }
    let points: f64 = parts.iter().map(|p| p.1).sum();
    let top = parts
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or("qualidade", |p| p.0);
    Some(Score {
        value: points / weight * 100.0,
        top,
    })
}

#[cfg(test)]
mod tests {
    use super::{Fundamentals, score};

    fn strong() -> Fundamentals {
        Fundamentals {
            revenue: Some(100.0),
            gross_margins: vec![0.55, 0.56, 0.55],
            operating_cash_flow: Some(30.0),
            capex: Some(5.0),
            operating_income: Some(25.0),
            cash: Some(40.0),
            debt: Some(10.0),
            equity: Some(60.0),
            interest_expense: Some(1.0),
            depreciation: Some(3.0),
            revenue_growth: Some(0.12),
        }
    }

    #[test]
    fn strong_company_scores_high() {
        let s = score(&strong()).expect("score");
        assert!(s.value > 85.0, "{}", s.value);
    }

    #[test]
    fn leveraged_cash_burner_scores_low() {
        let f = Fundamentals {
            revenue: Some(100.0),
            gross_margins: vec![0.30, 0.20, 0.10],
            operating_cash_flow: Some(-5.0),
            capex: Some(30.0),
            operating_income: Some(-10.0),
            cash: Some(2.0),
            debt: Some(200.0),
            equity: Some(50.0),
            interest_expense: Some(15.0),
            depreciation: Some(5.0),
            revenue_growth: Some(-0.10),
        };
        let s = score(&f).expect("score");
        assert!(s.value < 25.0, "{}", s.value);
    }

    #[test]
    fn missing_data_means_no_score() {
        assert!(score(&Fundamentals::default()).is_none());
        let bank_like = Fundamentals {
            revenue: Some(100.0),
            operating_cash_flow: Some(20.0),
            ..Fundamentals::default()
        };
        assert!(score(&bank_like).is_none());
    }

    #[test]
    fn capex_heavy_ai_builder_is_penalised() {
        // Oracle-like shape from the study: capex near revenue, free
        // cash flow negative, large debt. It must not reach the
        // shortlist band of 60 on growth alone.
        let f = Fundamentals {
            revenue: Some(67.0),
            gross_margins: vec![],
            operating_cash_flow: Some(20.0),
            capex: Some(56.0),
            operating_income: Some(18.0),
            cash: Some(31.0),
            debt: Some(130.0),
            equity: Some(20.0),
            interest_expense: Some(6.0),
            depreciation: Some(4.0),
            revenue_growth: Some(0.10),
        };
        let s = score(&f).expect("score");
        assert!(s.value < 60.0, "{}", s.value);
    }
}
