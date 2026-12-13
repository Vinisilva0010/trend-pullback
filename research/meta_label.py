"""Meta-labeling, phase 2: does a small model, trained on the signals of a
setup that passed, separate the trades that end positive from the rest?

Reads data/research/stock_signals.csv and stock_base.csv (written by
`tp signals-export`) and follows research/meta-labeling.md, written before
any run:

- Only trades that entered until 31 Oct 2024 train and choose anything.
  Validation is walk-forward in time with blocks by entry date across all
  stocks; a training trade must have closed before the test block starts
  (purge), plus an embargo of 30 days (daily setup) or 12 weeks (weekly).
- At most two models, in this order: logistic regression, then a shallow
  LightGBM. Both are reported.
- The rule tested: keep a signal when its predicted chance is at least the
  share of winners in its training data (decided inside the training data,
  no tuning).
- Accepted only if, out of sample: the kept trades beat all trades and the
  removed ones in mean R in both periods, keep at least 30 trades until Oct
  2024 and 10 after, still beat the base, and the predicted chances beat a
  constant on Brier score.
- The period after Oct 2024 is opened only with --open-final.

The report is in Portuguese, like the other *-resultado.txt files.
"""

from __future__ import annotations

import argparse
import math
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import pandas as pd

FEATURES = [
    "risk_pct",
    "stop_atr",
    "atr_pct",
    "close_location",
    "volume_ratio",
    "dist_high_52w",
    "return_6m",
    "rel_strength_6m",
    "close_vs_ema8",
    "ema8_vs_ema80",
    "spy_vs_sma200",
    "spy_return_20d",
    "week_close_vs_ema8",
    "week_ema8_vs_ema80",
]
DAY_MS = 24 * 3600 * 1000
EMBARGO_MS = {"daily_trap_trend": 30 * DAY_MS, "weekly_trap": 12 * 7 * DAY_MS}
TITLES = {
    "daily_trap_trend": "Trap de compra no diário, a favor da tendência",
    "weekly_trap": "Trap de compra no semanal",
}
FOLDS = 5
MIN_DEV, MIN_FINAL = 30, 10


def r_text(x: float) -> str:
    if x is None or (isinstance(x, float) and math.isnan(x)):
        return "-"
    return f"{x:+.2f}R".replace(".", ",")


def load(signals_path: Path, base_path: Path) -> tuple[pd.DataFrame, pd.DataFrame]:
    signals = pd.read_csv(signals_path)
    base = pd.read_csv(base_path)
    missing = [c for c in FEATURES + ["setup", "entry_ms", "exit_close_ms", "r", "period", "symbol"] if c not in signals.columns]
    if missing:
        raise SystemExit(f"colunas faltando em {signals_path}: {missing}")
    return signals, base


def features_of(df: pd.DataFrame) -> list[str]:
    """The features that are not empty for this setup (the weekly setup has
    no weekly-trend columns)."""
    return [c for c in FEATURES if df[c].notna().any()]


@dataclass
class Split:
    train: np.ndarray
    test: np.ndarray


def walk_forward(entry_ms: np.ndarray, exit_ms: np.ndarray, embargo_ms: int, folds: int = FOLDS) -> list[Split]:
    """Blocks of entry dates in time order. Block 0 only trains. For each
    later block, the training trades are the earlier ones that closed at
    least `embargo_ms` before the block's first entry, so no training label
    overlaps the test block."""
    order = np.argsort(entry_ms, kind="stable")
    blocks = np.array_split(order, folds + 1)
    splits = []
    for k in range(1, len(blocks)):
        test = blocks[k]
        if len(test) == 0:
            continue
        start = entry_ms[test].min()
        train = np.where((exit_ms + embargo_ms < start) & (entry_ms < start))[0]
        if len(train) == 0:
            continue
        splits.append(Split(train=train, test=test))
    return splits


def make_model(kind: str):
    from sklearn.impute import SimpleImputer
    from sklearn.linear_model import LogisticRegression
    from sklearn.pipeline import make_pipeline
    from sklearn.preprocessing import StandardScaler

    if kind == "logistic":
        return make_pipeline(SimpleImputer(strategy="median", keep_empty_features=True), StandardScaler(), LogisticRegression(max_iter=1000))
    if kind == "lightgbm":
        from lightgbm import LGBMClassifier

        return make_pipeline(
            SimpleImputer(strategy="median", keep_empty_features=True),
            LGBMClassifier(
                n_estimators=200,
                learning_rate=0.03,
                max_depth=3,
                num_leaves=7,
                min_child_samples=30,
                subsample=0.8,
                subsample_freq=1,
                colsample_bytree=0.8,
                random_state=7,
                verbose=-1,
            ),
        )
    raise ValueError(kind)


