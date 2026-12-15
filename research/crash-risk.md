# Termômetro de risco de crash — bloco 1

Data do estudo: 15/12/2026. Comando: `tp crash-study`.
Código do escore: `crates/tp-core/src/crash.rs`. Estudo e linha do
relatório: `crates/tp-cli/src/crash_study.rs`.

## O que é

Escore diário de 0 a 100, pesos fixados antes do teste, sem ajuste fino:

| Componente | Peso | Fonte |
|---|---:|---|
| Queda do S&P 500 desde o topo de 3 anos | 25 | Yahoo `^GSPC` |
| Distância abaixo da média de 200 dias | 15 | Yahoo `^GSPC` |
| Volatilidade realizada de 20 dias | 15 | Yahoo `^GSPC` |
| VIX | 20 | Yahoo `^VIX` (desde 1990) |
| VIX / VIX3M | 10 | Yahoo `^VIX3M` (desde jul/2006) |
| Curva 10 anos − 5 anos | 10 | Yahoo `^TNX`, `^FVX` |
| Dólar, variação de 60 pregões | 5 | Yahoo `DX-Y.NYB` |

Componente faltando sai da conta e o resto é reescalado (antes de 2006
não há VIX3M). Primeiro escore: fim de 1990, depois de 200 pregões de
aquecimento. O teste cobre 2000–2002, 2007–2009, 2020, 2022 e 2026,
sem olhar o futuro: o escore de um dia usa só fechamentos até aquele dia.

## O que ficou de fora, e por quê

- **Crédito (spread high yield):** sem fonte histórica gratuita e
  estável nas fontes que o projeto já usa. HYG/LQD só começam em
  2007/2002 e são preço de ETF com cupom, não spread.
- **Valuation (CAPE, P/L futuro) e concentração:** sem série histórica
  gratuita confiável.
- **Largura do universo:** o universo atual é de hoje; aplicar nos anos
  2000/2008 seria viés de sobrevivência.
- **Semicondutores, Nvidia, cripto:** histórico curto ou específico
  demais para o teste longo; cripto continua em observação, como sempre.
- **Capex de IA, dívida de neocloud:** sem série diária pública.

Nada disso foi inventado nem estimado. Se um dia houver fonte, entra
como componente novo e o teste roda de novo.

## Resultado: não prevê, confirma

Escore no topo de cada queda grande:

| Topo | Escore no topo | Maior nos 60 pregões antes | 20 pregões depois |
|---|---:|---:|---:|
| dot-com, 24/03/2000 | 30 | 47 | 43 |
| 2008, 09/10/2007 | 11 | 51 | 24 |
| covid, 19/02/2020 | 12 | 21 | 87 |
| 2022, 03/01/2022 | 14 | 33 | 29 |
| 2026, 06/10/2026 | 9 | 23 | 24 |

Nos dois casos em que o escore subiu antes (2000 e 2007) foi a curva de
juros invertida, meses antes e sem dizer quando. Como previsão de crash,
reprovou.

Episódios (escore acima do limiar, fundidos com menos de 60 pregões de
distância), desde o fim de 1990:

- **≥ 50:** 17 episódios em ~36 anos. Mistura queda de verdade (2000,
  2008, 2020, 2022) com susto que passou (1998, 2010, 2011, 2015, 2018,
  2023, 2025). Falso positivo é a regra, não a exceção.
- **≥ 60:** 12 episódios, 570 dias.
- **≥ 70:** 11 episódios, 287 dias, quase todos já no meio ou no fim da
  queda.

Retorno do S&P 500 nos 252 pregões seguintes, por faixa do escore:

| Faixa | Dias | Mediana | Negativo |
|---|---:|---:|---:|
| 0–30 calmo | 5.077 | +13,1% | 15% |
| 30–50 atenção | 1.616 | +9,8% | 32% |
| 50–60 estresse | 528 | −0,2% | 50% |
| 60–70 | 282 | +18,6% | 20% |
| 70+ crash | 287 | +23,2% | 11% |

Leitura honesta: a faixa 50–60 é o meio da queda, o pior lugar para
comprar e o pior lugar para vender no pânico. Acima de 70 o escore já
se comporta como capitulação (bloco 2), não como aviso. Ou seja, o
termômetro mede onde a queda está, não para onde ela vai.

## Decisão

Entra **só em observação**: uma linha no relatório diário de mercados
(`tp markets`) e o campo `crash_risk` no JSON do painel, marcados como
observação. Sem alerta no Telegram, sem ordem, sem mexer no setup
diário, no semanal nem em cripto. Em 15/12/2026 o escore estava em
53/100, faixa de estresse, maior peso a queda desde o topo — coerente
com o S&P cerca de 12% abaixo do topo de outubro.

Os blocos 2 (capitulação e tranches) e 3 (qualidade) só começam depois
deste resultado ser aceito, como combinado na proposta.
