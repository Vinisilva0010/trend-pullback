import { CrashChart } from "@/components/CrashChart";
import { Freshness, SectionTitle } from "@/components/Common";
import { CRASH_HISTORY } from "@/lib/crashHistory";
import { getMarkets } from "@/lib/data";

const RISK_COMPONENTS: [string, number, string][] = [
  ["Queda do S&P 500 desde o topo de 3 anos", 25, "quanto o índice já caiu do ponto mais alto"],
  ["Distância abaixo da média de 200 dias", 15, "se o preço está abaixo da tendência longa"],
  ["Volatilidade realizada de 20 dias", 15, "o tamanho dos movimentos recentes"],
  ["VIX", 20, "o preço do seguro contra queda; sobe quando o medo sobe"],
  ["VIX curto acima do VIX longo", 10, "medo imediato maior que o medo de 3 meses"],
  ["Curva de juros invertida (10 anos − 5 anos)", 10, "juros longos abaixo dos curtos, sinal clássico de aperto"],
  ["Dólar subindo em 60 pregões", 5, "dólar forte aperta o mundo inteiro"],
];

const CAP_COMPONENTS: [string, number][] = [
  ["Queda desde o topo de 3 anos", 25],
  ["VIX no percentil dos últimos 5 anos", 20],
  ["RSI de 14 dias sobrevendido", 15],
  ["VIX curto acima do longo", 10],
  ["Abaixo da média de 200 dias", 10],
  ["Velocidade da queda (20/60 pregões)", 10],
  ["Volume nos dias de queda (SPY)", 10],
];

const LADDER: [number, number][] = [[15, 50], [25, 60], [35, 70], [45, 80], [55, 90]];

function Big({ value }: { value: number }) {
  return <span className="num text-4xl font-black">{value.toFixed(0)}<span className="text-lg font-bold">/100</span></span>;
}

