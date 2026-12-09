import type { Metadata } from "next";
import { LongtailReceipts } from "@/components/LongtailReceipts";
import { getLongtail } from "@/lib/data";

// Public page for the Long Tail hackathon: no login, public data only.

export const dynamic = "force-dynamic";

export const metadata: Metadata = {
  title: "Long-Tail Pullback Radar",
  description: "Solana long-tail tokens scanned every day with the one setup that passed a history test, and every signal recorded on Solana devnet before its result is known.",
};

const COINGECKO = "https://www.coingecko.com/en/api";
const explorer = (address: string) => `https://explorer.solana.com/address/${address}?cluster=devnet`;

function day(ms: number | null): string {
  return ms ? new Date(ms).toISOString().slice(0, 10) : "-";
}

const EXIT: Record<string, string> = { alvo: "target", stop: "stop", prazo: "time limit" };

function r(v: number): string {
  return `${v >= 0 ? "+" : ""}${v.toFixed(2)}R`;
}

function Attribution() {
  return (
    <p className="font-black">
      Data by{" "}
      <a href={COINGECKO} target="_blank" rel="noopener noreferrer" className="underline">
        CoinGecko API
      </a>
    </p>
  );
}

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="mt-8">
      <h2 className="mb-2 text-2xl font-black">{title}</h2>
      {children}
    </section>
  );
}

type ScanRow = { coin: string; lastDay: string; close: string; signal: string };

function scanRows(lines: string[]): ScanRow[] {
  return lines.map((l) => {
    const f = Object.fromEntries(l.split("|").map((p) => p.split("=") as [string, string]));
    return { coin: f.coin ?? "", lastDay: f.last_day ?? "", close: f.close ?? "", signal: f.signal ?? "" };
  });
}

