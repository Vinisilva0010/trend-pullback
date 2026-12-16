import { SectionTitle } from "@/components/Common";
import { DAY_MOVE, TRADE_SPLIT, nextEvents, type CalendarEvent } from "@/lib/events";

// Plain-language event calendar: the two known-date US events that move
// everything at once, and what the history measured around them
// (research/event-calendar.md). Observation only: no alert, and no
// signal is skipped because of this page.

function datePt(event: CalendarEvent | null): string {
  if (!event) return "sem data na lista";
  const [y, m, d] = event.date.split("-").map(Number);
  const months = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
  const weekdays = ["domingo", "segunda", "terça", "quarta", "quinta", "sexta", "sábado"];
  const weekday = weekdays[new Date(Date.UTC(y!, m! - 1, d!)).getUTCDay()];
  return `${weekday}, ${d} de ${months[m! - 1]} de ${y}`;
}

function Bar({ label, value, max, tone }: { label: string; value: number; max: number; tone: string }) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-28 shrink-0 text-sm font-extrabold">{label}</span>
      <div className="h-5 flex-1 rounded bg-panel">
        <div className={`h-5 rounded ${tone}`} style={{ width: `${Math.max(4, (value / max) * 100)}%` }} />
      </div>
      <span className="w-16 shrink-0 text-right font-black">{value.toFixed(2).replace(".", ",")}%</span>
    </div>
  );
}

function RBar({ label, value, max, tone }: { label: string; value: number; max: number; tone: string }) {
  return (
    <div className="flex items-center gap-2">
      <span className="w-28 shrink-0 text-sm font-extrabold">{label}</span>
      <div className="h-5 flex-1 rounded bg-panel">
        <div className={`h-5 rounded ${tone}`} style={{ width: `${Math.max(4, (value / max) * 100)}%` }} />
      </div>
      <span className="w-16 shrink-0 text-right font-black">+{value.toFixed(2).replace(".", ",")}R</span>
    </div>
  );
}

