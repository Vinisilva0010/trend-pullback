import { Freshness, SectionTitle } from "@/components/Common";
import { STAGE_WORDS, collectionView, datePt, fmtR, isoDatePt } from "@/lib/collection";
import { getMarkets } from "@/lib/data";
import type { Collection } from "@/lib/schema";

// Visual page of the live signal collection (blocks 1 and 2): every
// daily-setup signal is recorded on Vini's computer, inside and
// outside the FOMC/CPI window, with the context of the signal day.
// This page only shows the counts growing. Observation only: no
// alert, book or order reads the collection, and nothing here
// changes the daily setup.

function FunnelStep({
  label,
  meaning,
  value,
  max,
  tone,
}: {
  label: string;
  meaning: string;
  value: number | null;
  max: number;
  tone: string;
}) {
  const pct = value == null || max <= 0 ? 0 : Math.min(100, Math.max(2, (value / max) * 100));
  return (
    <div>
      <div className="flex items-baseline justify-between gap-2">
        <p className="font-black">{label}</p>
        <p className="text-2xl font-black">{value == null ? "—" : value}</p>
      </div>
      <div className="h-4 rounded bg-panel" aria-hidden="true">
        <div className={`h-4 rounded ${tone}`} style={{ width: `${pct}%` }} />
      </div>
      <p className="mt-1 text-sm leading-snug">{meaning}</p>
    </div>
  );
}

function SideCard({
  title,
  meaning,
  side,
  tone,
}: {
  title: string;
  meaning: string;
  side: Collection["inside"] | null;
  tone: string;
}) {
  return (
    <section className="rounded border-2 border-ink p-4">
      <h3 className="text-xl font-black">{title}</h3>
      <p className="mt-1 leading-snug">{meaning}</p>
      <div className={`mt-3 rounded p-3 ${tone}`}>
        <p className="text-3xl font-black">{side == null ? "—" : side.signals}</p>
        <p className="font-bold">sinais coletados</p>
        <p className="mt-2 font-bold">
          {side == null
            ? "compras práticas fechadas e resultado aparecem aqui"
            : `${side.closed_practical} compras práticas já fecharam, somando ${fmtR(side.total_r)}`}
        </p>
      </div>
    </section>
  );
}

