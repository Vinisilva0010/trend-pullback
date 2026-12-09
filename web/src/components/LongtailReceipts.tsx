"use client";

import { useState } from "react";
import type { LongtailReceipt } from "@/lib/schema";
import { chainChecks, fields, localChecks, short, type Check } from "@/lib/receiptCheck";

type Onchain = { program: string; authority: string; book: string } | null;

type Result = { state: "running" } | { state: "done"; checks: Check[]; recorded: string | null } | { state: "error"; text: string };

const explorer = (address: string) => `https://explorer.solana.com/address/${address}?cluster=devnet`;

function utcTime(seconds: number): string {
  return new Date(seconds * 1000).toISOString().replace("T", " ").slice(0, 16) + " UTC";
}

/** One line saying what the receipt records, from its text. */
export function describe(r: LongtailReceipt): string {
  const f = fields(r.preimage);
  if (r.kind === "scan") return `Daily scan of ${f.day}: ${f.coins} coins looked at, Merkle root ${short(f.root ?? "")}.`;
  if (r.kind === "exit") return `Paper trade closed: ${f.coin}, signal of ${f.signal_day}, entry ${f.entry}, exit ${f.exit} on ${f.exit_day} (${f.how}), result ${Number(f.r).toFixed(2)}R after costs.`;
  const verdict = f.verdict === "passou" ? "the setup that passed the test" : "a setup that did not pass the test (shown for information only)";
  return `Signal: ${f.coin}, ${verdict}, signal day ${f.signal_day}, buy above ${f.trigger}, stop ${f.stop}, target ${f.target}.`;
}

export function LongtailReceipts({ receipts, onchain, scan }: { receipts: LongtailReceipt[]; onchain: Onchain; scan: { day: string; lines: string[] } | null }) {
  const [results, setResults] = useState<Record<number, Result>>({});
  const [chain, setChain] = useState<string | null>(null);
  const byN = new Map(receipts.map((r) => [r.n, r]));
  const newest = [...receipts].sort((a, b) => b.n - a.n);

  async function check(r: LongtailReceipt) {
    setResults((s) => ({ ...s, [r.n]: { state: "running" } }));
    try {
      const day = fields(r.preimage).day;
      const lines = r.kind === "scan" && scan && scan.day === day ? scan.lines : null;
      const checks = await localChecks(r, byN.get(r.n - 1) ?? null, lines);
      let recorded: string | null = null;
      if (onchain) {
        const c = await chainChecks(r, onchain.program, onchain.book);
        checks.push(...c.checks);
        if (c.unixTime && c.slot) recorded = `Recorded on Solana devnet at ${utcTime(c.unixTime)}, slot ${c.slot}.`;
      }
      setResults((s) => ({ ...s, [r.n]: { state: "done", checks, recorded } }));
    } catch (e) {
      setResults((s) => ({ ...s, [r.n]: { state: "error", text: e instanceof Error ? e.message : "the check failed" } }));
    }
  }

  async function checkAll() {
    setChain("Checking…");
    const sorted = [...receipts].sort((a, b) => a.n - b.n);
    let bad = 0;
    for (const r of sorted) {
      const checks = await localChecks(r, byN.get(r.n - 1) ?? null, null);
      if (!checks.every((c) => c.ok)) bad += 1;
    }
    const first = sorted[0]?.n ?? 0;
    setChain(
      bad === 0
        ? sorted.length === 1
          ? `Receipt ${first} hashes correctly and points to the receipt before it.`
          : `All ${sorted.length} receipts (numbers ${first} to ${sorted.at(-1)?.n ?? 0}) hash correctly and each one points to the one before it.`
        : `${bad} of ${sorted.length} receipts failed the check.`,
    );
  }

  if (receipts.length === 0) return <p className="font-bold">No receipt yet.</p>;
  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <button type="button" onClick={() => void checkAll()} className="rounded border-2 border-ink bg-accent px-3 py-2 font-black">
          Check the whole chain in this browser
        </button>
        {chain ? <p className="font-extrabold">{chain}</p> : null}
      </div>
      <ul className="space-y-3">
        {newest.map((r) => {
          const res = results[r.n];
          return (
            <li key={r.n} className="rounded border-2 border-ink p-3">
              <p className="text-lg font-black">
                Receipt {r.n} <span className="ml-1 rounded border-2 border-ink px-1.5 text-sm">{r.kind}</span>
              </p>
              <p className="mt-1 font-bold">{describe(r)}</p>
              <p className="mt-1 break-all font-mono text-sm font-bold">hash {r.hash}</p>
              <details className="mt-1">
                <summary className="cursor-pointer font-extrabold underline">Receipt text (what is hashed)</summary>
                <p className="mt-1 break-all rounded border-2 border-line bg-panel p-2 font-mono text-sm font-bold">{r.preimage}</p>
              </details>
              <div className="mt-2 flex flex-wrap items-center gap-3">
                <button type="button" onClick={() => void check(r)} disabled={res?.state === "running"} className="rounded border-2 border-ink bg-paper px-3 py-1.5 font-black hover:bg-accent-soft">
                  {res?.state === "running" ? "Checking…" : "Check this receipt"}
                </button>
                {r.address ? (
                  <a href={explorer(r.address)} target="_blank" rel="noopener noreferrer" className="font-extrabold underline">
                    Account on Solana Explorer
                  </a>
                ) : null}
              </div>
              {res?.state === "error" ? <p className="mt-2 rounded border-2 border-down bg-down-soft p-2 font-extrabold">Could not reach Solana devnet ({res.text}). The public devnet RPC limits requests: try again in a minute.</p> : null}
              {res?.state === "done" ? (
                <div className={`mt-2 rounded border-2 p-2 ${res.checks.every((c) => c.ok) ? "border-up bg-up-soft" : "border-down bg-down-soft"}`}>
                  <p className="font-black">{res.checks.every((c) => c.ok) ? "Every check passed." : "Some checks failed."}</p>
                  <ul className="mt-1 space-y-1">
                    {res.checks.map((c, i) => (
                      <li key={i} className="break-words font-bold">
                        {c.ok ? "OK" : "FAIL"}: {c.text}
                      </li>
                    ))}
                  </ul>
                  {res.recorded ? <p className="mt-1 font-bold">{res.recorded}</p> : null}
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
    </div>
  );
}
