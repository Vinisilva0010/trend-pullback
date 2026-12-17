import { CrashChart } from "@/components/CrashChart";
import { ComponentBars, Gauge, LadderSteps, QualityGrid } from "@/components/CrashVisual";
import { Freshness, SectionTitle } from "@/components/Common";
import { CRASH_HISTORY } from "@/lib/crashHistory";
import { getMarkets } from "@/lib/data";

const RISK_FALLBACK: [string, number][] = [
  ["queda desde o topo", 25],
  ["abaixo da média de 200 dias", 15],
  ["volatilidade realizada", 15],
  ["VIX", 20],
  ["VIX curto acima do longo", 10],
  ["curva de juros invertida", 10],
  ["dólar subindo", 5],
];

const CAP_FALLBACK: [string, number][] = [
  ["queda desde o topo", 25],
  ["VIX no percentil histórico", 20],
  ["RSI sobrevendido", 15],
  ["VIX curto acima do longo", 10],
  ["abaixo da média de 200 dias", 10],
  ["velocidade da queda", 10],
  ["volume nos dias de queda", 10],
];

const LADDER: [number, number][] = [[15, 50], [25, 60], [35, 70], [45, 80], [55, 90]];

function dangerMeaning(score: number | null): string {
  if (score == null) return "Sem número de hoje ainda.";
  if (score >= 70) return "Mercado em crash. Historicamente, foi hora de comprar em partes, não tudo de uma vez.";
  if (score >= 50) return "Meio da queda: o lugar mais perigoso para comprar, porque pode cair muito mais.";
  if (score >= 30) return "Mercado machucado, mas ainda sem pânico de verdade.";
  return "Mercado calmo. Nada aqui pede compra por medo de crash.";
}

function panicMeaning(score: number | null): string {
  if (score == null) return "Sem número de hoje ainda.";
  if (score >= 70) return "Pânico forte: muita gente vendendo a qualquer preço. É quando comprar em partes fez sentido no passado.";
  if (score >= 50) return "Pânico aparecendo, mas ainda não é o fundo do desespero.";
  if (score >= 30) return "Medo começando. Ainda é cedo para comprar pensando em crash.";
  return "Pouco medo no mercado. Quem compra agora paga preço de mercado calmo.";
}

function fallMeaning(dd: number | null): string {
  if (dd == null) return "Sem número de hoje ainda.";
  if (dd >= 35) return "Queda de crash, tipo 2008. É aqui que a escada já comprou a maior parte.";
  if (dd >= 20) return "Bear market: queda grande e longa. A escada já comprou as primeiras partes.";
  if (dd >= 10) return "Correção: queda normal de mercado. Ainda não é preço de crash.";
  return "Queda pequena. Não é desconto de crash.";
}

function HowItWorks({ children }: { children: React.ReactNode }) {
  return (
    <details className="mt-3 rounded border-2 border-line p-3">
      <summary className="cursor-pointer font-black">Como funciona (detalhe técnico)</summary>
      <div className="mt-2 space-y-2 leading-relaxed">{children}</div>
    </details>
  );
}