def predict(kind: str, train: pd.DataFrame, test: pd.DataFrame, cols: list[str]) -> tuple[np.ndarray, float]:
    """Chances for `test` from a model fit on `train`, and the threshold
    (share of winners in `train`)."""
    y = (train["r"].to_numpy() > 0).astype(int)
    rate = float(y.mean())
    if y.min() == y.max():
        return np.full(len(test), rate), rate
    model = make_model(kind)
    model.fit(train[cols].to_numpy(dtype=float), y)
    return model.predict_proba(test[cols].to_numpy(dtype=float))[:, 1], rate


def brier(p: np.ndarray, y: np.ndarray) -> float:
    return float(np.mean((p - y) ** 2))


def base_mean(base: pd.DataFrame, setup: str, period: str, kept: pd.DataFrame) -> float:
    """Mean R of entering on any candle, per stock, weighted by the kept
    trades of each stock (as tp market-study weights its base)."""
    b = base[(base["setup"] == setup) & (base["period"] == period)]
    per = b.groupby("symbol")["r"].mean()
    counts = kept["symbol"].value_counts()
    common = [s for s in counts.index if s in per.index]
    if not common:
        return float("nan")
    w = counts[common].to_numpy(dtype=float)
    return float(np.dot(per[common].to_numpy(), w) / w.sum())


@dataclass
class Outcome:
    kept: pd.DataFrame
    removed: pd.DataFrame
    all: pd.DataFrame
    p: np.ndarray
    rate: np.ndarray


def evaluate_dev(kind: str, dev: pd.DataFrame, cols: list[str], embargo_ms: int) -> Outcome:
    splits = walk_forward(dev["entry_ms"].to_numpy(), dev["exit_close_ms"].to_numpy(), embargo_ms)
    idx, ps, rates = [], [], []
    for s in splits:
        p, rate = predict(kind, dev.iloc[s.train], dev.iloc[s.test], cols)
        idx.append(s.test)
        ps.append(p)
        rates.append(np.full(len(p), rate))
    if not idx:
        raise SystemExit("poucos trades para validar em blocos de tempo")
    order = np.concatenate(idx)
    p = np.concatenate(ps)
    rate = np.concatenate(rates)
    tested = dev.iloc[order].reset_index(drop=True)
    keep = p >= rate
    return Outcome(tested[keep], tested[~keep], tested, p, rate)


def evaluate_final(kind: str, dev: pd.DataFrame, final: pd.DataFrame, cols: list[str], embargo_ms: int) -> Outcome:
    start = final["entry_ms"].min()
    train = dev[dev["exit_close_ms"] + embargo_ms < start]
    p, rate = predict(kind, train, final, cols)
    keep = p >= rate
    f = final.reset_index(drop=True)
    return Outcome(f[keep], f[~keep], f, p, np.full(len(p), rate))


def calibration_lines(p: np.ndarray, y: np.ndarray, bins: int = 5) -> list[str]:
    out = []
    order = np.argsort(p)
    for chunk in np.array_split(order, bins):
        if len(chunk) == 0:
            continue
        out.append(
            f"      chance prevista média {np.mean(p[chunk]) * 100:.0f}%, acertou {np.mean(y[chunk]) * 100:.0f}% ({len(chunk)} trades)"
        )
    return out


