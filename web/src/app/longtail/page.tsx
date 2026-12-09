import type { Metadata } from "next";
import { Attribution, LongtailApp } from "@/components/LongtailApp";
import { getLongtail } from "@/lib/data";

// Public page for the Long Tail hackathon: no login, public data only.

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Long-Tail Pullback Radar",
  description:
    "Solana long-tail tokens scanned after every daily close with the one rule that passed a test on their whole history, with every signal recorded on Solana devnet before its result is known.",
};

function utc(ms: number): string {
  return `${new Date(ms).toISOString().slice(0, 16).replace("T", " ")} UTC`;
}

function Mark() {
  // Three linked blocks: the receipt chain.
  return (
    <svg viewBox="0 0 36 20" className="h-6 w-11" aria-hidden>
      <rect x="1" y="4" width="10" height="12" rx="2.5" fill="none" stroke="currentColor" strokeWidth="2.2" />
      <rect x="13" y="4" width="10" height="12" rx="2.5" fill="none" stroke="currentColor" strokeWidth="2.2" />
      <rect x="25" y="4" width="10" height="12" rx="2.5" fill="#4327d9" stroke="#4327d9" strokeWidth="2.2" />
    </svg>
  );
}

export default async function LongtailPage() {
  const data = await getLongtail();
  return (
    <>
      <header className="z-20 border-b-2 border-ink bg-paper md:sticky md:top-0">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-x-3 gap-y-2 px-4 py-3">
          <p className="flex min-w-0 items-center gap-2 text-base font-bold md:text-lg">
            <Mark />
            <span>Long-Tail Pullback Radar</span>
          </p>
          <div className="flex shrink-0 items-center gap-2">
            <span className="hidden rounded-md border-2 border-chain bg-chain-soft px-2.5 py-1 text-sm font-bold md:inline">Solana devnet</span>
            <Attribution />
          </div>
        </div>
      </header>
      <div className="relative">
        <div className="lt-aurora" style={{ height: 720 }} aria-hidden>
          <span />
          <span />
          <span />
        </div>
        <div className="lt-dots" style={{ height: 720 }} aria-hidden />
      <main className="relative mx-auto max-w-6xl px-4 pb-16">
        {data ? (
          <>
            <LongtailApp data={data} />
            <p className="mt-10 text-sm font-semibold">
              Updated {utc(data.generated_ms)}, universe of {data.month}.
            </p>
          </>
        ) : (
          <p className="mt-8 rounded-lg border-2 border-ink p-4 text-lg font-bold">Nothing has been published yet. The first daily run fills this page.</p>
        )}
      </main>
      </div>
      <footer className="border-t-2 border-ink">
        <div className="mx-auto flex max-w-6xl flex-col gap-3 px-4 py-6 md:flex-row md:items-center md:justify-between">
          <p className="max-w-[60ch] font-semibold">Research tool with a paper account only. It places no orders, and nothing here is a recommendation to trade.</p>
          <Attribution />
        </div>
      </footer>
    </>
  );
}
