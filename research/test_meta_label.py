"""Tests for meta_label.py: python -m pytest research"""

import numpy as np
import pandas as pd

import meta_label as m

DAY = m.DAY_MS


def synthetic(n: int, signal: float, seed: int) -> tuple[pd.DataFrame, pd.DataFrame]:
    """Trades of one setup where `stop_atr` moves the chance of a win by
    `signal`; every other feature is noise."""
    rng = np.random.default_rng(seed)
    entry = np.sort(rng.integers(0, 3000, n)) * DAY
    rows = {c: rng.normal(size=n) for c in m.FEATURES}
    rows["week_close_vs_ema8"] = np.full(n, np.nan)
    rows["week_ema8_vs_ema80"] = np.full(n, np.nan)
    chance = 1 / (1 + np.exp(-(signal * rows["stop_atr"] - 0.2)))
    win = rng.random(n) < chance
    r = np.where(win, 2.0, -1.0) - 0.05
    df = pd.DataFrame(rows)
    df["setup"] = "weekly_trap"
    df["symbol"] = rng.choice(["AAA", "BBB", "CCC"], n)
    df["entry_ms"] = entry
    df["exit_close_ms"] = entry + rng.integers(1, 60, n) * DAY
    df["r"] = r
    df["period"] = np.where(entry < 2400 * DAY, "dev", "final")
    base = pd.DataFrame(
        {
            "setup": "weekly_trap",
            "symbol": rng.choice(["AAA", "BBB", "CCC"], 3000),
            "r": rng.normal(0.0, 1.0, 3000) * 0.1,
            "period": np.where(np.arange(3000) < 2400, "dev", "final"),
        }
    )
    return df, base


def test_training_trades_closed_before_each_test_block():
    rng = np.random.default_rng(1)
    entry = np.sort(rng.integers(0, 2000, 500)) * DAY
    exit_ = entry + rng.integers(1, 90, 500) * DAY
    splits = m.walk_forward(entry, exit_, 30 * DAY)
    assert len(splits) == m.FOLDS
    for s in splits:
        start = entry[s.test].min()
        assert (exit_[s.train] + 30 * DAY < start).all()
        assert not set(s.train) & set(s.test)


def test_a_real_signal_passes_until_october():
    df, base = synthetic(1500, 1.5, 3)
    lines, attempts = m.run(df, base, ["weekly_trap"], open_final=True)
    text = "\n".join(lines)
    assert attempts == 2
    assert "PASSOU" in text, text


def test_noise_does_not_pass():
    df, base = synthetic(1500, 0.0, 4)
    lines, _ = m.run(df, base, ["weekly_trap"], open_final=True)
    text = "\n".join(lines)
    assert "PASSOU" not in text, text


def test_empty_features_are_left_out():
    df, _ = synthetic(200, 0.0, 5)
    cols = m.features_of(df)
    assert "week_close_vs_ema8" not in cols
    assert len(cols) == 12