export default async function CrashPage() {
  const markets = await getMarkets();
  const crash = markets?.crash_risk ?? null;
  const cap = markets?.capitulation ?? null;
  const quality = markets?.quality ?? null;
  return (
    <div>
      <h1 className="text-2xl font-black">Crash: risco, capitulação e o que volta forte</h1>
      <p className="mt-1 leading-relaxed">
        Observação, não alerta e não manda comprar. Nenhum dos três números passou limpo no teste histórico,
        então eles servem para você enxergar onde a queda está, não para decidir sozinhos.
      </p>
      {markets ? <Freshness ms={markets.generated_ms} label="Dados de crash" maxHours={50} /> : null}
      <p className="mb-2 text-sm leading-relaxed">
        Atualização: os números de hoje vêm da rodada de mercados da ferramenta no seu computador, todo dia
        depois das 21h15 ou quando você roda o comando na mão. Esta página relê o dado guardado a cada minuto,
        mas número novo só aparece quando a ferramenta roda. Não é tempo real.
      </p>

      <section className="rounded border-2 border-ink bg-accent-soft p-4">
        <h2 className="text-xl font-black">Hoje</h2>
        {crash || cap ? (
          <p className="mt-2 text-lg leading-relaxed">
            Risco de crash <strong className="num">{crash ? crash.score.toFixed(0) : "—"}/100</strong>
            {crash ? <> (faixa {crash.band})</> : null}. Capitulação{" "}
            <strong className="num">{cap ? cap.score.toFixed(0) : "—"}/100</strong>
            {cap ? <>, queda de <strong className="num">{cap.drawdown.toFixed(1)}%</strong> desde o topo. </> : ". "}
            {cap
              ? cap.ladder_released > 0
                ? <>A escada conservadora já teria liberado <strong className="num">{(cap.ladder_released * 100).toFixed(0)}%</strong> do caixa neste episódio.</>
                : "A escada conservadora não liberou nada neste episódio: o caixa continua esperando."
              : null}
          </p>
        ) : (
          <p className="mt-2 leading-relaxed">
            Ainda sem dado nesta rodada. Os números são calculados quando a ferramenta roda o relatório de
            mercados no seu computador. Se a rodada de hoje foi antes desta página existir, eles aparecem na próxima.
            O gráfico e as explicações abaixo já valem.
          </p>
        )}
      </section>

      <SectionTitle>Como os dois escores se movimentaram desde 1990</SectionTitle>
      <CrashChart points={CRASH_HISTORY} />
      <p className="mt-2 leading-relaxed">
        Linha preta: risco de crash. Linha azul: capitulação. Cada ponto é o pior dia daquele mês, calculado
        com a mesma fórmula do código, sobre fechamentos diários do Yahoo. Os picos grandes são 2000–2002,
        2008–2009, o covid em 2020 e 2022. Repare: nos topos o escore estava baixo (30 em 2000, 11 em 2007,
        12 em 2020, 14 em 2022, 9 em outubro de 2026). Ele sobe durante a queda, não antes.
      </p>

      <SectionTitle>1. Risco de crash</SectionTitle>
      {crash ? (
        <p className="leading-relaxed">
          <Big value={crash.score} /> faixa <strong>{crash.band}</strong>. Maior peso hoje: {crash.top}.
        </p>
      ) : <p>Sem número de hoje ainda.</p>}
      <p className="mt-2 leading-relaxed">
        O que significa: um termômetro de 0 a 100 do estresse que já está visível no preço, na volatilidade,
        nos juros e no dólar. O que ele <strong>não</strong> faz: prever crash. No teste de 1990 a 2026 ele
        estava baixo em todos os topos e só subiu durante a queda. Acima de 50, falso positivo é a regra:
        foram 17 episódios em 36 anos, vários passaram sem crash (1998, 2010, 2011, 2015, 2018, 2023, 2025).
      </p>
      <div className="mt-3 overflow-x-auto rounded border-2 border-ink">
        <table className="w-full text-left">
          <thead><tr className="border-b-2 border-ink"><th className="p-2">Componente</th><th className="p-2">Peso</th><th className="p-2">O que mede</th></tr></thead>
          <tbody>
            {RISK_COMPONENTS.map(([name, weight, what]) => (
              <tr key={name} className="border-b border-line"><td className="p-2 font-bold">{name}</td><td className="num p-2">{weight}</td><td className="p-2">{what}</td></tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="mt-3 leading-relaxed">
        Retorno mediano do S&amp;P 500 no ano seguinte, por faixa: 0–30 calmo <strong className="num">+13,1%</strong>;
        30–50 atenção <strong className="num">+9,8%</strong>; 50–60 estresse <strong className="num">−0,2%</strong> (o meio da
        queda, o pior lugar para comprar e para vender no pânico); 60–70 <strong className="num">+18,6%</strong>;
        70 ou mais <strong className="num">+23,2%</strong>, onde ele já se comporta como capitulação, não como aviso.
        Crédito, valuation e capex de IA ficaram fora por falta de fonte histórica gratuita confiável; nada foi inventado.
      </p>

      <SectionTitle>2. Capitulação e a escada de compra</SectionTitle>
      {cap ? (
        <p className="leading-relaxed">
          <Big value={cap.score} /> queda de <strong className="num">{cap.drawdown.toFixed(1)}%</strong> desde o topo
          {cap.vix != null ? <>, VIX <strong className="num">{cap.vix.toFixed(1)}</strong></> : null}
          {cap.rsi != null ? <>, RSI <strong className="num">{cap.rsi.toFixed(0)}</strong> (abaixo de 30 é sobrevendido)</> : null}.
          Maior peso hoje: {cap.top}.
        </p>
      ) : <p>Sem número de hoje ainda.</p>}
      <p className="mt-2 leading-relaxed">
        Capitulação mede exaustão de venda: todo mundo já vendeu? A escada conservadora libera 20% do caixa de
        cada vez, só quando a queda <strong>e</strong> a capitulação passam juntas de cada marca:
      </p>
      <ul className="mt-2 space-y-1">
        {LADDER.map(([dd, score], i) => (
          <li key={dd} className="rounded border-2 border-line p-2">
            Tranche {i + 1}: <strong className="num">20%</strong> do caixa em queda de <strong className="num">{dd}%</strong> com
            capitulação <strong className="num">{score}</strong>
            {cap && cap.ladder_released * 5 > i ? " — já liberada neste episódio" : ""}
            {cap?.next && cap.next.drawdown === dd ? " — é a próxima" : ""}
          </li>
        ))}
      </ul>
      {cap?.next ? (
        <p className="mt-2 leading-relaxed">
          Próxima tranche: <strong className="num">{(cap.next.fraction * 100).toFixed(0)}%</strong> do caixa em queda de{" "}
          <strong className="num">{cap.next.drawdown.toFixed(0)}%</strong> com capitulação{" "}
          <strong className="num">{cap.next.score.toFixed(0)}</strong>.
        </p>
      ) : null}
      <p className="mt-3 leading-relaxed">
        Componentes e pesos: {CAP_COMPONENTS.map(([n, w]) => `${n} (${w})`).join(", ")}.
      </p>
      <p className="mt-2 leading-relaxed">
        O que o teste mostrou: a escada protege nos crashes fundos e perde nas quedas rasas. Em 2000 a pior
        queda da carteira foi −22% contra −43% de comprar tudo no primeiro sinal; em 2008, −30% contra −51%.
        Em 2020 ela investiu só 40% e ficou para trás na recuperação rápida. Comprar cedo demais é a regra:
        9 das 16 tranches viram o índice cair mais 10% no ano seguinte. Por isso escada, nunca tudo de uma vez.
      </p>

      <SectionTitle>3. Qualidade: o que pode voltar forte</SectionTitle>
      <p className="leading-relaxed">
        Escore de 0 a 100 por empresa, só com fundamento anual publicado: margem de caixa livre (20), retorno
        sobre capital (20), dívida líquida sobre EBITDA (20), margem bruta (15), cobertura de juros (10),
        crescimento de receita (10) e capex sobre receita (5). A lista curta mostra quem caiu 20% ou mais do
        topo de 3 anos e mantém qualidade 60 ou mais.
      </p>
      {quality && quality.shortlist.length ? (
        <div className="mt-3 overflow-x-auto rounded border-2 border-ink">
          <table className="w-full text-left">
            <thead><tr className="border-b-2 border-ink"><th className="p-2">Empresa</th><th className="p-2">Qualidade</th><th className="p-2">Queda do topo</th><th className="p-2">Maior peso</th></tr></thead>
            <tbody>
              {quality.shortlist.map((r) => (
                <tr key={r.ticker} className="border-b border-line">
                  <td className="p-2 font-black">{r.ticker}</td>
                  <td className="num p-2">{r.score.toFixed(0)}</td>
                  <td className="num p-2 text-down">−{Math.abs(r.drawdown_pct).toFixed(1)}%</td>
                  <td className="p-2">{r.top}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : <p className="mt-2">Nenhuma empresa da lista caiu 20%+ com qualidade 60+ nesta rodada, ou o dado ainda não chegou.</p>}
      <p className="mt-3 leading-relaxed">
        Limitação grave, com todas as letras: o teste só tem empresas que sobreviveram. Quem quebrou não está
        na conta, então todo retorno do teste é otimista e escore alto não voltou mais rápido que o médio
        (a faixa 55–70 recuperou o topo em 14 de 14 casos e bateu a 70+). Onde o escore serve é como veto do
        absurdo: a Oracle fica abaixo de 60 porque o capex está perto da receita, o caixa livre é negativo e a
        dívida passa de US$ 130 bilhões. É o perfil que não volta forte se a bolha estourar. Lista curta não é
        sinal de fundo e não é recomendação de compra.
      </p>
      <p className="mt-3 text-sm leading-relaxed">
        Estudos completos no repositório: research/crash-risk.md, research/capitulation.md e
        research/quality-recovery.md. BTC e SOL seguem em observação, nos seus alvos, com checagem de problema
        grave antes de qualquer compra.
      </p>
    </div>
  );
}
