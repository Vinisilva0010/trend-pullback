"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import type { Longtail, LongtailReceipt } from "@/lib/schema";
import { chainChecks, fields, localChecks, short, type Check } from "@/lib/receiptCheck";

// The public Long Tail page. Light, high-contrast, black bold text; on-chain
// items in violet. The receipt chain strip at the top is the page's one
// strong element: each block is a receipt, linked to the one before it.

const COINGECKO = "https://www.coingecko.com";
const explorer = (address: string) => `https://explorer.solana.com/address/${address}?cluster=devnet`;
const coinPage = (id: string) => `https://www.coingecko.com/en/coins/${encodeURIComponent(id)}`;

type Tab = "receipts" | "scan" | "record" | "method";
const TABS: { id: Tab; label: string }[] = [
  { id: "receipts", label: "Receipts" },
  { id: "scan", label: "Today's scan" },
  { id: "record", label: "Track record" },
  { id: "method", label: "How it was tested" },
];

type Result = { state: "running" } | { state: "done"; checks: Check[]; recorded: string | null } | { state: "error"; text: string };

const SETUP_NAME: Record<string, string> = {
  "gap-long-trend-1d": "Gap buy with the trend",
  "closed-candle-long-trend-1d": "Closed-candle buy (not proven)",
};
const EXIT_NAME: Record<string, string> = { alvo: "Target", stop: "Stop", prazo: "Time limit", target: "Target", time: "Time limit" };

function day(ms: number | null): string {
  if (!ms) return "-";
  return new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
}

function isoDay(text: string | undefined): string {
  if (!text) return "-";
  const ms = Date.parse(`${text}T00:00:00Z`);
  return Number.isNaN(ms) ? text : day(ms);
}

function utc(ms: number): string {
  return `${new Date(ms).toISOString().slice(0, 16).replace("T", " ")} UTC`;
}

function rText(v: number): string {
  return `${v >= 0 ? "+" : ""}${v.toFixed(2)}R`;
}

function usd(text: string): string {
  const v = Number(text);
  if (!Number.isFinite(v)) return text;
  if (v >= 1) return `$${v.toLocaleString("en-US", { maximumFractionDigits: 2 })}`;
  return `$${v.toPrecision(4)}`;
}

function receiptDay(r: LongtailReceipt): string {
  const f = fields(r.preimage);
  return isoDay(r.kind === "scan" ? f.day : r.kind === "exit" ? f.exit_day : f.signal_day);
}

function kindLabel(kind: LongtailReceipt["kind"]): string {
  return kind === "scan" ? "Daily scan" : kind === "exit" ? "Trade closed" : "Signal";
}

/** What a receipt records, in one sentence. */
function summary(r: LongtailReceipt, names: Map<string, TokenInfo>): string {
  const f = fields(r.preimage);
  const coin = names.get(f.coin ?? "")?.name ?? f.coin ?? "";
  if (r.kind === "scan") return `${f.coins} tokens scanned on the daily candle of ${isoDay(f.day)}.`;
  if (r.kind === "exit") return `${coin}: paper trade closed at ${EXIT_NAME[f.how ?? ""]?.toLowerCase() ?? f.how}, ${rText(Number(f.r))} after costs.`;
  const setup = f.verdict === "passou" ? "gap buy with the trend" : "a setup that did not pass the test";
  return `${coin}: ${setup}, buy above ${usd(f.trigger ?? "")}, stop ${usd(f.stop ?? "")}, target ${usd(f.target ?? "")}.`;
}

function receiptToken(r: LongtailReceipt, names: Map<string, TokenInfo>): TokenInfo | null {
  if (r.kind === "scan") return null;
  const id = fields(r.preimage).coin ?? "";
  return names.get(id) ?? { id, name: id, image: null, change_24h: null };
}

function Icon({ ok }: { ok: boolean }) {
  return ok ? (
    <svg viewBox="0 0 20 20" className="mt-0.5 h-5 w-5 shrink-0 text-up" aria-label="passed">
      <circle cx="10" cy="10" r="9" fill="currentColor" />
      <path d="M5.5 10.5l3 3 6-6.5" stroke="#fff" strokeWidth="2.2" fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  ) : (
    <svg viewBox="0 0 20 20" className="mt-0.5 h-5 w-5 shrink-0 text-down" aria-label="failed">
      <circle cx="10" cy="10" r="9" fill="currentColor" />
      <path d="M6.5 6.5l7 7M13.5 6.5l-7 7" stroke="#fff" strokeWidth="2.2" strokeLinecap="round" />
    </svg>
  );
}

type TokenInfo = Longtail["tokens"][number];

