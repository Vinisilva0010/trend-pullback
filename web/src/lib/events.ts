// Event calendar page data: the next known-date US events and what the
// history measured around them. Future dates mirror config/events.csv
// (BLS release schedule and Federal Reserve FOMC calendar, through
// 2027; FOMC 2027 revised by the Fed on 2026-11-12: Oct 26-27 has
// no rate decision, last decision Nov 17). Measured numbers come from `tp event-study --from 2016-01-01`
// (research/event-calendar.md, evento-resultado.txt), run 16 Dec 2026:
// 87 FOMC and 129 CPI events with a session, 2016-2026. Observation
// only: nothing here changes a signal, an alert or a book.

export type CalendarEvent = {
  kind: "fomc" | "cpi";
  /** Decision/release day, YYYY-MM-DD (US date). */
  date: string;
  label: string;
};

export const UPCOMING_EVENTS: CalendarEvent[] = [
  { kind: "cpi", date: "2027-01-13", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-01-27", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-02-11", label: "Inflação dos EUA (CPI)" },
  { kind: "cpi", date: "2027-03-10", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-03-17", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-04-13", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-04-28", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-05-12", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-06-09", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-06-10", label: "Inflação dos EUA (CPI)" },
  { kind: "cpi", date: "2027-07-14", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-07-28", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-08-11", label: "Inflação dos EUA (CPI)" },
  { kind: "cpi", date: "2027-09-14", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-09-15", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-10-14", label: "Inflação dos EUA (CPI)" },
  { kind: "cpi", date: "2027-11-10", label: "Inflação dos EUA (CPI)" },
  { kind: "fomc", date: "2027-11-17", label: "Decisão de juros do Fed (FOMC)" },
  { kind: "cpi", date: "2027-12-10", label: "Inflação dos EUA (CPI)" },
];

const DAY_MS = 24 * 3600 * 1000;

export function eventMs(event: CalendarEvent): number {
  return Date.parse(`${event.date}T12:00:00Z`);
}

/** Calendar date (YYYY-MM-DD) in São Paulo, where Vini reads the page. */
function saoPauloDate(now: number): string {
  return new Intl.DateTimeFormat("en-CA", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    timeZone: "America/Sao_Paulo",
  }).format(now);
}

/** The next event of each kind and the next event overall, from `now`.
 * An event counts as upcoming through its whole São Paulo calendar
 * day and is gone the next morning; days are calendar days. */
export function nextEvents(now: number): {
  next: CalendarEvent | null;
  nextFomc: CalendarEvent | null;
  nextCpi: CalendarEvent | null;
  daysToNext: number | null;
} {
  const today = saoPauloDate(now);
  const future = UPCOMING_EVENTS.filter((e) => e.date >= today);
  const next = future[0] ?? null;
  return {
    next,
    nextFomc: future.find((e) => e.kind === "fomc") ?? null,
    nextCpi: future.find((e) => e.kind === "cpi") ?? null,
    daysToNext: next
      ? Math.max(0, Math.round((eventMs(next) - Date.parse(`${today}T12:00:00Z`)) / DAY_MS))
      : null,
  };
}

/** Typical (median) absolute move on the event day vs a normal day, %. */
export const DAY_MOVE: { market: string; fomc: number; cpi: number; normal: number }[] = [
  { market: "S&P 500", fomc: 0.53, cpi: 0.5, normal: 0.5 },
  { market: "Nasdaq", fomc: 0.53, cpi: 0.68, normal: 0.67 },
  { market: "BTC", fomc: 1.65, cpi: 1.84, normal: 1.81 },
];

/** Daily setup practical buys inside vs outside the combined window. */
export const TRADE_SPLIT = {
  inside: { trades: 322, meanR: 0.3, worstTwentyR: -16.5 },
  outside: { trades: 156, meanR: 0.42, worstTwentyR: -11.4 },
  all: { trades: 478, meanR: 0.34, worstTwentyR: -15.5 },
  firstHalf: { insideMeanR: 0.33, outsideMeanR: 0.37 },
  secondHalf: { insideMeanR: 0.16, outsideMeanR: 0.56 },
  windowSharePct: 67,
};
