import type { Markets } from "@/lib/schema";

function Score({ value }: { value: number }) {
  return <span className="num text-3xl font-black">{value.toFixed(0)}<span className="text-base font-bold">/100</span></span>;
}

/**
 * Crash risk, capitulation ladder and fallen quality names.
 * Observation only: none of the three passed cleanly as a forecast,
 * so this panel never tells the owner to buy or sell.
 */
export function CrashPanel({ markets }: { markets: Markets }) {
  const { crash_risk: crash, capitulation: cap, quality } = markets;
  return (
    <section className="mb-4 rounded border-2 border-ink p-3">
      <h2 className="text-xl font-black">Crash, capitulação e qualidade <span className="text-sm font-bold">(observação, não manda comprar)</span></h2>
      {!crash && !cap && !quality ? (
        <p className="mt-2 leading-relaxed">
          Ainda sem dado nesta rodada. Os três números são calculados quando a ferramenta roda o relatório de mercados
          no seu computador (todo dia depois das 21h15, ou quando você roda o comando de mercados) e chegam aqui junto
          com o resto da aba. Se a rodada de hoje já foi antes desta atualização, eles aparecem na próxima.
        </p>
      ) : (
        <div className="mt-3 grid gap-3 md:grid-cols-3">
          <div className="rounded border-2 border-line p-3">
            <p className="font-black">Risco de crash</p>
            {crash ? (
              <>
                <Score value={crash.score} />
                <p>Faixa: <strong>{crash.band}</strong></p>
                <p className="mt-1 text-sm">Maior peso hoje: {crash.top}</p>
              </>
            ) : <p className="mt-1">Sem dado nesta rodada.</p>}
          </div>
          <div className="rounded border-2 border-line p-3">
            <p className="font-black">Capitulação</p>
            {cap ? (
              <>
                <Score value={cap.score} />
                <p>Queda de <strong className="num">{cap.drawdown.toFixed(1)}%</strong> desde o topo</p>
                <p className="mt-1 text-sm">Maior peso hoje: {cap.top}</p>
                <p className="mt-2">
                  {cap.ladder_released > 0
                    ? <>Escada conservadora já teria liberado <strong className="num">{(cap.ladder_released * 100).toFixed(0)}%</strong> do caixa neste episódio.</>
                    : "Escada conservadora não liberou nada neste episódio."}
                </p>
                {cap.next ? (
                  <p className="mt-1">
                    Próxima tranche: <strong className="num">{(cap.next.fraction * 100).toFixed(0)}%</strong> do caixa
                    em queda de <strong className="num">{cap.next.drawdown.toFixed(0)}%</strong> com
                    capitulação <strong className="num">{cap.next.score.toFixed(0)}</strong>.
                  </p>
                ) : <p className="mt-1">Todas as tranches da escada já foram liberadas neste episódio.</p>}
              </>
            ) : <p className="mt-1">Sem dado nesta rodada.</p>}
          </div>
          <div className="rounded border-2 border-line p-3">
            <p className="font-black">Qualidade em queda</p>
            {quality && quality.shortlist.length ? (
              <ul className="mt-1 space-y-1">
                {quality.shortlist.slice(0, 10).map((r) => (
                  <li key={r.ticker} className="flex flex-wrap gap-x-2">
                    <strong>{r.ticker}</strong>
                    <span className="num">qualidade {r.score.toFixed(0)}</span>
                    <span className="num text-down">-{Math.abs(r.drawdown_pct).toFixed(0)}% do topo</span>
                  </li>
                ))}
              </ul>
            ) : <p className="mt-1">Nenhuma empresa da lista caiu 20%+ com qualidade 60+ nesta rodada.</p>}
          </div>
        </div>
      )}
    </section>
  );
}
