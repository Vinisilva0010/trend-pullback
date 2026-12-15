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

function capBand(score: number | null): string {
  if (score == null) return "sem dado";
  if (score >= 70) return "capitulação";
  if (score >= 50) return "forte";
  if (score >= 30) return "começando";
  return "baixa";
}

function drawdownBand(dd: number | null): string {
  if (dd == null) return "sem dado";
  if (dd >= 35) return "crash";
  if (dd >= 20) return "bear market";
  if (dd >= 10) return "correção";
  return "leve";
}

function HowItWorks({ children }: { children: React.ReactNode }) {
  return (
    <details className="mt-3 rounded border-2 border-line p-3">
      <summary className="cursor-pointer font-black">Como funciona</summary>
      <div className="mt-2 space-y-2 leading-relaxed">{children}</div>
    </details>
  );
}

export default async function CrashPage() {
  const markets = await getMarkets();
  const crash = markets?.crash_risk ?? null;
  const cap = markets?.capitulation ?? null;
  const quality = markets?.quality ?? null;
  const hasData = Boolean(crash || cap);
  return (
    <div>
      <h1 className="text-2xl font-black">Crash</h1>
      <p className="mt-1 font-bold">Observação, não alerta. Não manda comprar nem vender.</p>
      {markets ? <Freshness ms={markets.generated_ms} label="Dados de crash" maxHours={50} /> : null}
      {!hasData ? (
        <p className="mb-4 rounded border-2 border-ink bg-accent-soft p-3 font-bold">
          Ainda sem dado nesta rodada. Os números aparecem quando a ferramenta roda o relatório de mercados no seu
          computador, todo dia depois das 21h15 ou na mão. O gráfico abaixo já vale.
        </p>
      ) : null}

      <div className="grid gap-3 md:grid-cols-3">
        <Gauge
          title="Risco de crash"
          value={crash?.score ?? null}
          unit="/100"
          band={crash?.band ?? "sem dado"}
          detail={crash ? `Maior peso hoje: ${crash.top}.` : undefined}
        />
        <Gauge
          title="Capitulação"
          value={cap?.score ?? null}
          unit="/100"
          band={capBand(cap?.score ?? null)}
          detail={
            cap
              ? [cap.vix != null ? `VIX ${cap.vix.toFixed(1)}` : null, cap.rsi != null ? `RSI ${cap.rsi.toFixed(0)}` : null, `maior peso: ${cap.top}`]
                  .filter(Boolean)
                  .join(" · ")
              : undefined
          }
        />
        <Gauge
          title="Queda desde o topo"
          value={cap?.drawdown ?? null}
          unit="%"
          band={drawdownBand(cap?.drawdown ?? null)}
          scale={60}
          detail="S&P 500 contra o topo de 3 anos."
        />
      </div>

      <div className="mt-3">
        <LadderSteps released={cap?.ladder_released ?? 0} drawdown={cap?.drawdown ?? null} capScore={cap?.score ?? null} />
      </div>

      <SectionTitle>Desde 1990</SectionTitle>
      <p className="mb-2 font-bold">Preto: risco. Azul: capitulação. Pior dia de cada mês, mesma fórmula do código.</p>
      <CrashChart points={CRASH_HISTORY} />
      <HowItWorks>
        <p>
          Nos topos o risco estava baixo: 30 em 2000, 11 em 2007, 12 em 2020, 14 em 2022, 9 em outubro de 2026.
          Ele sobe <strong>durante</strong> a queda, não antes. Não prevê crash.
        </p>
        <p>
          Retorno mediano do S&amp;P 500 no ano seguinte por faixa de risco: 0–30 <strong className="num">+13,1%</strong>,
          30–50 <strong className="num">+9,8%</strong>, 50–60 <strong className="num">−0,2%</strong> (meio da queda, pior lugar),
          60–70 <strong className="num">+18,6%</strong>, 70+ <strong className="num">+23,2%</strong>.
        </p>
        <p>Acima de 50, falso positivo é a regra: 17 episódios em 36 anos, vários passaram sem crash.</p>
      </HowItWorks>

      <SectionTitle>Do que cada número é feito</SectionTitle>
      <p className="mb-3 font-bold">Barra cheia: componente gritando. Barra vazia: calmo. Passe o mouse para a explicação.</p>
      <div className="grid gap-6 md:grid-cols-2">
        <ComponentBars title="Risco de crash" components={crash?.components ?? []} fallback={RISK_FALLBACK} />
        <ComponentBars title="Capitulação" components={cap?.components ?? []} fallback={CAP_FALLBACK} />
      </div>
      <HowItWorks>
        <p>
          Pesos fixados antes do teste, não ajustados depois. Componente sem dado sai da conta e o resto reescala,
          nada é inventado.
        </p>
        <p>
          Crédito, valuation, largura do mercado e capex de IA ficaram fora: sem fonte histórica gratuita
          confiável no que o projeto já usa.
        </p>
        <p>
          A escada protege nos crashes fundos (2000: pior queda da carteira −22% contra −43% comprando tudo no
          primeiro sinal; 2008: −30% contra −51%) e perde nas quedas rasas e na recuperação rápida de 2020.
          Comprar cedo demais é a regra: 9 das 16 tranches viram o índice cair mais 10% no ano seguinte.
        </p>
      </HowItWorks>

      <SectionTitle>O que pode voltar forte</SectionTitle>
      <p className="mb-3 font-bold">Caiu 20% ou mais do topo e mantém qualidade 60+. Não é sinal de fundo nem recomendação.</p>
      <QualityGrid quality={quality} />
      <HowItWorks>
        <p>
          Qualidade 0–100 só com fundamento anual publicado: caixa livre 20, retorno sobre capital 20, dívida
          líquida/EBITDA 20, margem bruta 15, cobertura de juros 10, crescimento 10, capex 5.
        </p>
        <p>
          Limitação grave: o teste só tem empresas que sobreviveram, então todo retorno dele é otimista. Escore
          alto não voltou mais rápido que o médio. Onde ele serve é como veto do absurdo, tipo a Oracle.
        </p>
        <p>
          Estudos completos no repositório: research/crash-risk.md, research/capitulation.md e
          research/quality-recovery.md. BTC e SOL seguem em observação, nos seus alvos, com checagem de problema
          grave antes de qualquer compra.
        </p>
      </HowItWorks>

      <p className="mt-4 text-sm font-bold">
        Esta página relê o dado guardado a cada minuto. Número novo só quando a ferramenta roda no seu computador.
        Não é tempo real.
      </p>
    </div>
  );
}