function hue(text: string): number {
  let h = 0;
  for (const c of text) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

function symbolOf(name: string): string {
  return (name.split(" ")[0] ?? name).slice(0, 6);
}

/** Token logo from CoinGecko, or a pastel badge with the symbol when there is none. */
function Avatar({ id, name, image, size = 32 }: { id: string; name: string; image?: string | null; size?: number }) {
  const [broken, setBroken] = useState(false);
  const style = { width: size, height: size };
  if (image && !broken) {
    return (
      // eslint-disable-next-line @next/next/no-img-element
      <img
        src={image}
        alt=""
        width={size}
        height={size}
        loading="lazy"
        referrerPolicy="no-referrer"
        onError={() => setBroken(true)}
        className="shrink-0 rounded-full border-2 border-ink bg-paper object-cover"
        style={style}
      />
    );
  }
  const h = hue(id);
  return (
    <span
      aria-hidden
      className="flex shrink-0 items-center justify-center rounded-full border-2 border-ink font-bold text-ink"
      style={{ ...style, fontSize: Math.max(10, size * 0.32), background: `linear-gradient(135deg, hsl(${h} 90% 82%), hsl(${(h + 50) % 360} 90% 70%))` }}
    >
      {symbolOf(name).slice(0, 3)}
    </span>
  );
}

/** Counts up to `to` once, when the page opens. */
function useCountUp(to: number, ms = 900): number {
  const [value, setValue] = useState(0);
  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setValue(to);
      return;
    }
    let frame = 0;
    const start = performance.now();
    const step = (now: number) => {
      const t = Math.min(1, (now - start) / ms);
      setValue(to * (1 - Math.pow(1 - t, 3)));
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [to, ms]);
  return value;
}

function Change({ v }: { v: number | null }) {
  if (v === null) return <span className="text-sm font-semibold">-</span>;
  return (
    <span className={`num text-sm font-bold ${v >= 0 ? "text-up" : "text-down"}`}>
      {v >= 0 ? "▲" : "▼"} {Math.abs(v).toFixed(1)}%
    </span>
  );
}

function CopyButton({ text, label }: { text: string; label: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      type="button"
      onClick={() => {
        void navigator.clipboard?.writeText(text).then(() => {
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        });
      }}
      className="shrink-0 rounded-md border-2 border-ink px-2 py-0.5 text-sm font-bold hover:bg-panel focus-visible:outline-3 focus-visible:outline-chain"
      aria-label={`Copy ${label}`}
    >
      {done ? "Copied" : "Copy"}
    </button>
  );
}

function ChainBadge() {
  return (
    <span aria-hidden className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full border-2 border-chain bg-chain-soft">
      <svg viewBox="0 0 20 20" className="h-5 w-5 text-chain">
        <rect x="2" y="6" width="6" height="8" rx="1.5" fill="none" stroke="currentColor" strokeWidth="2" />
        <rect x="12" y="6" width="6" height="8" rx="1.5" fill="currentColor" />
        <path d="M8 10h4" stroke="currentColor" strokeWidth="2" />
      </svg>
    </span>
  );
}

function KindChip({ kind }: { kind: LongtailReceipt["kind"] }) {
  const style = kind === "scan" ? "border-chain bg-chain-soft" : kind === "signal" ? "border-ink bg-accent-soft" : "border-ink bg-panel";
  return <span className={`inline-block rounded-md border-2 px-2 py-0.5 text-sm font-bold ${style}`}>{kindLabel(kind)}</span>;
}

function RChip({ r }: { r: number | null }) {
  if (r === null) return <span className="rounded-md border-2 border-ink px-2 py-0.5 text-sm font-bold">Open</span>;
  return <span className={`num rounded-md border-2 px-2 py-0.5 text-sm font-bold ${r >= 0 ? "border-up bg-up-soft" : "border-down bg-down-soft"}`}>{rText(r)}</span>;
}

