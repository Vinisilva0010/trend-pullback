"use client";

import { ColorType, createChart, LineSeries, type UTCTimestamp } from "lightweight-charts";
import { useEffect, useRef } from "react";
import type { CrashHistoryPoint } from "@/lib/crashHistory";

/** Monthly worst day of both scores since 1990, with the 50 and 70 lines. */
export function CrashChart({ points }: { points: CrashHistoryPoint[] }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    if (!el || points.length < 2) return;
    const chart = createChart(el, {
      autoSize: true,
      layout: { background: { type: ColorType.Solid, color: "#ffffff" }, textColor: "#000000", fontSize: 13 },
      grid: { vertLines: { visible: false }, horzLines: { color: "#efefef" } },
      rightPriceScale: { borderColor: "#000000" },
      timeScale: { borderColor: "#000000" },
      localization: { locale: "pt-BR" },
      handleScroll: false,
      handleScale: false,
    });
    const toTime = (date: string) => (Date.parse(`${date}T12:00:00Z`) / 1000) as UTCTimestamp;
    const crash = chart.addSeries(LineSeries, { color: "#000000", lineWidth: 3, title: "risco" });
    crash.setData(points.map((p) => ({ time: toTime(p.date), value: p.crash })));
    crash.createPriceLine({ price: 70, color: "#b91c1c", lineWidth: 2, title: "70 crash" });
    crash.createPriceLine({ price: 50, color: "#b45309", lineWidth: 2, title: "50 estresse" });
    const cap = chart.addSeries(LineSeries, { color: "#2563eb", lineWidth: 2, title: "capitulação" });
    cap.setData(points.map((p) => ({ time: toTime(p.date), value: p.capitulation })));
    chart.timeScale().fitContent();
    return () => chart.remove();
  }, [points]);
  return <div ref={box} className="h-72 w-full rounded border-2 border-ink" aria-label="Gráfico dos escores de risco e capitulação desde 1990" />;
}
