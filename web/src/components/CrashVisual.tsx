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
    <section className="rounded border-2 border-ink p-4" aria-label="Escada de compra em 5 partes do dinheiro">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-xl font-black">As 5 partes do dinheiro</h2>
        <p className="num text-lg font-extrabold">
          {fired === 0 ? "nenhuma parte comprada ainda" : `${(released * 100).toFixed(0)}% do dinheiro já comprado`}
        </p>
      </div>
      <div className="mt-3 flex items-end gap-1.5 sm:gap-2">
        {LADDER.map(([dd, score], i) => {
          const state = i < fired ? "já passou" : i === fired ? "é a próxima" : "falta muito";
          const cls =
            state === "já passou"
              ? "bg-up text-white"
              : state === "é a próxima"
                ? "bg-accent-soft ring-4 ring-accent"
                : "bg-panel opacity-50";
          return (
            <div
              key={dd}
              className={`flex flex-1 flex-col items-center justify-end rounded border-2 border-ink px-1 py-2 text-center ${cls}`}
              style={{ height: `${104 + i * 22}px` }}
              title={`Parte ${i + 1}: comprar 20% do dinheiro quando o mercado tiver caído ${dd}% e o pânico estiver em ${score} — ${state}`}
            >
              <span className="text-xs font-black uppercase">{i + 1}ª parte</span><span className="num text-xl font-black sm:text-2xl">20%</span>
              <span className="num text-xs font-extrabold sm:text-sm">se cair {dd}%</span>
              <span className="num text-xs font-extrabold sm:text-sm">pânico {score}</span>
              <span className="mt-1 text-[11px] font-black uppercase">{state}</span>
            </div>
          );
        })}
      </div>
      {next ? (
        <p className="num mt-3 text-base font-extrabold">
          Para a próxima parte, falta:{" "}
          {drawdown == null ? `o mercado cair ${next[0]}%` : `o mercado cair de ${drawdown.toFixed(1)}% para ${next[0]}%`}
          {" e "}
          {capScore == null ? `o pânico chegar a ${next[1]}` : `o pânico subir de ${capScore.toFixed(0)} para ${next[1]}`}
          . Os dois juntos, aí compra só essa parte e volta a esperar.
        </p>
      ) : (
        <p className="mt-3 text-base font-extrabold">As 5 partes já foram compradas neste episódio. Agora é esperar a recuperação.</p>
      )}
    </section>
  );
}

const EXPLAIN: [string, string][] = [
  ["queda desde o topo", "Quanto o mercado americano já caiu do ponto mais alto dos últimos 3 anos. Quanto maior, mais desconto."],
  ["média de 200 dias", "Preço abaixo da média de 200 dias quer dizer tendência de queda, não só um dia ruim."],
  ["volatilidade realizada", "Se o mercado está balançando muito de um dia para o outro."],
  ["percentil", "O medo de hoje comparado com os últimos 5 anos. Perto de 100 é medo raro."],
  ["VIX curto", "Medo de agora maior que o medo daqui a 3 meses é sinal de pânico, não de preocupação."],
  ["VIX", "É o preço do seguro contra queda. Sobe quando o medo sobe."],
  ["RSI", "Abaixo de 30, muita gente já vendeu. Perto de 0, quase todo mundo já saiu."],
  ["curva de juros", "Juros de longo prazo abaixo dos de curto prazo é sinal clássico de aperto vindo."],
  ["dólar", "Dólar forte aperta empresas e países endividados no mundo inteiro."],
  ["velocidade", "Queda rápida assusta mais e força venda de quem está alavancado."],
  ["volume", "Muita gente vendendo nos dias de queda é sinal de desistência."],
];