/** The receipt chain as linked blocks, oldest on the left, newest in view. */
function ChainStrip({ receipts, selected, onSelect }: { receipts: LongtailReceipt[]; selected: number | null; onSelect: (n: number) => void }) {
  const ref = useRef<HTMLOListElement>(null);
  const shown = receipts.slice(-24);
  useEffect(() => {
    const el = ref.current;
    if (el) el.scrollLeft = el.scrollWidth;
  }, [shown.length]);
  return (
    <div className="mt-6">
      <div className="mb-2 flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-lg font-bold">Receipt chain on Solana devnet</h2>
        <p className="text-sm font-semibold">Each block holds the hash of the block before it.</p>
      </div>
      <ol ref={ref} className="flex items-stretch overflow-x-auto pb-2" aria-label="Receipt chain">
        {receipts.length > shown.length ? (
          <li className="flex shrink-0 items-center pr-2 text-sm font-bold">{receipts.length - shown.length} earlier</li>
        ) : null}
        {shown.map((r, i) => {
          const active = r.n === selected;
          return (
            <li key={r.n} className="flex shrink-0 items-center">
              {i > 0 || receipts.length > shown.length ? <span aria-hidden className="lt-link h-0.5 w-5 bg-ink" style={{ animationDelay: `${i * 60}ms` }} /> : null}
              <button
                type="button"
                onClick={() => onSelect(r.n)}
                aria-pressed={active}
                style={{ animationDelay: `${i * 60}ms` }}
                className={`lt-rise lt-lift w-40 rounded-lg border-2 p-2.5 text-left focus-visible:outline-3 focus-visible:outline-offset-2 focus-visible:outline-chain ${
                  active ? "border-chain bg-chain-soft" : "border-ink bg-paper hover:bg-panel"
                }`}
              >
                <span className="flex items-center justify-between">
                  <span className="text-xl font-bold">#{r.n}</span>
                  <span className={`h-3 w-3 rounded-full ${i === shown.length - 1 ? "lt-ping" : ""} ${r.kind === "scan" ? "bg-chain" : r.kind === "signal" ? "bg-accent" : "bg-ink"}`} aria-hidden />
                </span>
                <span className="mt-1 block text-sm font-bold">{kindLabel(r.kind)}</span>
                <span className="block text-sm font-semibold">{receiptDay(r)}</span>
                <span className="mt-1 block font-plexmono text-xs font-semibold">{short(r.hash)}</span>
              </button>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function Stat({ value, label, count }: { value: string; label: string; count?: { to: number; format: (v: number) => string } }) {
  return (
    <div className="bg-paper p-4">
      <p className="num text-2xl font-bold md:text-3xl">{count ? <Counted {...count} /> : value}</p>
      <p className="mt-1 text-sm font-semibold leading-snug">{label}</p>
    </div>
  );
}

function Counted({ to, format }: { to: number; format: (v: number) => string }) {
  return <>{format(useCountUp(to))}</>;
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid gap-1 border-b border-line py-2.5 md:grid-cols-[9rem_minmax(0,1fr)] md:gap-4">
      <dt className="text-sm font-bold">{label}</dt>
      <dd className="min-w-0 font-semibold">{children}</dd>
    </div>
  );
}

function ReceiptDetail({
  r,
  names,
  onchain,
  result,
  onCheck,
}: {
  r: LongtailReceipt;
  names: Map<string, TokenInfo>;
  onchain: Longtail["onchain"];
  result: Result | undefined;
  onCheck: () => void;
}) {
  const passed = result?.state === "done" && result.checks.every((c) => c.ok);
  return (
    <article key={r.n} className="lt-rise rounded-lg border-2 border-ink bg-paper p-4" aria-live="polite">
      <div className="flex flex-wrap items-center gap-2">
        {receiptToken(r, names) ? <Avatar {...receiptToken(r, names)!} size={36} /> : <ChainBadge />}
        <h3 className="text-2xl font-bold">Receipt #{r.n}</h3>
        <KindChip kind={r.kind} />
      </div>
      <p className="mt-2 text-lg font-semibold leading-snug">{summary(r, names)}</p>
      <dl className="mt-3">
        <Row label="Hash (SHA-256)">
          <span className="flex items-start gap-2">
            <span className="break-all font-plexmono text-sm">{r.hash}</span>
            <CopyButton text={r.hash} label="hash" />
          </span>
        </Row>
        <Row label="Previous hash">
          <span className="break-all font-plexmono text-sm">{r.n === 1 ? "none (first receipt, all zeros)" : r.prev}</span>
        </Row>
        <Row label="Devnet account">
          {r.address ? (
            <a href={explorer(r.address)} target="_blank" rel="noopener noreferrer" className="break-all font-plexmono text-sm text-chain underline underline-offset-2">
              {r.address}
            </a>
          ) : (
            "Not assigned yet"
          )}
        </Row>
        <Row label="Receipt text">
          <span className="flex items-start gap-2">
            <span className="block min-w-0 break-all rounded-md border-2 border-line bg-panel p-2 font-plexmono text-xs leading-relaxed">{r.preimage}</span>
            <CopyButton text={r.preimage} label="receipt text" />
          </span>
        </Row>
      </dl>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={onCheck}
          disabled={result?.state === "running"}
          className="lt-press rounded-lg border-2 border-chain bg-chain-soft px-4 py-2.5 font-bold hover:bg-paper focus-visible:outline-3 focus-visible:outline-offset-2 focus-visible:outline-chain disabled:opacity-60"
        >
          {result?.state === "running" ? "Checking on devnet…" : "Verify this receipt on devnet"}
        </button>
        <p className="text-sm font-semibold">Runs in your browser: it recomputes the hash and reads the account from Solana devnet.</p>
      </div>
      {result?.state === "error" ? (
        <p className="mt-3 rounded-lg border-2 border-down bg-down-soft p-3 font-bold">
          Solana devnet did not answer ({result.text}). The public devnet RPC limits requests; verify again in a minute.
        </p>
      ) : null}
      {result?.state === "done" ? (
        <div className={`lt-rise mt-3 rounded-lg border-2 p-3 ${passed ? "border-up bg-up-soft" : "border-down bg-down-soft"}`}>
          <p className="text-lg font-bold">{passed ? "Verified: every check passed." : "Some checks failed."}</p>
          <ul className="mt-2 space-y-2">
            {result.checks.map((c, i) => (
              <li key={i} className="lt-rise flex gap-2 break-words font-semibold" style={{ animationDelay: `${i * 90}ms` }}>
                <Icon ok={c.ok} />
                <span className="min-w-0">{c.text}</span>
              </li>
            ))}
          </ul>
          {result.recorded ? <p className="mt-2 font-bold">{result.recorded}</p> : null}
        </div>
      ) : null}
    </article>
  );
}

function ReceiptsPanel({
  data,
  names,
  selected,
  onSelect,
}: {
  data: Longtail;
  names: Map<string, TokenInfo>;
  selected: number | null;
  onSelect: (n: number) => void;
}) {
  const [results, setResults] = useState<Record<number, Result>>({});
  const [chainText, setChainText] = useState<{ ok: boolean; text: string } | null>(null);
  const byN = useMemo(() => new Map(data.receipts.map((r) => [r.n, r])), [data.receipts]);
  const newest = useMemo(() => [...data.receipts].sort((a, b) => b.n - a.n), [data.receipts]);
  const current = (selected !== null ? byN.get(selected) : undefined) ?? newest[0];
  const detailRef = useRef<HTMLDivElement>(null);

  async function check(r: LongtailReceipt) {
    setResults((s) => ({ ...s, [r.n]: { state: "running" } }));
    try {
      const scanDay = fields(r.preimage).day;
      const lines = r.kind === "scan" && data.scan && data.scan.day === scanDay ? data.scan.lines : null;
      const checks = await localChecks(r, byN.get(r.n - 1) ?? null, lines);
      let recorded: string | null = null;
      if (data.onchain) {
        const c = await chainChecks(r, data.onchain.program, data.onchain.book);
        checks.push(...c.checks);
        if (c.unixTime && c.slot) recorded = `Recorded on Solana devnet at ${utc(c.unixTime * 1000)}, slot ${c.slot.toLocaleString("en-US")}.`;
      }
      setResults((s) => ({ ...s, [r.n]: { state: "done", checks, recorded } }));
    } catch (e) {
      setResults((s) => ({ ...s, [r.n]: { state: "error", text: e instanceof Error ? e.message : "no answer" } }));
    }
  }

  async function checkAll() {
    const sorted = [...data.receipts].sort((a, b) => a.n - b.n);
    let bad = 0;
    for (const r of sorted) {
      const checks = await localChecks(r, byN.get(r.n - 1) ?? null, null);
      if (!checks.every((c) => c.ok)) bad += 1;
    }
    const first = sorted[0]?.n ?? 0;
    const last = sorted.at(-1)?.n ?? 0;
    setChainText(
      bad > 0
        ? { ok: false, text: `${bad} of ${sorted.length} receipts failed the check.` }
        : sorted.length === 1
          ? { ok: true, text: `Receipt #${first} hashes correctly and starts the chain.` }
          : { ok: true, text: `All ${sorted.length} receipts, #${first} to #${last}, hash correctly and each one points to the one before it.` },
    );
  }

  if (!current) return <p className="rounded-lg border-2 border-ink p-4 font-bold">No receipt has been written yet.</p>;
  return (
    <div>
      <div className="mb-4 flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => void checkAll()}
          className="lt-press rounded-lg border-2 border-ink bg-accent px-4 py-2.5 font-bold focus-visible:outline-3 focus-visible:outline-offset-2 focus-visible:outline-chain"
        >
          Check the whole chain
        </button>
        {chainText ? (
          <p className="flex gap-2 font-bold">
            <Icon ok={chainText.ok} />
            {chainText.text}
          </p>
        ) : (
          <p className="text-sm font-semibold">Recomputes every hash and link here, without the network.</p>
        )}
      </div>
      <div className="grid gap-4 lg:grid-cols-[minmax(0,22rem)_minmax(0,1fr)]">
        <ul className="order-2 max-h-[34rem] overflow-y-auto rounded-lg border-2 border-ink lg:order-1" aria-label="All receipts">
          {newest.map((r) => {
            const active = r.n === current.n;
            const res = results[r.n];
            return (
              <li key={r.n} className="border-b border-line last:border-b-0">
                <button
                  type="button"
                  onClick={() => {
                    onSelect(r.n);
                    if (window.matchMedia("(max-width: 1023px)").matches) detailRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
                  }}
                  aria-current={active}
                  className={`flex w-full items-start gap-3 p-3 text-left focus-visible:outline-3 focus-visible:-outline-offset-3 focus-visible:outline-chain ${active ? "bg-chain-soft" : "hover:bg-panel"}`}
                >
                  {receiptToken(r, names) ? <Avatar {...receiptToken(r, names)!} size={30} /> : <ChainBadge />}
                  <span className="num w-9 shrink-0 text-lg font-bold">#{r.n}</span>
                  <span className="min-w-0 flex-1">
                    <span className="flex flex-wrap items-center gap-2">
                      <span className="font-bold">{kindLabel(r.kind)}</span>
                      <span className="text-sm font-semibold">{receiptDay(r)}</span>
                      {res?.state === "done" ? <Icon ok={res.checks.every((c) => c.ok)} /> : null}
                    </span>
                    <span className="mt-0.5 block truncate text-sm font-semibold">{summary(r, names)}</span>
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
        <div ref={detailRef} className="order-1 scroll-mt-4 lg:order-2">
          <ReceiptDetail r={current} names={names} onchain={data.onchain} result={results[current.n]} onCheck={() => void check(current)} />
        </div>
      </div>
    </div>
  );
}

function SignalChip({ signal }: { signal: string }) {
  return <span className="inline-block rounded-md border-2 border-ink bg-accent-soft px-2 py-0.5 text-sm font-bold">{SETUP_NAME[signal] ?? signal}</span>;
}

type ScanRow = { id: string; name: string; image: string | null; change: number | null; lastDay: string; close: string; signal: string };

function ScanPanel({ data, names }: { data: Longtail; names: Map<string, TokenInfo> }) {
  const [query, setQuery] = useState("");
  const [onlySignals, setOnlySignals] = useState(false);
  const [all, setAll] = useState(false);
  const rows: ScanRow[] = useMemo(
    () =>
      (data.scan?.lines ?? []).map((l) => {
        const f = fields(l);
        const id = f.coin ?? "";
        const t = names.get(id);
        return { id, name: t?.name ?? id, image: t?.image ?? null, change: t?.change_24h ?? null, lastDay: f.last_day ?? "", close: f.close ?? "", signal: f.signal ?? "none" };
      }),
    [data.scan, names],
  );
  if (!data.scan) return <p className="rounded-lg border-2 border-ink p-4 font-bold">No scan has been published yet.</p>;
  const q = query.trim().toLowerCase();
  const shown = rows.filter((r) => (!onlySignals || r.signal !== "none") && (!q || r.name.toLowerCase().includes(q) || r.id.includes(q)));
  const signals = rows.filter((r) => r.signal !== "none").length;
  const PAGE = 25;
  const visible = all || q || onlySignals ? shown : shown.slice(0, PAGE);
  return (
    <div>
      <p className="max-w-[70ch] font-semibold leading-relaxed">
        {rows.length} tokens on the daily candle of {isoDay(data.scan.day)}, {signals === 0 ? "none of them with a signal" : `${signals} with a signal`}. These exact lines are hashed into a Merkle root that the day&apos;s scan receipt records, so a quiet day is on the record too.
      </p>
      <div className="mt-4 flex flex-wrap items-center gap-3">
        <label className="flex w-full min-w-0 items-center gap-2 rounded-lg border-2 border-ink px-3 py-2 focus-within:outline-3 focus-within:outline-chain md:w-auto md:min-w-80">
          <span className="sr-only">Search tokens</span>
          <svg viewBox="0 0 20 20" className="h-5 w-5 shrink-0" aria-hidden>
            <circle cx="8.5" cy="8.5" r="5.5" stroke="currentColor" strokeWidth="2.2" fill="none" />
            <path d="M13 13l4.5 4.5" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
          </svg>
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search token" className="min-w-0 flex-1 bg-transparent font-semibold outline-none placeholder:text-ink" />
        </label>
        <label className="flex cursor-pointer items-center gap-2 font-bold">
          <input type="checkbox" checked={onlySignals} onChange={(e) => setOnlySignals(e.target.checked)} className="h-5 w-5 accent-chain" />
          Only tokens with a signal
        </label>
      </div>
      <div className="mt-4 overflow-hidden rounded-lg border-2 border-ink">
        <table className="w-full text-left">
          <thead className="border-b-2 border-ink bg-panel">
            <tr>
              <th className="hidden w-12 px-3 py-2.5 text-sm font-bold md:table-cell">#</th>
              <th className="px-3 py-2.5 text-sm font-bold">Token</th>
              <th className="hidden px-3 py-2.5 text-sm font-bold md:table-cell">Last closed day</th>
              <th className="px-3 py-2.5 text-right text-sm font-bold">Close</th>
              <th className="hidden px-3 py-2.5 text-right text-sm font-bold sm:table-cell">24h</th>
              <th className="hidden px-3 py-2.5 text-right text-sm font-bold md:table-cell">Signal</th>
            </tr>
          </thead>
          <tbody>
            {visible.map((r) => (
              <tr key={r.id} className="border-b border-line transition-colors last:border-b-0 hover:bg-panel">
                <td className="num hidden px-3 py-2.5 font-semibold md:table-cell">{rows.indexOf(r) + 1}</td>
                <td className="px-3 py-2.5">
                  <a href={coinPage(r.id)} target="_blank" rel="noopener noreferrer" className="flex items-center gap-2.5 font-bold hover:underline">
                    <Avatar id={r.id} name={r.name} image={r.image} size={30} />
                    <span className="min-w-0">{r.name}</span>
                  </a>
                  {r.signal !== "none" ? (
                    <span className="mt-1 block pl-10 md:hidden">
                      <SignalChip signal={r.signal} />
                    </span>
                  ) : null}
                </td>
                <td className="num hidden px-3 py-2.5 font-semibold md:table-cell">{isoDay(r.lastDay)}</td>
                <td className="num px-3 py-2.5 text-right font-semibold">
                  {usd(r.close)}
                  <span className="block sm:hidden">
                    <Change v={r.change} />
                  </span>
                </td>
                <td className="hidden px-3 py-2.5 text-right sm:table-cell">
                  <Change v={r.change} />
                </td>
                <td className="hidden px-3 py-2.5 text-right md:table-cell">
                  {r.signal === "none" ? <span className="text-sm font-semibold">None</span> : <SignalChip signal={r.signal} />}
                </td>
              </tr>
            ))}
            {shown.length === 0 ? (
              <tr>
                <td colSpan={6} className="px-3 py-6 text-center font-bold">
                  {onlySignals ? "No token signalled on this day." : "No token matches this search."}
                </td>
              </tr>
            ) : null}
          </tbody>
        </table>
      </div>
      {visible.length < shown.length ? (
        <button type="button" onClick={() => setAll(true)} className="mt-3 w-full rounded-lg border-2 border-ink px-4 py-2.5 font-bold hover:bg-panel focus-visible:outline-3 focus-visible:outline-chain">
          Show all {shown.length} tokens
        </button>
      ) : null}
      <p className="mt-2 text-sm font-semibold">Token names, logos and prices: data provided by CoinGecko. Each name opens its CoinGecko page.</p>
    </div>
  );
}

function RecordPanel({ data, byName }: { data: Longtail; byName: Map<string, TokenInfo> }) {
  const tokenOf = (name: string): TokenInfo => byName.get(name) ?? { id: name, name, image: null, change_24h: null };
  const trades = data.book.trades;
  const total = trades.reduce((s, t) => s + t.r, 0);
  const wins = trades.filter((t) => t.r > 0).length;
  return (
    <div className="space-y-8">
      <section>
        <h3 className="text-xl font-bold">Paper book</h3>
        <p className="mt-1 max-w-[70ch] font-semibold leading-relaxed">
          Every signal of the setup that passed goes into a paper account, with no real money and no orders, holding up to five trades at a time. Results are in R: 1R is the loss when the stop is hit. Costs, set by each token&apos;s daily volume, are taken out of every result.
        </p>
        <div className="mt-4 grid grid-cols-2 gap-[2px] overflow-hidden rounded-lg border-2 border-ink bg-ink md:grid-cols-4">
          <Stat value={day(data.book.start_ms)} label="Book started" />
          <Stat value={String(trades.length)} label="Trades closed" />
          <Stat value={trades.length ? rText(total) : "-"} label="Total result" />
          <Stat value={trades.length ? `${wins} of ${trades.length}` : "-"} label="Trades that made money" />
        </div>
        {trades.length === 0 ? (
          <p className="mt-4 rounded-lg border-2 border-ink p-4 font-bold">No paper trade has closed yet. Each one will also get its own receipt on devnet.</p>
        ) : (
          <div className="mt-4 overflow-hidden rounded-lg border-2 border-ink">
            <table className="w-full text-left">
              <thead className="border-b-2 border-ink bg-panel">
                <tr>
                  <th className="px-3 py-2.5 text-sm font-bold">Token</th>
                  <th className="hidden px-3 py-2.5 text-sm font-bold md:table-cell">Entry</th>
                  <th className="px-3 py-2.5 text-sm font-bold">Exit</th>
                  <th className="px-3 py-2.5 text-right text-sm font-bold">Result</th>
                </tr>
              </thead>
              <tbody>
                {[...trades].reverse().map((t) => (
                  <tr key={`${t.asset}-${t.fill_ms}`} className="border-b border-line last:border-b-0">
                    <td className="px-3 py-2.5 font-bold">
                      <span className="flex items-center gap-2.5">
                        <Avatar {...tokenOf(t.asset)} size={28} />
                        {t.asset}
                      </span>
                    </td>
                    <td className="num hidden px-3 py-2.5 font-semibold md:table-cell">{day(t.fill_ms)}</td>
                    <td className="px-3 py-2.5 font-semibold">
                      {EXIT_NAME[t.status] ?? t.status}, {day(t.exit_ms)}
                    </td>
                    <td className="px-3 py-2.5 text-right">
                      <RChip r={t.r} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
      <section>
        <h3 className="text-xl font-bold">Latest trades of the setup on these tokens</h3>
        <p className="mt-1 max-w-[70ch] font-semibold leading-relaxed">The same rule run over the cleaned history of today&apos;s tokens. Trades from before the paper book started are back-test results.</p>
        {data.recent.length === 0 ? (
          <p className="mt-3 font-bold">None.</p>
        ) : (
          <ul className="mt-3 divide-y divide-line rounded-lg border-2 border-ink">
            {data.recent.map((t) => (
              <li key={`${t.entry_ms}-${t.coin}`} className="flex items-center justify-between gap-3 p-3">
                <span className="flex min-w-0 items-center gap-3">
                  <Avatar {...tokenOf(t.coin)} size={34} />
                  <span className="min-w-0">
                  <span className="block font-bold">{t.coin}</span>
                  <span className="block text-sm font-semibold">Entry {day(t.entry_ms)}</span>
                  </span>
                </span>
                <RChip r={t.r} />
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function Bars({ title, trades, setup, base }: { title: string; trades: number; setup: number; base: number }) {
  const max = 0.6;
  const bar = (v: number, cls: string, label: string) => (
    <div className="grid grid-cols-[7.5rem_minmax(0,1fr)_4.5rem] items-center gap-3">
      <span className="text-sm font-bold">{label}</span>
      <span className="relative h-7 rounded-md border-2 border-ink bg-paper">
        <span className={`lt-link absolute inset-y-0 left-0 rounded-sm ${cls}`} style={{ width: `${(Math.max(v, 0) / max) * 100}%` }} />
      </span>
      <span className="num text-right font-bold">{rText(v)}</span>
    </div>
  );
  return (
    <div className="rounded-lg border-2 border-ink p-4">
      <p className="font-bold">{title}</p>
      <p className="text-sm font-semibold">{trades} trades of the setup, average result per trade</p>
      <div className="mt-3 space-y-2">
        {bar(setup, "bg-up", "Gap with trend")}
        {bar(base, "bg-ink", "Any day (base)")}
      </div>
    </div>
  );
}

function MethodPanel() {
  const rules = [
    "Wins in both periods: until October 2024 with at least 30 trades and a clear statistical edge, and from November 2024 with at least 10 trades and a positive average.",
    "Beats the base in both periods: buying on any day with the same stop and target.",
    "Stays positive without its three best tokens.",
    "Stays positive with twice the trading cost.",
    "No single token gives more than half of the trades.",
  ];
  return (
    <div className="space-y-6">
      <p className="max-w-[70ch] font-semibold leading-relaxed">
        39 rules were tested on the full CoinGecko daily history of Solana-issued tokens, dead tokens included: 24 trend and gap setups, 6 capitulation rules and 9 support plans. Each month only uses the tokens that were among the most traded in the 30 days before it, so no rule could see the future. Bad prints and gaps in the data were removed first, and costs were set by each token&apos;s daily volume.
      </p>
      <div className="grid gap-4 md:grid-cols-2">
        <Bars title="Until October 2024" trades={61} setup={0.53} base={0.06} />
        <Bars title="November 2024 onwards" trades={16} setup={0.15} base={-0.08} />
      </div>
      <p className="max-w-[70ch] font-semibold leading-relaxed">
        One rule passed: the daily gap buy with the trend. The period from November 2024 has only 16 trades, so the evidence is still weak; the paper book and its receipts are how it is being followed from here. The other 38 rules did not pass and never send alerts.
      </p>
      <div className="rounded-lg border-2 border-ink p-4">
        <p className="text-lg font-bold">A rule has to meet all of these to pass</p>
        <ul className="mt-2 space-y-2">
          {rules.map((t) => (
            <li key={t} className="flex gap-2 font-semibold">
              <Icon ok />
              <span>{t}</span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

const ORBIT: { x: number; y: number; size: number; delay: number }[] = [
  { x: 6, y: 8, size: 64, delay: 0 },
  { x: 70, y: 2, size: 56, delay: 1.2 },
  { x: 84, y: 40, size: 48, delay: 2.1 },
  { x: 2, y: 56, size: 52, delay: 0.7 },
  { x: 74, y: 76, size: 60, delay: 1.6 },
  { x: 24, y: 84, size: 44, delay: 2.6 },
  { x: 44, y: 0, size: 40, delay: 3.1 },
  { x: 50, y: 88, size: 40, delay: 0.3 },
];

/** Logos of the scanned tokens around the latest receipt. */
function TokenOrbit({ tokens, latest }: { tokens: TokenInfo[]; latest: LongtailReceipt | undefined }) {
  return (
    <div className="relative mx-auto hidden h-[340px] w-full max-w-[420px] md:block" aria-hidden>
      {tokens.slice(0, ORBIT.length).map((t, i) => {
        const o = ORBIT[i]!;
        return (
          <span key={t.id} className="lt-float absolute" style={{ left: `${o.x}%`, top: `${o.y}%`, animationDelay: `${o.delay}s` }}>
            <span className="lt-rise block" style={{ animationDelay: `${200 + i * 80}ms` }}>
              <Avatar {...t} size={o.size} />
            </span>
          </span>
        );
      })}
      {latest ? (
        <div className="lt-rise absolute left-1/2 top-1/2 w-56 -translate-x-1/2 -translate-y-1/2 rounded-xl border-2 border-ink bg-paper p-4 shadow-[6px_6px_0_0_#000]" style={{ animationDelay: "120ms" }}>
          <p className="flex items-center gap-2 text-sm font-bold">
            <span className="lt-ping h-2.5 w-2.5 rounded-full bg-chain" />
            Latest receipt on devnet
          </p>
          <p className="mt-2 text-3xl font-bold">#{latest.n}</p>
          <p className="font-bold">{kindLabel(latest.kind)}</p>
          <p className="text-sm font-semibold">{receiptDay(latest)}</p>
          <p className="mt-2 rounded-md border-2 border-chain bg-chain-soft px-2 py-1 font-plexmono text-xs font-semibold">{short(latest.hash)}</p>
        </div>
      ) : null}
    </div>
  );
}

/** Phone: a row of overlapping logos. */
function TokenStack({ tokens, total }: { tokens: TokenInfo[]; total: number }) {
  const shown = tokens.slice(0, 6);
  return (
    <div className="mt-5 flex items-center md:hidden" aria-hidden>
      {shown.map((t, i) => (
        <span key={t.id} className="lt-rise -ml-2 first:ml-0" style={{ animationDelay: `${i * 70}ms`, zIndex: shown.length - i }}>
          <Avatar {...t} size={40} />
        </span>
      ))}
      {total > shown.length ? <span className="ml-2 font-bold">+{total - shown.length} tokens</span> : null}
    </div>
  );
}

export function LongtailApp({ data }: { data: Longtail }) {
  const [tab, setTab] = useState<Tab>("receipts");
  const [selected, setSelected] = useState<number | null>(null);
  const names = useMemo(() => new Map(data.tokens.map((t) => [t.id, t])), [data.tokens]);
  const byName = useMemo(() => new Map(data.tokens.map((t) => [t.name, t])), [data.tokens]);
  const chain = useMemo(() => [...data.receipts].sort((a, b) => a.n - b.n), [data.receipts]);
  const trades = data.book.trades;
  const total = trades.reduce((s, t) => s + t.r, 0);
  // Logos first, and tokens that signalled today before the rest.
  const featured = useMemo(() => {
    const signalled = new Set((data.scan?.lines ?? []).map((l) => fields(l)).filter((f) => f.signal && f.signal !== "none").map((f) => f.coin));
    return [...data.tokens].sort((a, b) => Number(signalled.has(b.id)) - Number(signalled.has(a.id)) || Number(Boolean(b.image)) - Number(Boolean(a.image)));
  }, [data.tokens, data.scan]);

  return (
    <>
      <section className="grid items-center gap-6 pt-8 md:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)] md:pt-12">
        <div>
          <p className="lt-rise inline-flex items-center gap-2 rounded-full border-2 border-ink bg-paper px-3 py-1 text-sm font-bold">
            <span className="lt-ping h-2.5 w-2.5 rounded-full bg-up" />
            Scans every day after the 00:00 UTC close
          </p>
          <h1 className="lt-rise mt-4 max-w-[20ch] text-3xl font-bold leading-[1.08] md:text-5xl" style={{ animationDelay: "60ms" }}>
            Solana long-tail scanner with a receipt for every call
          </h1>
          <p className="lt-rise mt-4 max-w-[58ch] text-lg font-semibold leading-relaxed" style={{ animationDelay: "120ms" }}>
            After each daily close it scans the most traded Solana-issued tokens with the one rule that passed a test on their whole history. Every signal, every closed paper trade and every day&apos;s scan is hashed into a chain and recorded on Solana devnet before the result is known.
          </p>
          <TokenStack tokens={featured} total={data.tokens.length} />
        </div>
        <TokenOrbit tokens={featured} latest={chain.at(-1)} />
      </section>

      <ChainStrip
        receipts={chain}
        selected={selected ?? chain.at(-1)?.n ?? null}
        onSelect={(n) => {
          setSelected(n);
          setTab("receipts");
        }}
      />

      <div className="mt-6 grid grid-cols-2 gap-[2px] overflow-hidden rounded-lg border-2 border-ink bg-ink md:grid-cols-4">
        <Stat
          value=""
          count={{ to: data.scan?.lines.length ?? 0, format: (v) => String(Math.round(v)) }}
          label={data.scan ? `Tokens scanned, ${isoDay(data.scan.day)}` : "Tokens scanned"}
        />
        <Stat value="" count={{ to: data.receipts.length, format: (v) => String(Math.round(v)) }} label="Receipts in the chain" />
        {trades.length ? <Stat value="" count={{ to: total, format: rText }} label="Paper book result" /> : <Stat value="0 trades" label="Paper book result" />}
        <Stat value="1 of 39" label="Rules that passed the test" />
      </div>

      <div className="mt-8 md:border-b-2 md:border-ink">
        <div role="tablist" aria-label="Sections" className="grid grid-cols-2 gap-2 md:-mb-0.5 md:flex md:gap-1">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              id={`tab-${t.id}`}
              aria-selected={tab === t.id}
              aria-controls={`panel-${t.id}`}
              onClick={() => setTab(t.id)}
              className={`lt-press shrink-0 rounded-lg border-2 px-3 py-2.5 font-bold focus-visible:outline-3 focus-visible:-outline-offset-4 focus-visible:outline-chain md:rounded-b-none md:px-4 ${
                tab === t.id
                  ? "border-chain bg-chain-soft md:border-ink md:border-b-paper md:bg-paper"
                  : "border-ink bg-paper hover:bg-panel md:border-transparent md:bg-transparent"
              }`}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>
      <div key={tab} role="tabpanel" id={`panel-${tab}`} aria-labelledby={`tab-${tab}`} className="lt-rise pt-6">
        {tab === "receipts" ? <ReceiptsPanel data={data} names={names} selected={selected} onSelect={setSelected} /> : null}
        {tab === "scan" ? <ScanPanel data={data} names={names} /> : null}
        {tab === "record" ? <RecordPanel data={data} byName={byName} /> : null}
        {tab === "method" ? <MethodPanel /> : null}
      </div>
    </>
  );
}

export function Attribution() {
  return (
    <a href={COINGECKO} target="_blank" rel="noopener noreferrer" className="whitespace-nowrap rounded-md border-2 border-ink px-2 py-1 text-xs font-bold hover:bg-panel md:px-2.5 md:text-sm">
      Data provided by CoinGecko
    </a>
  );
}

