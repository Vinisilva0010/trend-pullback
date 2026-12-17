import type { Collection } from "./schema";

// Plain-language reading of the live signal collection for /coleta.
// The collection only records; nothing here decides a trade. The
// criterion was written before the data (research/signal-context.md):
// measure the first questions at 100 closed practical buys or
// 12 months of collection, whichever gives a number worth reading.

/** "+2,50R" / "−1,00R" / "0,00R", pt-BR decimal comma. */
export function fmtR(r: number): string {
  const sign = r > 0 ? "+" : r < 0 ? "−" : "";
  return `${sign}${Math.abs(r).toFixed(2).replace(".", ",")}R`;
}

/** "16 de dez de 2026" from a timestamp, in São Paulo time. */
export function datePt(ms: number): string {
  return new Intl.DateTimeFormat("pt-BR", {
    day: "numeric",
    month: "short",
    year: "numeric",
    timeZone: "America/Sao_Paulo",
  })
    .format(ms)
    .replace(/\./g, "");
}

/** "16/12/2026" from an ISO date (YYYY-MM-DD) of a collected row. */
export function isoDatePt(iso: string): string {
  const [y, m, d] = iso.split("-");
  return `${d}/${m}/${y}`;
}

export type CollectionView = {
  /** The answer of the day, first line of the page. */
  headline: string;
  /** Why, in one or two plain sentences. */
  why: string;
  /** 0-100 progress toward the closed-practical-buys target. */
  progressPct: number;
  /** When the 12-month side of the criterion lands, if started. */
  deadlineMs: number | null;
  /** True once either side of the criterion is reached. */
  criterionReached: boolean;
};

export function collectionView(c: Collection | null, nowMs: number): CollectionView {
  if (!c) {
    return {
      headline: "A coleta já grava no seu computador, mas esta página ainda não recebeu os números.",
      why: "Os números chegam na rodada diária das 21h15, depois que você aprovar esta mudança e puxar o código novo (git pull) no computador onde a ferramenta roda. Até lá, nada aqui é número de verdade: é só o desenho da página.",
      progressPct: 0,
      deadlineMs: null,
      criterionReached: false,
    };
  }
  const target = c.target_closed;
  const progressPct = target > 0 ? Math.min(100, (c.closed_practical / target) * 100) : 0;
  const deadlineMs =
    c.started_ms == null
      ? null
      : (() => {
          const d = new Date(c.started_ms);
          d.setMonth(d.getMonth() + c.target_months);
          return d.getTime();
        })();
  const byCount = c.closed_practical >= target && target > 0;
  const byTime = deadlineMs != null && nowMs >= deadlineMs;
  const criterionReached = byCount || byTime;

  if (c.signals === 0 && !criterionReached) {
    return {
      headline: "Coleta começou. Ainda é cedo para concluir qualquer coisa.",
      why:
        c.closed_practical > 0
          ? `Nenhum sinal novo foi coletado ainda, mas ${c.closed_practical} compras práticas de sinais anteriores à coleta já fecharam e contam para o total. Cada rodada diária das 21h15 grava os sinais novos.`
          : "Nenhum sinal do setup diário foi coletado ainda. Cada rodada diária das 21h15 grava os sinais novos e manda as contagens para esta página.",
      progressPct,
      deadlineMs,
      criterionReached,
    };
  }
  if (criterionReached) {
    return {
      headline: "A coleta chegou no ponto de medir.",
      why: byCount
        ? `Já são ${c.closed_practical} compras práticas fechadas coletadas ao vivo, o número combinado antes de coletar. Agora dá para medir as primeiras perguntas, uma por vez, sem mudar regra nenhuma no escuro.`
        : `Já se passaram ${c.target_months} meses de coleta, o prazo combinado antes de coletar. Agora dá para medir as primeiras perguntas, uma por vez, sem mudar regra nenhuma no escuro.`,
      progressPct,
      deadlineMs,
      criterionReached,
    };
  }
  const missing = target - c.closed_practical;
  return {
    headline: "Coleta andando. Ainda é cedo para concluir qualquer coisa.",
    why: `${c.signals} ${c.signals === 1 ? "sinal coletado" : "sinais coletados"} até agora e ${c.closed_practical} de ${target} compras práticas fechadas. Faltam ${missing} para o ponto de medir, ou até ${deadlineMs ? datePt(deadlineMs) : "completar 12 meses de coleta"}, o que vier primeiro com número que preste.`,
    progressPct,
    deadlineMs,
    criterionReached,
  };
}

/** What each collected stage means, in everyday words. */
export const STAGE_WORDS: Record<Collection["recent"][number]["kind"], string> = {
  sinal: "sinal apareceu",
  entrou: "preço passou do gatilho",
  pratica: "compra prática decidida",
  saiu: "trade fechou",
};