const PLAIN: [string, string][] = [
  ["queda desde o topo", "Quanto o mercado já caiu"],
  ["média de 200 dias", "Abaixo da tendência longa"],
  ["volatilidade realizada", "Tamanho dos solavancos recentes"],
  ["percentil", "Medo comparado com 5 anos"],
  ["VIX curto", "Medo de agora maior que o de 3 meses"],
  ["VIX", "Preço do seguro contra queda"],
  ["RSI", "Mercado vendido demais"],
  ["curva de juros", "Juros apertando a economia"],
  ["dólar", "Dólar subindo"],
  ["velocidade", "Velocidade da queda"],
  ["volume", "Muita venda nos dias de queda"],
];

function plainLabel(label: string): string {
  return PLAIN.find(([key]) => label.toLowerCase().includes(key))?.[1] ?? label;
}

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
              <span className="font-bold">{plainLabel(c.label)}</span>
              <span className="num shrink-0 text-sm font-extrabold">
                {c.points >= 0 ? `força hoje ${c.points.toFixed(0)} de 100 · ` : ""}vale {c.weight.toFixed(0)} da nota final
              </span>
            </div>
            <p className="text-sm font-bold opacity-80">{explain(c.label)}</p>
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
        <p className="mt-2 text-sm font-bold">Barra cinza mostra só quanto esse pedaço vale na nota. A força de hoje aparece na próxima rodada da ferramenta.</p>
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
      <div className="mb-3 flex flex-wrap gap-2" role="group" aria-label="Ordenar a lista de empresas">
        <button type="button" className={btn(sort === "qualidade")} aria-pressed={sort === "qualidade"} onClick={() => setSort("qualidade")}>
          Empresas melhores
        </button>
        <button type="button" className={btn(sort === "queda")} aria-pressed={sort === "queda"} onClick={() => setSort("queda")}>
          Que caíram mais
        </button>
      </div>
      {rows.length ? (
        <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {rows.map((r) => (
            <li key={r.ticker} className="rounded border-2 border-ink p-3" title={`${r.ticker}: ponto mais forte ${r.top}`}>
              <div className="flex items-baseline justify-between">
                <span className="text-2xl font-black">{r.ticker}</span>
                <span className={`num rounded px-2 py-0.5 text-lg font-black ${tone(100 - r.score)}`}>{r.score.toFixed(0)}</span>
              </div>
              <p className="mt-2 text-xs font-extrabold uppercase">Nota da empresa (caixa, lucro, dívida)</p>
              <div className="h-3 overflow-hidden rounded border border-ink bg-panel" aria-hidden="true">
                <div className="h-full bg-up" style={{ width: `${clamp(r.score)}%` }} />
              </div>
              <p className="num mt-2 text-xs font-extrabold uppercase">Caiu do topo −{Math.abs(r.drawdown_pct).toFixed(1)}%</p>
              <div className="h-3 overflow-hidden rounded border border-ink bg-panel" aria-hidden="true">
                <div className="h-full bg-down" style={{ width: `${clamp(Math.abs(r.drawdown_pct))}%` }} />
              </div>
              <p className="mt-2 text-sm font-bold">Ponto mais forte: {r.top}</p>
            </li>
          ))}
          <li className="rounded border-2 border-dashed border-down bg-down-soft p-3" title="Oracle: exemplo de empresa para não comprar no crash">
            <div className="flex items-baseline justify-between">
              <span className="text-2xl font-black">ORCL</span>
              <span className="rounded bg-down px-2 py-0.5 text-lg font-black text-white">NÃO COMPRAR</span>
            </div>
            <p className="mt-2 font-bold">Depende de empréstimo para crescer: gasta quase tudo que fatura, caixa livre negativo, dívida acima de US$ 130 bilhões.</p>
            <p className="mt-1 text-sm font-bold">Nota abaixo de 60. No crash, empresa assim pode não voltar.</p>
          </li>
        </ul>
      ) : (
        <p className="rounded border-2 border-ink bg-accent-soft p-4 font-bold">
          Nenhuma empresa boa caiu 20% ou mais nesta rodada, ou o dado de hoje ainda não chegou.
        </p>
      )}
    </div>
  );
}
