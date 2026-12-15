"use client";

import { useState } from "react";
import type { Quality } from "@/lib/schema";

export type ComponentValue = { label: string; points: number; weight: number };

const clamp = (v: number, max = 100) => Math.max(0, Math.min(max, v));

function tone(score: number): string {
  if (score >= 70) return "bg-down text-white";
  if (score >= 50) return "bg-[#b45309] text-white";
  if (score >= 30) return "bg-accent text-ink";
  return "bg-up text-white";
}

/** Big visual meter: number, band chip and a green-to-red bar with a mark. */
export function Gauge({
  title,
  value,
  unit,
  band,
  scale = 100,
  detail,
}: {
  title: string;
  value: number | null;
  unit: string;
  band: string;
  scale?: number;
  detail?: string;
}) {
  const pct = value == null ? 0 : clamp((value / scale) * 100);
  return (
    <section className="rounded border-2 border-ink p-4" aria-label={`${title}: ${value == null ? "sem dado" : `${value.toFixed(0)}${unit}`}, ${band}`}>
      <div className="flex items-start justify-between gap-2">
        <h2 className="text-base font-black uppercase tracking-wide">{title}</h2>
        <span className={`rounded px-2.5 py-1 text-sm font-black ${value == null ? "bg-panel" : tone((value / scale) * 100)}`}>{band}</span>
      </div>
      <p className="num mt-1 text-6xl font-black leading-none">
        {value == null ? "—" : value.toFixed(0)}
        <span className="text-2xl font-extrabold">{unit}</span>
      </p>
      <div
        className="relative mt-3 h-5 rounded border-2 border-ink"
        style={{ background: "linear-gradient(90deg, #0b8f5a 0%, #f0b90b 45%, #b45309 65%, #d9304a 100%)" }}
        aria-hidden="true"
      >
        {value != null ? (
          <span className="absolute -top-1.5 h-7 w-2 -translate-x-1/2 rounded border border-paper bg-ink" style={{ left: `${pct}%` }} />
        ) : null}
      </div>
      <div className="num mt-1 flex justify-between text-xs font-extrabold">
        <span>0</span>
        <span>{scale / 2}</span>
        <span>{scale}</span>
      </div>
      {detail ? <p className="mt-1 text-sm font-bold">{detail}</p> : null}
    </section>
  );
}

const LADDER: [number, number][] = [[15, 50], [25, 60], [35, 70], [45, 80], [55, 90]];

/** The conservative ladder as five steps: released, next, waiting. */
export function LadderSteps({
  released,
  drawdown,
  capScore,
}: {
  released: number;
  drawdown: number | null;
  capScore: number | null;
}) {
  const fired = Math.round(released * 5);
  const next = LADDER[fired];
  return (
    <section className="rounded border-2 border-ink p-4" aria-label="Escada conservadora de compra em tranches">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-xl font-black">Escada de compra</h2>
        <p className="num text-lg font-extrabold">
          {fired === 0 ? "nenhuma tranche liberada" : `${(released * 100).toFixed(0)}% do caixa liberado`}
        </p>
      </div>
      <div className="mt-3 flex items-end gap-1.5 sm:gap-2">
        {LADDER.map(([dd, score], i) => {
          const state = i < fired ? "liberada" : i === fired ? "próxima" : "esperando";
          const cls =
            state === "liberada"
              ? "bg-up text-white"
              : state === "próxima"
                ? "bg-accent-soft ring-4 ring-accent"
                : "bg-panel opacity-50";
          return (
            <div
              key={dd}
              className={`flex flex-1 flex-col items-center justify-end rounded border-2 border-ink px-1 py-2 text-center ${cls}`}
              style={{ height: `${104 + i * 22}px` }}
              title={`Tranche ${i + 1}: 20% do caixa em queda de ${dd}% com capitulação ${score} — ${state}`}
            >
              <span className="num text-xl font-black sm:text-2xl">20%</span>
              <span className="num text-xs font-extrabold sm:text-sm">queda {dd}%</span>
              <span className="num text-xs font-extrabold sm:text-sm">cap. {score}</span>
              <span className="mt-1 text-[11px] font-black uppercase">{state}</span>
            </div>
          );
        })}
      </div>
      {next ? (
        <p className="num mt-3 text-base font-extrabold">
          Próxima: falta{" "}
          {drawdown == null ? `queda de ${next[0]}%` : `a queda ir de ${drawdown.toFixed(1)}% para ${next[0]}%`}
          {" e "}
          {capScore == null ? `capitulação ${next[1]}` : `a capitulação de ${capScore.toFixed(0)} para ${next[1]}`}
          . Os dois juntos.
        </p>
      ) : (
        <p className="mt-3 text-base font-extrabold">Todas as tranches liberadas neste episódio.</p>
      )}
    </section>
  );
}

const EXPLAIN: [string, string][] = [
  ["queda desde o topo", "quanto o S&P 500 já caiu do ponto mais alto de 3 anos"],
  ["média de 200 dias", "preço abaixo da tendência longa"],
  ["volatilidade realizada", "tamanho dos movimentos recentes"],
  ["percentil", "VIX comparado com os últimos 5 anos"],
  ["VIX curto", "medo imediato maior que o medo de 3 meses"],
  ["VIX", "preço do seguro contra queda; sobe quando o medo sobe"],
  ["RSI", "abaixo de 30 é sobrevendido"],
  ["curva de juros", "juros longos abaixo dos curtos, sinal clássico de aperto"],
  ["dólar", "dólar forte aperta o mundo inteiro"],
  ["velocidade", "queda rápida em 20 ou 60 pregões"],
  ["volume", "volume concentrado nos dias de queda"],
];