export default function EventosPage() {
  const { next, nextFomc, nextCpi, daysToNext } = nextEvents(Date.now());
  const thisWeek = daysToNext != null && daysToNext <= 7;
  const headline = !next
    ? "Sem evento na lista. A lista vai até o fim de 2027 e precisa ser renovada."
    : thisWeek
      ? `Semana de evento: ${next.label} ${daysToNext === 0 ? "é hoje" : `em ${daysToNext} ${daysToNext === 1 ? "dia" : "dias"}`}. O setup segue igual; só saiba que um dia ou outro pode mexer forte.`
      : `Nenhum evento nesta semana. O próximo é ${next.label}, ${datePt(next)}.`;

  return (
    <div>
      <SectionTitle>Eventos de data conhecida</SectionTitle>
      <section className="rounded border-2 border-ink bg-accent-soft p-4">
        <p className="text-2xl font-black leading-tight">{headline}</p>
        <p className="mt-2 leading-snug">
          Dois eventos dos EUA têm data marcada com meses de antecedência e mexem com bolsa e cripto ao mesmo
          tempo: a <b>decisão de juros do Fed</b> (FOMC, a reunião que decide os juros dos EUA) e a{" "}
          <b>inflação dos EUA</b> (CPI, o número oficial da inflação americana). Esta página só mostra o
          calendário e o que aconteceu em volta deles no passado. <b>Nenhum sinal é pulado por causa dela.</b>
        </p>
      </section>

      <div className="mt-4 grid gap-4 md:grid-cols-2">
        <section className="rounded border-2 border-ink p-4">
          <h3 className="text-xl font-black">Próxima inflação (CPI)</h3>
          <p className="mt-1 text-2xl font-black">{datePt(nextCpi)}</p>
          <p className="mt-1 leading-snug">Sai de manhã, antes da abertura da bolsa dos EUA.</p>
        </section>
        <section className="rounded border-2 border-ink p-4">
          <h3 className="text-xl font-black">Próxima decisão de juros (FOMC)</h3>
          <p className="mt-1 text-2xl font-black">{datePt(nextFomc)}</p>
          <p className="mt-1 leading-snug">Sai no meio da tarde, com a bolsa dos EUA ainda aberta.</p>
        </section>
      </div>

      <SectionTitle>O dia do evento mexe mais?</SectionTitle>
      <section className="rounded border-2 border-ink p-4">
        <p className="leading-snug">
          Medimos 87 decisões de juros e 129 inflações, de 2016 a 2026. <b>O dia típico de evento não mexe
          mais que um dia normal.</b> O movimento extra mora em poucos dias violentos: a média do dia de
          evento é maior, mas o dia do meio (a mediana) é igual ao normal.
        </p>
        <div className="mt-4 space-y-4">
          {DAY_MOVE.map((row) => (
            <div key={row.market} className="space-y-1">
              <p className="font-black">{row.market} — movimento típico no dia</p>
              <Bar label="Dia de juros" value={row.fomc} max={2} tone="bg-accent" />
              <Bar label="Dia de inflação" value={row.cpi} max={2} tone="bg-chain" />
              <Bar label="Dia normal" value={row.normal} max={2} tone="bg-ink" />
            </div>
          ))}
        </div>
        <p className="mt-3 leading-snug">
          Leitura honesta: não dá para prever a direção, e o dia típico é normal. O aviso que esta página pode
          dar é estreito: <b>de vez em quando, um dia de evento mexe muito forte</b> — é risco de tamanho de
          movimento, não de direção.
        </p>
      </section>

      <SectionTitle>E as compras do setup diário?</SectionTitle>
      <section className="rounded border-2 border-ink p-4">
        <p className="leading-snug">
          Separamos as {TRADE_SPLIT.all.trades} compras do setup diário (do jeito prático: abertura do dia
          seguinte, até o gatilho + 0,5R; R é o risco de cada compra) entre as que entraram de 5 dias antes a
          5 depois de um evento e as que entraram fora. A janela cobre {TRADE_SPLIT.windowSharePct}% das
          compras: pular a janela jogaria fora dois terços do setup.
        </p>
        <div className="mt-4 space-y-1">
          <RBar label="Dentro da janela" value={TRADE_SPLIT.inside.meanR} max={0.5} tone="bg-accent" />
          <RBar label="Fora da janela" value={TRADE_SPLIT.outside.meanR} max={0.5} tone="bg-up" />
          <RBar label="Todas" value={TRADE_SPLIT.all.meanR} max={0.5} tone="bg-ink" />
        </div>
        <ul className="mt-3 list-disc space-y-1.5 pl-5 leading-snug">
          <li>
            Dentro: {TRADE_SPLIT.inside.trades} compras, média +0,30R, pior sequência de 20 compras seguidas{" "}
            {TRADE_SPLIT.inside.worstTwentyR.toFixed(1).replace(".", ",")}R.
          </li>
          <li>
            Fora: {TRADE_SPLIT.outside.trades} compras, média +0,42R, pior sequência de 20{" "}
            {TRADE_SPLIT.outside.worstTwentyR.toFixed(1).replace(".", ",")}R.
          </li>
          <li>
            Nas duas metades do passado, fora ficou na frente: até out/2024, +0,37R contra +0,33R; depois,
            +0,56R contra +0,16R. Mas a segunda metade fora tem só 42 compras.
          </li>
          <li>
            Por tipo de evento, o efeito vira: perto da decisão de juros as compras foram as melhores até
            out/2024 (+0,62R) e as piores depois (−0,37R). Perto da inflação, foram piores nas duas metades.
          </li>
        </ul>
        <p className="mt-3 rounded bg-up-soft p-3 font-black leading-snug">
          Veredito: o bloco não morreu na medição, mas não vira regra. Ninguém pula sinal por causa do
          calendário. Se 2027 confirmar as compras de fora na frente, aí sim vale olhar de novo.
        </p>
      </section>

      <details className="mt-4 rounded border-2 border-line p-3">
        <summary className="cursor-pointer font-black">Como funciona (detalhe técnico)</summary>
        <div className="mt-2 space-y-2 leading-relaxed">
          <p>
            Medição em <code>tp event-study --from 2016-01-01</code>, regras escritas antes de rodar em{" "}
            <code>research/event-calendar.md</code>, saída completa em <code>evento-resultado.txt</code>. Só
            medição: nenhum alerta, nenhuma ordem, setup diário, livros e estado salvo intocados.
          </p>
          <p>
            Datas da decisão de juros: calendário oficial do Federal Reserve (só reuniões marcadas; os cortes
            de emergência de março de 2020 ficaram fora, porque ninguém sabia deles antes). Datas da inflação:
            calendário oficial do Bureau of Labor Statistics; não houve divulgação em novembro de 2025 porque
            a inflação de outubro não foi publicada na paralisação do governo americano. Duas inflações caíram
            em feriado de bolsa (Sexta-feira Santa de 2017 e 2020) e foram puladas, nunca movidas de dia.
          </p>
          <p>
            Preços: candles diários do Yahoo Finance, a mesma fonte do resto do projeto (não é API oficial).
            BTC foi medido nos dias de pregão da bolsa americana, para a janela significar os mesmos dias nos
            três mercados. A lista de ações é a de hoje, então empresas que morreram no caminho não entram e o
            resultado das compras é otimista, como nos outros estudos.
          </p>
          <p>
            A janela é de 5 pregões antes a 5 depois do evento, conhecida antes pelo calendário oficial —
            nada usa o resultado do evento para decidir antes dele. O critério escrito antes: pular a janela
            só sobrevivia se melhorasse a média ou cortasse a pior sequência nas duas metades do passado
            (até 31/out/2024 e depois). Melhorou as duas, então o bloco não morre; mas como o efeito por tipo
            de evento vira de sinal e a segunda metade é pequena, ele fica em observação, sem virar regra,
            até um período novo confirmar.
          </p>
          <p>
            As próximas datas vêm de <code>config/events.csv</code>, o mesmo arquivo que o relatório diário já
            usa, com datas até o fim de 2027. Quando o arquivo for renovado, esta página precisa acompanhar.
          </p>
        </div>
      </details>
    </div>
  );
}
