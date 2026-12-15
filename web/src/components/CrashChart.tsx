"use client";

import {
  ColorType,
  createChart,
  createSeriesMarkers,
  CrosshairMode,
  LineSeries,
  type IChartApi,
  type ISeriesApi,
  type MouseEventParams,
  type SeriesMarker,
  type UTCTimestamp,
} from "lightweight-charts";
import { useEffect, useMemo, useRef, useState } from "react";
import type { CrashHistoryPoint } from "@/lib/crashHistory";

type Period = "1a" | "5a" | "tudo";
const PERIODS: [Period, string][] = [["1a", "1 ano"], ["5a", "5 anos"], ["tudo", "Tudo"]];
const CRASHES: [string, string][] = [
  ["2000-03-01", "2000 internet"],
  ["2008-09-01", "2008 bancos"],
  ["2020-03-01", "2020 covid"],
  ["2022-06-01", "2022 juros"],
  ["2026-10-01", "2026 agora"],
];

const toTime = (date: string) => (Date.parse(`${date}T12:00:00Z`) / 1000) as UTCTimestamp;
const fmtDate = (date: string) =>
  new Date(`${date}T12:00:00Z`).toLocaleDateString("pt-BR", { month: "short", year: "numeric", timeZone: "UTC" });

/**
 * Interactive history of both scores since 1990: zoom, drag, crosshair
 * with values, series toggles, period buttons and crash markers.
 * Each point is the worst day of that month, same formula as the code.
 */
export function CrashChart({ points }: { points: CrashHistoryPoint[] }) {
  const box = useRef<HTMLDivElement>(null);
  const chartRef = useRef<IChartApi | null>(null);
  const riskRef = useRef<ISeriesApi<"Line"> | null>(null);
  const capRef = useRef<ISeriesApi<"Line"> | null>(null);
  const [period, setPeriod] = useState<Period>("tudo");
  const [showRisk, setShowRisk] = useState(true);
  const [showCap, setShowCap] = useState(true);
  const last = points[points.length - 1];
  const [hover, setHover] = useState<CrashHistoryPoint | null>(null);
  const shown = hover ?? last;

  const byTime = useMemo(() => new Map(points.map((p) => [toTime(p.date) as number, p])), [points]);

  useEffect(() => {
    const el = box.current;
    if (!el || points.length < 2) return;
    const chart = createChart(el, {
      autoSize: true,
      layout: { background: { type: ColorType.Solid, color: "#ffffff" }, textColor: "#000000", fontSize: 13 },
      grid: { vertLines: { color: "#f5f5f5" }, horzLines: { color: "#efefef" } },
      rightPriceScale: { borderColor: "#000000", scaleMargins: { top: 0.08, bottom: 0.08 } },
      timeScale: { borderColor: "#000000", timeVisible: false },
      localization: { locale: "pt-BR" },
      crosshair: { mode: CrosshairMode.Normal },
      handleScroll: { mouseWheel: true, pressedMouseMove: true, horzTouchDrag: true, vertTouchDrag: false },
      handleScale: { mouseWheel: true, pinch: true, axisPressedMouseMove: true },
      kineticScroll: { touch: true, mouse: true },
    });
    chartRef.current = chart;
    const risk = chart.addSeries(LineSeries, { color: "#000000", lineWidth: 3, title: "perigo de crash", priceLineVisible: false });
    risk.setData(points.map((p) => ({ time: toTime(p.date), value: p.crash })));
    risk.createPriceLine({ price: 70, color: "#d9304a", lineWidth: 2, title: "70 crash" });
    risk.createPriceLine({ price: 50, color: "#b45309", lineWidth: 2, title: "50 estresse" });
    riskRef.current = risk;
    const cap = chart.addSeries(LineSeries, { color: "#2563eb", lineWidth: 2, title: "pânico de venda", priceLineVisible: false });
    cap.setData(points.map((p) => ({ time: toTime(p.date), value: p.capitulation })));
    capRef.current = cap;

    const markers: SeriesMarker<UTCTimestamp>[] = CRASHES.flatMap(([from, label]) => {
      const point = points.find((p) => p.date >= from);
      return point
        ? [{ time: toTime(point.date), position: "aboveBar" as const, color: "#d9304a", shape: "arrowDown" as const, text: label }]
        : [];
    });
    createSeriesMarkers(risk, markers);

    const onMove = (param: MouseEventParams) => {
      const point = typeof param.time === "number" ? byTime.get(param.time) : undefined;
      setHover(point ?? null);
    };
    chart.subscribeCrosshairMove(onMove);
    chart.timeScale().fitContent();
    return () => {
      chart.unsubscribeCrosshairMove(onMove);
      chart.remove();
      chartRef.current = null;
      riskRef.current = null;
      capRef.current = null;
    };
  }, [points, byTime]);

  useEffect(() => {
    riskRef.current?.applyOptions({ visible: showRisk });
  }, [showRisk]);
  useEffect(() => {
    capRef.current?.applyOptions({ visible: showCap });
  }, [showCap]);

  useEffect(() => {
    const chart = chartRef.current;
    if (!chart || !last) return;
    if (period === "tudo") {
      chart.timeScale().fitContent();
      return;
    }
    const years = period === "1a" ? 1 : 5;
    const to = toTime(last.date);
    const from = Math.floor(to - years * 365.25 * 86_400) as UTCTimestamp;
    chart.timeScale().setVisibleRange({ from, to });
  }, [period, last]);

  const toggle = (active: boolean) =>
    `rounded border-2 border-ink px-3 py-1.5 text-sm font-extrabold ${active ? "bg-ink text-paper" : "bg-paper opacity-60"}`;

  return (
    <div>
      <div className="mb-2 flex flex-wrap items-center gap-2">
        {PERIODS.map(([value, label]) => (
          <button key={value} type="button" onClick={() => setPeriod(value)} aria-pressed={period === value} className={toggle(period === value)}>
            {label}
          </button>
        ))}
        <span className="mx-1 hidden h-6 w-0.5 bg-line sm:block" />
        <button type="button" onClick={() => setShowRisk((v) => !v)} aria-pressed={showRisk} className={toggle(showRisk)}>
          <span className="mr-1.5 inline-block h-1 w-4 rounded bg-ink align-middle" />Perigo de crash (preto)
        </button>
        <button type="button" onClick={() => setShowCap((v) => !v)} aria-pressed={showCap} className={toggle(showCap)}>
          <span className="mr-1.5 inline-block h-1 w-4 rounded bg-[#2563eb] align-middle" />Pânico de venda (azul)
        </button>
      </div>
      {shown ? (
        <p className="num mb-2 text-base font-extrabold" aria-live="polite">
          {fmtDate(shown.date)} · perigo {shown.crash.toFixed(0)} de 100 · pânico {shown.capitulation.toFixed(0)} de 100 · mercado caiu {shown.drawdown.toFixed(1)}% do topo
        </p>
      ) : null}
      <div
        ref={box}
        className="h-80 w-full touch-pan-y rounded border-2 border-ink md:h-96"
        aria-label="Gráfico interativo do perigo de crash e do pânico de venda desde 1990. Arraste, use a roda do mouse ou pinçe para zoom."
      />
      <p className="mt-1.5 text-sm">Arraste para andar no tempo, roda do mouse ou pinça para zoom, passe o dedo ou o mouse para ver os valores.</p>
    </div>
  );
}