export default async function ColetaPage() {
  const markets = await getMarkets();
  const c = markets?.collection ?? null;
  const view = collectionView(c, Date.now());
  const signals = c?.signals ?? 0;
  const totalTone = !c || c.total_r === 0 ? "bg-panel" : c.total_r > 0 ? "bg-up-soft" : "bg-down-soft";

  return (
    <div>
      <h1 className="text-2xl font-black">Coleta: os sinais do setup diário, gravados ao vivo</h1>
      {markets ? <Freshness ms={markets.generated_ms} label="Números da coleta" maxHours={50} /> : null}

      <section className="mt-3 rounded border-4 border-ink bg-accent-soft p-4" aria-label="Resposta do dia">
        <p className="text-3xl font-black leading-tight sm:text-4xl">{view.headline}</p>
        <p className="mt-2 text-lg font-bold leading-relaxed">{view.why}</p>
        <p className="mt-2 font-bold">
          Isto é só coleta para medir depois, com dado de verdade. Nenhum alerta muda por causa desta página, e
          nenhum sinal é pulado ou comprado por ela.
        </p>
      </section>

      <SectionTitle>O caminho de cada sinal</SectionTitle>
      <section className="space-y-4 rounded border-2 border-ink p-4">
        <p className="leading-snug">
          O <b>setup diário</b> é a compra de ações americanas que a ferramenta já procura todo dia: ação em
          tendência de alta que arma uma compra acima do topo do dia (o <b>gatilho</b> é esse preço de entrada).
          A coleta grava cada sinal dele no seu computador, aconteça o que acontecer depois. A barra mostra quantos chegaram em cada etapa:
        </p>
        <FunnelStep
          label="1. Sinais coletados"
          meaning="O sinal apareceu. É o começo de tudo: sem gravar aqui, o dado se perde para sempre."
          value={c ? c.signals : null}
          max={signals}
          tone="bg-accent"
        />
        <FunnelStep
          label="2. Passaram do gatilho"
          meaning="O preço subiu e cruzou o preço de entrada do sinal."
          value={c ? c.entered : null}
          max={signals}
          tone="bg-chain"
        />
        <FunnelStep
          label="3. Compras práticas decididas"
          meaning="A compra do jeito que o alerta manda fazer na mão: ordem limitada na abertura do dia seguinte, até o gatilho + 0,5R. Aqui se decide se ela executou ou não."
          value={c ? c.practical_decided : null}
          max={signals}
          tone="bg-ink"
        />
        <FunnelStep
          label="4. Compras práticas que executaram"
          meaning="A abertura do dia seguinte ficou dentro do limite e a compra prática entrou de verdade."
          value={c ? c.practical_filled : null}
          max={signals}
          tone="bg-up"
        />
        <FunnelStep
          label="5. Trades fechados"
          meaning="O trade terminou: bateu no alvo (o preço de ganho), no stop (o preço de saída com perda) ou acabou o prazo."
          value={c ? c.closed : null}
          max={signals}
          tone="bg-down"
        />
        <p className="leading-snug">
          Junto de cada sinal, a coleta grava também o <b>contexto do dia</b>: como estava a ação e o mercado
          naquele dia (setor, volatilidade, médias, dias até o próximo balanço da empresa).{" "}
          {c
            ? `Já são ${c.context_rows} ${c.context_rows === 1 ? "linha" : "linhas"} de contexto gravadas.`
            : "A contagem de linhas de contexto aparece aqui quando os números chegarem."}
        </p>
      </section>

      <SectionTitle>Quanto falta para poder medir</SectionTitle>
      <section className="rounded border-2 border-ink p-4">
        <p className="leading-snug">
          O combinado, escrito antes de coletar: medir as primeiras perguntas quando houver{" "}
          <b>100 compras práticas fechadas</b> coletadas ao vivo, ou <b>12 meses de coleta</b>, o que vier
          primeiro com número que preste. Antes disso, qualquer conclusão seria chute com poucos dados.
        </p>
        <div className="mt-4">
          <div className="flex items-baseline justify-between gap-2">
            <p className="font-black">Compras práticas fechadas</p>
            <p className="text-2xl font-black">
              {c ? c.closed_practical : "—"} de {c?.target_closed ?? 100}
            </p>
          </div>
          <div className="h-6 rounded bg-panel" aria-hidden="true">
            <div className="h-6 rounded bg-up" style={{ width: `${Math.max(0, view.progressPct)}%` }} />
          </div>
          <p className="mt-1 text-sm leading-snug">
            {c?.started_ms
              ? `Coleta começou em ${datePt(c.started_ms)}. O prazo de 12 meses fecha em ${view.deadlineMs ? datePt(view.deadlineMs) : "—"}.`
              : "O relógio dos 12 meses começa no primeiro sinal coletado que chegar a esta página."}
          </p>
        </div>
        <div className={`mt-4 rounded p-3 ${totalTone}`}>
          <p className="text-3xl font-black">{c ? fmtR(c.total_r) : "—"}</p>
          <p className="font-bold">resultado somado das compras práticas já fechadas</p>
          <p className="mt-1 leading-snug">
            <b>R é o risco de cada compra</b>: a distância do preço de entrada até o stop. Ganhar +2R quer dizer
            ganhar o dobro do que se arriscou; perder −1R é perder o risco inteiro. Somar em R compara compras
            de tamanhos diferentes na mesma régua.
            {c && c.closed_practical > 0
              ? ` Até agora: ${c.wins} no lucro e ${c.losses} no prejuízo.`
              : " Nenhuma compra prática fechou ainda, então o resultado somado é zero por enquanto."}
          </p>
        </div>
      </section>

      <SectionTitle>Perto de evento ou longe dele?</SectionTitle>
      <p className="mb-3 leading-snug">
        Dois eventos dos EUA têm data conhecida e mexem com tudo ao mesmo tempo: a <b>decisão de juros do Fed</b>{" "}
        (FOMC) e a <b>inflação dos EUA</b> (CPI). A coleta separa os sinais que apareceram a até 5 dias de um
        desses eventos dos que apareceram longe, para medir depois se perto de evento é pior, igual ou melhor.
        Hoje ninguém pula sinal por causa disso.
      </p>
      <div className="grid gap-4 md:grid-cols-2">
        <SideCard
          title="Dentro da janela do evento"
          meaning="Sinal apareceu a até 5 dias de uma decisão de juros ou de uma inflação dos EUA."
          side={c?.inside ?? null}
          tone="bg-accent-soft"
        />
        <SideCard
          title="Fora da janela do evento"
          meaning="Sinal apareceu longe dos dois eventos: mais de 5 dias de distância."
          side={c?.outside ?? null}
          tone="bg-up-soft"
        />
      </div>

      <SectionTitle>Últimas gravações</SectionTitle>
      <section className="rounded border-2 border-ink p-4">
        {!c || c.recent.length === 0 ? (
          <p className="leading-snug">
            Nada gravado ainda nesta página. Quando a rodada diária das 21h15 rodar com o código novo, as
            gravações mais recentes aparecem aqui: qual ação, em que etapa e, quando fechar, o resultado em R.
          </p>
        ) : (
          <ul className="divide-y divide-line">
            {c.recent.map((row, i) => (
              <li key={`${row.seen_ms}-${row.symbol}-${row.kind}-${i}`} className="flex items-baseline justify-between gap-2 py-2">
                <p className="leading-snug">
                  <b>{row.symbol}</b> — {STAGE_WORDS[row.kind]}
                  <span className="block text-sm">
                    {isoDatePt(row.date)} · {row.in_window ? "dentro da janela do evento" : "fora da janela do evento"}
                  </span>
                </p>
                {row.result_r != null ? (
                  <p className={`text-lg font-black ${row.result_r >= 0 ? "text-up" : "text-down"}`}>
                    {fmtR(row.result_r)}
                  </p>
                ) : null}
              </li>
            ))}
          </ul>
        )}
      </section>

      <p className="mt-4 leading-snug">
        <b>Quando os números mudam:</b> uma vez por dia, na rodada das 21h15 no seu computador (ou quando você
        rodar a ferramenta na mão). Para os números começarem a chegar, o código novo precisa estar puxado lá
        (git pull) antes da rodada. Esta página relê os dados sozinha a cada minuto.
      </p>

      <details className="mt-4 rounded border-2 border-line p-3">
        <summary className="cursor-pointer font-black">Como funciona (detalhe técnico)</summary>
        <div className="mt-2 space-y-2 leading-relaxed">
          <p>
            A coleta grava em <code>data/live/signals/AAAA-MM.csv</code> (uma linha por etapa: sinal, entrou,
            prática, saiu) e o contexto do dia em <code>data/live/signals-context/AAAA-MM.csv</code>, no seu
            computador. Esses arquivos são a fonte de verdade; esta página mostra só a contagem que a rodada
            diária publica junto dos dados de mercados.
          </p>
          <p>
            Só etapas dos últimos 14 dias entram, para não preencher o passado com resultado já conhecido, e
            cada etapa é gravada uma vez só. O lado dentro/fora da janela é o do dia do sinal, mesmo que o
            trade feche depois. Compra prática fechada é o trade encerrado cuja compra prática executou; o
            resultado em R já desconta os mesmos custos dos estudos.
          </p>
          <p>
            Critério e fila de perguntas estão escritos em <code>research/signal-context.md</code>: com 100
            compras práticas fechadas ou 12 meses, medir uma pergunta por vez (sinal perto de balanço, stop
            forte confirmado ao vivo, mercado longe da média), nas duas metades da coleta. Só vira regra se
            melhorar o resultado ou cortar a pior perda fora da amostra; se não, morre registrado.
          </p>
          <p>
            Nada decide nada com a coleta: nenhum alerta, conta fictícia, ordem ou sinal lê esses arquivos. O
            setup diário, os avisos e o Telegram seguem exatamente como estavam.
          </p>
        </div>
      </details>
    </div>
  );
}