def period_block(name: str, o: Outcome, base: pd.DataFrame, setup: str, period: str, minimum: int) -> tuple[list[str], dict]:
    y = (o.all["r"].to_numpy() > 0).astype(float)
    kept_mean = float(o.kept["r"].mean()) if len(o.kept) else float("nan")
    removed_mean = float(o.removed["r"].mean()) if len(o.removed) else float("nan")
    all_mean = float(o.all["r"].mean())
    b = base_mean(base, setup, period, o.kept) if len(o.kept) else float("nan")
    bm, bc = brier(o.p, y), brier(o.rate, y)
    checks = {
        "melhor que todos": len(o.kept) > 0 and kept_mean > all_mean,
        "melhor que os cortados": len(o.removed) == 0 or kept_mean > removed_mean,
        f"pelo menos {minimum} trades mantidos": len(o.kept) >= minimum,
        "acima da base": len(o.kept) > 0 and kept_mean > b,
        "chance melhor que a constante (Brier)": bm < bc,
    }
    lines = [
        f"   {name}: {len(o.all)} trades fora da amostra, média {r_text(all_mean)}.",
        f"      O modelo manteve {len(o.kept)} ({len(o.kept) * 100 // max(len(o.all), 1)}%): média {r_text(kept_mean)}. Cortou {len(o.removed)}: média {r_text(removed_mean)}. Base com o mesmo peso: {r_text(b)}.",
        f"      Erro da chance prevista (Brier, menor é melhor): modelo {bm:.4f}, constante {bc:.4f}.",
        *calibration_lines(o.p, y),
        "      Regras: " + "; ".join(f"{k}: {'sim' if v else 'NÃO'}" for k, v in checks.items()) + ".",
    ]
    return lines, checks


def run(signals: pd.DataFrame, base: pd.DataFrame, setups: list[str], open_final: bool) -> tuple[list[str], int]:
    lines = [
        "Meta-labeling: um modelo pequeno estima a chance de cada sinal terminar positivo, com números conhecidos no fechamento do candle do sinal. O sinal continua vindo das regras; o modelo só diz quais manter.",
        "Validação em blocos de tempo (treina só com trades já encerrados antes de cada bloco, com folga de 30 dias no diário e 12 semanas no semanal). Mantém o sinal quando a chance prevista é pelo menos a taxa de acerto do treino. Regras escritas antes em research/meta-labeling.md.",
    ]
    attempts = 0
    for setup in setups:
        df = signals[signals["setup"] == setup].sort_values("entry_ms").reset_index(drop=True)
        if df.empty:
            lines.append(f"\n{TITLES.get(setup, setup)}: sem trades no arquivo.")
            continue
        dev = df[df["period"] == "dev"].reset_index(drop=True)
        final = df[df["period"] == "final"].reset_index(drop=True)
        cols = features_of(df)
        lines.append(f"\n{TITLES.get(setup, setup)}: {len(dev)} trades até out/2024 e {len(final)} depois; {len(cols)} números por sinal.")
        for kind, label in (("logistic", "Regressão logística"), ("lightgbm", "LightGBM raso")):
            attempts += 1
            lines.append(f"  Tentativa {attempts}: {label}.")
            o = evaluate_dev(kind, dev, cols, EMBARGO_MS[setup])
            block, checks = period_block("Até out/2024", o, base, setup, "dev", MIN_DEV)
            lines += block
            ok = all(checks.values())
            if open_final and not final.empty:
                of = evaluate_final(kind, dev, final, cols, EMBARGO_MS[setup])
                fb, fchecks = period_block("De nov/2024 em diante (aberto uma vez)", of, base, setup, "final", MIN_FINAL)
                lines += fb
                ok = ok and all(fchecks.values())
                verdict = "PASSOU nas regras escritas antes (ainda precisa do livro paralelo daqui para a frente)." if ok else "NÃO passou: o setup fica como está."
            else:
                verdict = (
                    "passou até out/2024; o período depois só abre com --open-final."
                    if ok
                    else "NÃO passou até out/2024: o setup fica como está, sem abrir o período depois."
                )
            lines.append(f"   Veredito: {verdict}")
    lines.append(f"\nTentativas feitas: {attempts} (no máximo 2 por setup, como escrito antes).")
    return lines, attempts


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--data-dir", default="data")
    ap.add_argument("--setup", choices=["daily_trap_trend", "weekly_trap", "all"], default="all")
    ap.add_argument("--open-final", action="store_true", help="also test the period after Oct 2024 (once)")
    ap.add_argument("--out", default="meta-resultado.txt")
    args = ap.parse_args(argv)
    research = Path(args.data_dir) / "research"
    signals, base = load(research / "stock_signals.csv", research / "stock_base.csv")
    setups = ["daily_trap_trend", "weekly_trap"] if args.setup == "all" else [args.setup]
    lines, _ = run(signals, base, setups, args.open_final)
    text = "\n".join(lines) + "\n"
    print(text, end="")
    Path(args.out).write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