function explain(label: string): string {
  return EXPLAIN.find(([key]) => label.toLowerCase().includes(key))?.[1] ?? label;
}

/** Score components as bars: current points, weight chip, one-line title. */
export function ComponentBars({
  title,
  components,
  fallback,
}: {
  title: string;
  components: ComponentValue[];
  fallback: [string, number][];
}) {
  const rows: ComponentValue[] = components.length
    ? components
    : fallback.map(([label, weight]) => ({ label, points: -1, weight }));
  return (
    <div>
      <h3 className="mb-2 text-lg font-black">{title}</h3>
      <ul className="space-y-2.5">
        {rows.map((c) => (
          <li key={c.label} title={`${c.label}: ${explain(c.label)}`}>
            <div className="flex items-baseline justify-between gap-2">
              <span className="font-bold capitalize">{c.label}</span>
              <span className="num shrink-0 text-sm font-extrabold">
                {c.points >= 0 ? `${c.points.toFixed(0)} pts · ` : ""}peso {c.weight.toFixed(0)}
              </span>
            </div>
            <div className="mt-0.5 h-3.5 overflow-hidden rounded border border-ink bg-panel" aria-hidden="true">
              <div
                className={`h-full ${c.points < 0 ? "bg-line" : c.points >= 70 ? "bg-down" : c.points >= 50 ? "bg-[#b45309]" : c.points >= 30 ? "bg-accent" : "bg-up"}`}
                style={{ width: `${c.points < 0 ? c.weight * 4 : clamp(c.points)}%` }}
              />
            </div>
          </li>
        ))}
      </ul>
      {components.length === 0 ? (
        <p className="mt-2 text-sm font-bold">Barra cinza é só o peso. Os pontos de hoje chegam na próxima rodada da ferramenta.</p>
      ) : null}
    </div>
  );
}

type Sort = "qualidade" | "queda";

/** Fallen quality names as cards with score and drawdown bars. */
export function QualityGrid({ quality }: { quality: Quality | null }) {
  const [sort, setSort] = useState<Sort>("qualidade");
  const rows = [...(quality?.shortlist ?? [])].sort((a, b) =>
    sort === "qualidade" ? b.score - a.score : Math.abs(b.drawdown_pct) - Math.abs(a.drawdown_pct),
  );
  const btn = (active: boolean) =>
    `rounded border-2 border-ink px-3 py-1.5 text-sm font-extrabold ${active ? "bg-ink text-paper" : "bg-paper"}`;
  return (
    <div>
      <div className="mb-3 flex flex-wrap gap-2" role="group" aria-label="Ordenar lista de qualidade">
        <button type="button" className={btn(sort === "qualidade")} aria-pressed={sort === "qualidade"} onClick={() => setSort("qualidade")}>
          Maior qualidade
        </button>
        <button type="button" className={btn(sort === "queda")} aria-pressed={sort === "queda"} onClick={() => setSort("queda")}>
          Maior queda
        </button>
      </div>
      {rows.length ? (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {rows.map((r) => (
            <li key={r.ticker} className="rounded border-2 border-ink p-3" title={`${r.ticker}: maior peso ${r.top}`}>
              <div className="flex items-baseline justify-between">
                <span className="text-2xl font-black">{r.ticker}</span>
                <span className={`num rounded px-2 py-0.5 text-lg font-black ${tone(100 - r.score)}`}>{r.score.toFixed(0)}</span>
              </div>
              <p className="mt-2 text-xs font-extrabold uppercase">Qualidade</p>
              <div className="h-3 overflow-hidden rounded border border-ink bg-panel" aria-hidden="true">
                <div className="h-full bg-up" style={{ width: `${clamp(r.score)}%` }} />
              </div>
              <p className="num mt-2 text-xs font-extrabold uppercase">Queda do topo −{Math.abs(r.drawdown_pct).toFixed(1)}%</p>
              <div className="h-3 overflow-hidden rounded border border-ink bg-panel" aria-hidden="true">
                <div className="h-full bg-down" style={{ width: `${clamp(Math.abs(r.drawdown_pct))}%` }} />
              </div>
              <p className="mt-2 text-sm font-bold">Maior peso: {r.top}</p>
            </li>
          ))}
          <li className="rounded border-2 border-dashed border-down bg-down-soft p-3" title="Oracle: exemplo de veto do estudo">
            <div className="flex items-baseline justify-between">
              <span className="text-2xl font-black">ORCL</span>
              <span className="rounded bg-down px-2 py-0.5 text-lg font-black text-white">VETO</span>
            </div>
            <p className="mt-2 font-bold">Exemplo do estudo: capex perto da receita, caixa livre negativo, dívida acima de US$ 130 bi.</p>
            <p className="mt-1 text-sm font-bold">Qualidade abaixo de 60: fora da lista.</p>
          </li>
        </ul>
      ) : (
        <p className="rounded border-2 border-ink bg-accent-soft p-4 font-bold">
          Nenhuma empresa caiu 20%+ com qualidade 60+ nesta rodada, ou o dado ainda não chegou.
        </p>
      )}
    </div>
  );
}