export default async function CrashPage() {
  const markets = await getMarkets();
  const crash = markets?.crash_risk ?? null;
  const cap = markets?.capitulation ?? null;
  const quality = markets?.quality ?? null;
  const hasData = Boolean(cap);
  const fired = Math.round((cap?.ladder_released ?? 0) * 5);
  const next = LADDER[fired];
  const dd = cap?.drawdown ?? null;
  const panic = cap?.score ?? null;

  const headline = !hasData
    ? crash
      ? "Falta o número do pânico de hoje. Não compre por esta página."
      : "Sem número de hoje ainda. Não compre por esta página."
    : fired === 0
      ? "Hoje: não comprar nada. Esperar."
      : fired >= 5
        ? "Hoje: as 5 partes já foram compradas. Agora é esperar a recuperação."
        : `Hoje: já era para ter comprado ${fired * 20}% do dinheiro guardado. A próxima parte ainda não.`;

  const why = !hasData
    ? crash
      ? `O perigo de crash chegou (${crash.score.toFixed(0)} de 100), mas quem manda comprar é a escada, que junta queda com pânico de venda, e esse número não veio nesta rodada. Sem ele, nenhuma parte está liberada nem inventada aqui.`
      : "Os números aparecem quando a ferramenta roda no seu computador, todo dia depois das 21h15 ou na mão. O gráfico abaixo já vale."
    : fired === 0 && next
      ? `O mercado americano caiu ${dd?.toFixed(1)}% desde o topo e o pânico de venda está em ${panic?.toFixed(0)} de 100. A primeira compra, 20% do dinheiro, só quando a queda chegar a ${next[0]}% e o pânico a ${next[1]}. Os dois juntos.`
      : next
        ? `O mercado caiu ${dd?.toFixed(1)}% desde o topo e o pânico está em ${panic?.toFixed(0)} de 100. A próxima parte, mais 20% do dinheiro, só quando a queda chegar a ${next[0]}% e o pânico a ${next[1]}.`
        : `O mercado caiu ${dd?.toFixed(1)}% desde o topo. Não sobrou parte para comprar neste episódio.`;

  return (
    <div>
      <h1 className="text-2xl font-black">Crash: quando comprar com o dinheiro guardado</h1>
      {markets ? <Freshness ms={markets.generated_ms} label="Números de hoje" maxHours={50} /> : null}

      <section className="mt-3 rounded border-4 border-ink bg-accent-soft p-4" aria-label="Resposta do dia">
        <p className="text-3xl font-black leading-tight sm:text-4xl">{headline}</p>
        <p className="mt-2 text-lg font-bold leading-relaxed">{why}</p>
        <p className="mt-2 font-bold">
          Isto é observação para você decidir, não é ordem de compra. A regra foi testada no passado e não acertou
          sempre: ela protege no crash fundo e perde na queda rasa.
        </p>
      </section>

      <section className="mt-3 rounded border-2 border-ink p-4" aria-label="Como usar esta página">
        <h2 className="text-xl font-black">Como usar esta página</h2>
        <ol className="mt-2 list-decimal space-y-1 pl-6 text-lg font-bold">
          <li>Olhe a frase grande acima. Ela é a resposta do dia.</li>
          <li>Veja na escada quanto falta para a próxima parte do dinheiro.</li>
          <li>Quando uma parte liberar, compre só aquela parte, nas empresas boas da lista no fim da página, e volte a esperar.</li>
        </ol>
      </section>

      <SectionTitle>O plano: comprar em 5 partes, nunca tudo de uma vez</SectionTitle>
      <p className="mb-3 font-bold">
        Cada degrau compra 20% do dinheiro guardado. A escada existe para você não gastar tudo cedo demais: em 2008,
        quem comprou tudo na primeira queda perdeu 51% no caminho; quem seguiu a escada, 30%.
      </p>
      {cap ? (
        <LadderSteps released={cap.ladder_released} drawdown={dd} capScore={panic} />
      ) : (
        <p className="rounded border-2 border-ink p-4 font-bold">Escada sem número de hoje: nenhuma parte é mostrada como comprada ou liberada sem o dado do pânico.</p>
      )}

      <SectionTitle>Os três números de hoje</SectionTitle>
      <div className="grid gap-3 md:grid-cols-3">
        <Gauge
          title="Perigo de crash"
          value={crash?.score ?? null}
          unit=" de 100"
          band={crash == null ? "sem dado" : crash.score >= 70 ? "crash" : crash.score >= 50 ? "meio da queda" : crash.score >= 30 ? "machucado" : "calmo"}
          detail={dangerMeaning(crash?.score ?? null)}
        />
        <Gauge
          title="Pânico de venda"
          value={panic}
          unit=" de 100"
          band={panic == null ? "sem dado" : panic >= 70 ? "pânico forte" : panic >= 50 ? "pânico aparecendo" : panic >= 30 ? "medo começando" : "pouco medo"}
          detail={panicMeaning(panic)}
        />
        <Gauge
          title="Queda desde o topo"
          value={dd}
          unit="%"
          band={dd == null ? "sem dado" : dd >= 35 ? "crash" : dd >= 20 ? "bear market" : dd >= 10 ? "correção" : "queda pequena"}
          scale={60}
          detail={fallMeaning(dd)}
        />
      </div>
      <p className="mt-2 font-bold">
        Nota de 0 a 100: 0 é mercado calmo, 100 é o pior pânico já visto. Perigo alto não quer dizer comprar: quem
        manda comprar é a escada, que junta queda grande com pânico alto.
      </p>

      <SectionTitle>O passado: onde estamos na história</SectionTitle>
      <p className="mb-2 font-bold">
        Linha preta: perigo de crash. Linha azul: pânico de venda. O que olhar: quando a linha azul passa de 70,
        historicamente foi hora de comprar em partes. Arraste, dê zoom e passe o dedo para ver cada época.
      </p>
      <CrashChart points={CRASH_HISTORY} />
      <p className="mt-2 font-bold">
        Crises marcadas no gráfico: 2000, bolha da internet; 2008, crise dos bancos; 2020, covid; 2022, juros
        subindo; 2026, a queda de agora.
      </p>
      <HowItWorks>
        <p>
          Nos topos o perigo estava baixo: 30 em 2000, 11 em 2007, 12 em 2020, 14 em 2022, 9 em outubro de 2026.
          Ele sobe <strong>durante</strong> a queda, não antes. Não prevê crash.
        </p>
        <p>
          Retorno mediano do mercado americano no ano seguinte, por faixa de perigo: 0–30{" "}
          <strong className="num">+13,1%</strong>, 30–50 <strong className="num">+9,8%</strong>, 50–60{" "}
          <strong className="num">−0,2%</strong> (meio da queda, pior lugar), 60–70{" "}
          <strong className="num">+18,6%</strong>, 70+ <strong className="num">+23,2%</strong>.
        </p>
        <p>Acima de 50, alarme falso é a regra: 17 episódios em 36 anos, vários passaram sem crash.</p>
      </HowItWorks>

      <SectionTitle>Do que cada nota é feita</SectionTitle>
      <p className="mb-3 font-bold">
        Barra cheia: esse pedaço está gritando. Barra vazia: está calmo. Embaixo de cada nome, o que ele quer dizer.
      </p>
      <div className="grid gap-6 md:grid-cols-2">
        <ComponentBars title="Perigo de crash" components={crash?.components ?? []} fallback={RISK_FALLBACK} />
        <ComponentBars title="Pânico de venda" components={cap?.components ?? []} fallback={CAP_FALLBACK} />
      </div>
      <HowItWorks>
        <p>
          Pesos fixados antes do teste, não ajustados depois. Pedaço sem dado sai da conta e o resto reescala, nada
          é inventado.
        </p>
        <p>
          Crédito, preço caro ou barato da bolsa, largura do mercado e gasto das empresas de IA ficaram fora: sem
          fonte histórica gratuita confiável no que o projeto já usa.
        </p>
        <p>
          A escada protege nos crashes fundos (2000: pior queda do dinheiro −22% contra −43% comprando tudo no
          primeiro sinal; 2008: −30% contra −51%) e perde nas quedas rasas e na recuperação rápida de 2020. Comprar
          cedo demais é a regra: 9 das 16 partes viram o mercado cair mais 10% no ano seguinte. Por isso parte por
          parte.
        </p>
      </HowItWorks>

      <SectionTitle>Empresas boas que caíram muito</SectionTitle>
      <p className="mb-3 font-bold">
        Para olhar quando chegar a hora de comprar, não agora por impulso. Nota alta quer dizer: empresa com caixa,
        lucro e pouca dívida. Queda grande quer dizer: ficou barata perto do topo. As duas coisas juntas é o que
        interessa.
      </p>
      <QualityGrid quality={quality} />
      <HowItWorks>
        <p>
          Nota de 0 a 100 só com balanço anual publicado: caixa livre, retorno sobre o capital, dívida, margem,
          cobertura de juros, crescimento e gasto com estrutura. Empresa que depende de empréstimo para crescer
          perde nota.
        </p>
        <p>
          Limitação grave: o teste só tem empresas que sobreviveram, então todo retorno dele é otimista. Nota alta
          não voltou mais rápido que a média. Onde ela serve é como veto: barrar empresa quebrada disfarçada de
          barata, tipo a Oracle do cartão vermelho.
        </p>
        <p>
          Estudos completos no repositório: research/crash-risk.md, research/capitulation.md e
          research/quality-recovery.md. BTC e SOL seguem em observação, nos seus alvos de US$ 32 mil e US$ 40, com
          checagem de problema grave antes de qualquer compra.
        </p>
      </HowItWorks>

      <p className="mt-4 text-sm font-bold">
        Esta página relê o dado guardado a cada minuto. Número novo só quando a ferramenta roda no seu computador,
        todo dia depois das 21h15 ou na mão. Não é tempo real.
      </p>
    </div>
  );
}