export default async function LongtailPage() {
  const data = await getLongtail();
  return (
    <main className="mx-auto max-w-4xl px-4 pb-16 pt-6 text-ink">
      <header className="border-b-2 border-ink pb-4">
        <h1 className="text-3xl font-black">Long-Tail Pullback Radar</h1>
        <p className="mt-2 text-lg font-bold leading-relaxed">
          Every day after the daily close, this tool scans the most traded Solana long-tail tokens with the only setup that passed a test on their whole CoinGecko history, and writes a receipt for every signal and every scan into a hash chain recorded on Solana devnet. A receipt is written before anyone knows how the trade ends, so results cannot be picked after the fact. You can check every receipt from this page, in your own browser.
        </p>
        <div className="mt-2">
          <Attribution />
        </div>
      </header>

      {!data ? (
        <p className="mt-6 rounded border-2 border-ink bg-accent-soft p-4 text-lg font-black">No data has been published yet.</p>
      ) : (
        <>
          <Section title="Status">
            <ul className="space-y-1 text-lg font-bold">
              <li>Last update: {new Date(data.generated_ms).toISOString().replace("T", " ").slice(0, 16)} UTC.</li>
              <li>Universe of {data.month}: up to 100 of the most traded Solana-issued tokens of the 30 days before the month, from CoinGecko daily volume.</li>
              {data.scan ? <li>Latest scan: daily candle of {data.scan.day}, {data.scan.lines.length} tokens.</li> : null}
              <li>Receipts in the chain: {data.receipts.length}.</li>
              {data.onchain ? (
                <li>
                  Receipt program on Solana devnet:{" "}
                  <a href={explorer(data.onchain.program)} target="_blank" rel="noopener noreferrer" className="break-all underline">
                    {data.onchain.program}
                  </a>
                  ; book account:{" "}
                  <a href={explorer(data.onchain.book)} target="_blank" rel="noopener noreferrer" className="break-all underline">
                    {data.onchain.book}
                  </a>
                  .
                </li>
              ) : null}
            </ul>
          </Section>

          <Section title="Receipts">
            <p className="mb-3 font-bold leading-relaxed">
              Each receipt is a line of text with the signal (or the closed trade, or the day&apos;s scan) and the hash of the receipt before it. Its SHA-256 hash is recorded on Solana devnet by the receipt program, which refuses a receipt whose number is not the next one or whose previous hash is not the last one. &quot;Check this receipt&quot; recomputes the hash here and reads the account straight from Solana devnet, without going through this server.
            </p>
            <LongtailReceipts receipts={data.receipts} onchain={data.onchain} scan={data.scan} />
          </Section>

          {data.scan ? (
            <Section title={`Scan of ${data.scan.day}`}>
              <p className="mb-2 font-bold leading-relaxed">
                One line per token looked at: its last closed day, its close and the setup it signalled that day (&quot;none&quot; for no signal). The Merkle root of these lines is in the day&apos;s scan receipt, so a day without signals is recorded too.
              </p>
              <details className="rounded border-2 border-ink p-3">
                <summary className="cursor-pointer text-lg font-black">Show the {data.scan.lines.length} tokens</summary>
                <div className="mt-2 overflow-x-auto">
                  <table className="w-full text-left font-bold">
                    <thead>
                      <tr className="border-b-2 border-ink">
                        <th className="py-1 pr-3">Token (CoinGecko id)</th>
                        <th className="py-1 pr-3">Last day</th>
                        <th className="py-1 pr-3">Close (USD)</th>
                        <th className="py-1">Signal</th>
                      </tr>
                    </thead>
                    <tbody>
                      {scanRows(data.scan.lines).map((row) => (
                        <tr key={row.coin} className="border-b border-line">
                          <td className="py-1 pr-3 break-all">{row.coin}</td>
                          <td className="num py-1 pr-3">{row.lastDay}</td>
                          <td className="num py-1 pr-3">{row.close}</td>
                          <td className="py-1">{row.signal}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              </details>
            </Section>
          ) : null}

          <Section title="Paper book">
            <p className="mb-2 font-bold leading-relaxed">
              Every signal of the tested setup goes into a paper account (no real money, no orders), up to five open trades at a time. Results are in R: 1R is the loss when the stop is hit, so a trade that reaches its target of twice the risk is +2R. Costs by daily volume are taken out of every result.
            </p>
            {data.book.trades.length === 0 ? (
              <p className="rounded border-2 border-ink p-3 font-bold">No paper trade has closed since the book started on {day(data.book.start_ms)}.</p>
            ) : (
              <BookTable trades={data.book.trades} />
            )}
          </Section>

          <Section title="Latest trades of the setup in the scanned history">
            <p className="mb-2 font-bold leading-relaxed">
              The same setup run over the cleaned history of today&apos;s tokens. Trades before the paper book started are back-test results, not live ones.
            </p>
            {data.recent.length === 0 ? (
              <p className="font-bold">None.</p>
            ) : (
              <ul className="space-y-1 font-bold">
                {data.recent.map((t) => (
                  <li key={`${t.entry_ms}-${t.coin}`}>
                    Entry on {day(t.entry_ms)}, {t.coin}: {t.r === null ? "still open" : r(t.r)}
                  </li>
                ))}
              </ul>
            )}
          </Section>

          <Section title="What was tested">
            <div className="space-y-2 font-bold leading-relaxed">
              <p>
                39 rules were tested on the whole CoinGecko daily history of Solana long-tail tokens, dead tokens included: 24 trend and gap setups, 6 capitulation rules and 9 support plans. Each month uses only the tokens that were among the 100 most traded before that month, so no rule sees the future.
              </p>
              <p>
                A rule passes only if it wins in both periods: before October 2024 (at least 30 trades, with a clear statistical edge) and after it (at least 10 trades, positive), and in both periods it must do better than buying on any day with the same stop and target. It must also stay positive without its three best tokens, at twice the cost, and with no token giving more than half of the trades.
              </p>
              <p>
                Only one rule passed: the daily gap buy with the trend. Before October 2024 it averaged +0.53R a trade over 61 trades, against +0.06R for buying on any day. After it, it averaged +0.15R over 16 trades, against -0.08R. The later period is small, so this is weak evidence, and the paper book is how it is being watched. The other 38 rules did not pass and never send alerts.
              </p>
            </div>
          </Section>
        </>
      )}

      <footer className="mt-10 border-t-2 border-ink pt-4">
        <Attribution />
        <p className="mt-1 font-bold">Research tool. No orders are placed and nothing here is a recommendation to trade.</p>
      </footer>
    </main>
  );
}

function BookTable({ trades }: { trades: { asset: string; fill_ms: number; exit_ms: number; entry: number; exit: number; r: number; status: string }[] }) {
  const total = trades.reduce((s, t) => s + t.r, 0);
  return (
    <div>
      <p className="mb-2 text-lg font-black">
        {trades.length === 1 ? "1 closed trade" : `${trades.length} closed trades`}, total {r(total)}, average {r(total / trades.length)} a trade.
      </p>
      <div className="overflow-x-auto">
        <table className="w-full text-left font-bold">
          <thead>
            <tr className="border-b-2 border-ink">
              <th className="py-1 pr-3">Token</th>
              <th className="py-1 pr-3">Entry day</th>
              <th className="py-1 pr-3">Exit day</th>
              <th className="py-1 pr-3">Exit</th>
              <th className="py-1">Result</th>
            </tr>
          </thead>
          <tbody>
            {[...trades].reverse().map((t) => (
              <tr key={`${t.asset}-${t.fill_ms}`} className="border-b border-line">
                <td className="py-1 pr-3">{t.asset}</td>
                <td className="num py-1 pr-3">{day(t.fill_ms)}</td>
                <td className="num py-1 pr-3">{day(t.exit_ms)}</td>
                <td className="py-1 pr-3">{EXIT[t.status] ?? t.status}</td>
                <td className={`num py-1 ${t.r >= 0 ? "text-up" : "text-down"}`}>{r(t.r)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
