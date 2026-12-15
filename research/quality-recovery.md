# Qualidade para comprar no crash (bloco 3) — estudo

Data: 15/12/2026. Comando: `tp quality-study`. Código do escore:
`crates/tp-core/src/quality.rs`. Linha diária no relatório de mercados,
marcada como observação.

## Pergunta

Nem tudo que cai 80% volta. Um escore de qualidade feito só com
fundamento anual publicado antes da queda separa quem volta forte de
quem fica pelo caminho?

## Método

- Universo: as 65 empresas dos EUA de `config/trade_universe.csv`
  (ETFs e fundos de commodity fora).
- Fundamento: SEC EDGAR `companyfacts`, só 10-K anual (fp FY)
  **publicado até a data de entrada** de cada episódio, sem olhar o
  futuro. Conceitos mesclados por fim de período com prioridade, para
  conceito descontinuado não esconder o atual (foi assim que a dívida
  da Oracle, US$ 130 bi em `DebtLongtermAndShorttermCombinedAmount`,
  entrou; sem isso ela pontuava como sem dívida). Valor com mais de
  400 dias de defasagem em relação ao ano da receita conta como
  faltante.
- Escore 0–100, pesos fixados antes do teste: margem de caixa livre
  (fluxo operacional menos capex, sobre receita) 20, retorno sobre
  capital investido 20, dívida líquida sobre EBITDA 20, margem bruta
  nível e estabilidade 15, cobertura de juros 10, crescimento de
  receita 10, capex sobre receita 5. Componente faltante sai e o
  resto reescala; com menos de metade do peso, sem escore (banco e
  seguradora quase nunca pontuam, e isso é honesto).
- Episódios: primeiro fechamento com S&P 500 pelo menos 15% abaixo do
  topo de 3 anos — 08/08/2011 (−19,4% no fundo), 20/12/2018 (−19,8%),
  09/03/2020 (−33,9%), 09/05/2022 (−25,4%), 04/04/2025 (−18,9%).
  **2000 e 2008 ficaram fora**: o XBRL do EDGAR só existe a partir de
  ~2009, e sem filing com data não há teste sem olhar o futuro.
- Preço: Yahoo, fechamento ajustado. Comparação principal só entre
  empresas pelo menos 20% abaixo do próprio topo de 3 anos na entrada
  (queda comparável). Retorno mediano em 12/24/36 meses, pior ponto
  nos 36 meses seguintes e tempo para recuperar o topo anterior.

## Limitação grave, com todas as letras

**O universo só tem sobreviventes.** São as empresas grandes que a
ferramenta acompanha hoje. Empresa que quebrou, foi deslistada ou saiu
do índice nos crashes passados não está aqui, e não há fonte gratuita
confiável de universo histórico ponto-no-tempo com fundamento para
montar isso. Consequência: todo retorno abaixo é otimista, e o escore
baixo parece melhor do que é, porque o escore baixo que morreu não
aparece. Só essa limitação já manda o bloco para observação.

## Resultado (empresas ≥20% abaixo do topo, todos os episódios juntos)

| faixa | n | 12m | 24m | 36m | pior ponto | recuperou o topo |
|---|---|---|---|---|---|---|
| 0–40 | 6 | +51,9% | +35,3% (3) | +43,8% (3) | −10,9% | 4/6, mediana 0,7 ano |
| 40–55 | 5 | +24,8% | +57,7% | +79,2% | −21,7% | 3/5, mediana 1,8 ano |
| 55–70 | 14 | +31,4% | +91,1% (11) | +119,8% (11) | −11,6% | 14/14, mediana 0,5 ano |
| 70+ | 89 | +31,9% | +68,6% (65) | +76,6% (65) | −10,0% | 78/89, mediana 0,7 ano |

Por episódio (só ≥20% abaixo do topo, retorno mediano 12/24/36 meses):

- 2011: 55–70 (n=4) +25,3/+58,8/+78,2; 70+ (n=13) +24,9/+79,2/+97,9.
- 2018: 40–55 (n=2) +27,1/+81,4/+102,2; 55–70 (n=3)
  +63,4/+178,1/+239,7; 70+ (n=13) +48,2/+92,7/+145,6.
- 2020: 0–40 (n=1, Tesla) +453,9/+606,4/+326,6; 40–55 (n=1)
  +1,5/−21,4/−11,4, pior ponto −58,2%, nunca recuperou o topo;
  55–70 (n=3) +86,4/+73,7/+108,4; 70+ (n=18) +57,9/+71,8/+54,2.
- 2022: 0–40 (n=2) +30,4/+21,9/+24,3; 40–55 (n=2)
  +11,8/+93,9/+748,3; 55–70 (n=1) +23,0/+70,7/+72,2; 70+ (n=21)
  +4,6/+40,5/+32,6, pior ponto −22,2%.
- 2025: 0–40 (n=3) +52,4% em 12m; 55–70 (n=3) +15,3%; 70+ (n=24)
  +21,3%. Janelas de 24/36 meses ainda não fecharam.

## Leitura

1. **Escore alto não voltou mais rápido nem mais seguro que o médio.**
   A faixa 55–70 bateu a 70+ em 24 e 36 meses e recuperou o topo em
   14 de 14 casos. A 70+ teve o pior ponto um pouco menor (−10,0%
   contra −11,6%), diferença pequena demais para virar regra.
2. **O escore satura.** 89 das 114 observações caíram na faixa 70+:
   empresa grande sobrevivente pontua alto quase por definição, então
   a faixa de cima não discrimina quase nada dentro desta lista.
3. **Escore baixo que sobreviveu rebateu forte** (Tesla em 2020 é o
   caso extremo). É o viés de sobrevivência falando: o escore baixo
   que quebrou não está na tabela.
4. O que o escore faz bem é vetar o absurdo: capex perto da receita
   com caixa livre negativo e dívida grande não entra na lista curta
   (Oracle hoje fica abaixo de 60 exatamente por isso). Vetar não é
   o mesmo que escolher vencedor.

## Veredito

**Observação, sem alerta.** Não passou: não separa recuperação, satura
no universo atual e o teste é otimista por construção. A linha diária
mostra a lista curta (queda ≥20% do topo de 3 anos, qualidade ≥60)
como observação para o dono olhar, nunca como ordem de compra. Ligar
alerta exigiria universo histórico sem viés de sobrevivência, que a
fonte gratuita não entrega.

## Lista curta de 15/12/2026 (qualidade, queda do topo de 3 anos)

NVDA 100 (−50,1%), ADBE 98 (−68,8%), NFLX 97 (−56,3%), ISRG 97
(−34,2%), MSFT 94 (−23,9%), GOOGL 91 (−34,7%), QCOM 89 (−41,0%),
CRM 90 (−55,6%), AVGO 88 (−27,1%), AMD 87 (−36,0%), ABT 81 (−23,4%),
CAT 80 (−50,2%), TXN 73 (−21,3%), TSLA 67 (−25,3%), UPS 67 (−21,0%),
UNH 65 (−43,0%), NKE 62 (−70,2%). De 65 empresas, 51 pontuaram.

Leitura do dia, sem virar recomendação: a queda já é funda em nome de
qualidade alta (Adobe, Netflix, Nvidia pela metade ou mais), o que
combina com o termômetro do bloco 1 em estresse e a capitulação do
bloco 2 em 49, ainda sem tranche conservadora liberada. Lista curta
não é sinal de fundo.

## Cripto

Sem escore de qualidade para BTC e SOL: liquidez, desenvolvedores,
taxas e histórico de downtime/hack não têm série pública gratuita
confiável e comparável para testar sem inventar número. BTC e SOL
seguem em observação, nos alvos do dono (BTC US$ 32 mil, SOL US$ 40)
com checagem de problema grave antes de comprar. Não promover cripto
por vontade.

## Reprodução

O backtest foi rodado fora do Rust com a mesma fórmula e os mesmos
dados (EDGAR + Yahoo), números acima. `cargo test` não foi executado
no ambiente que escreveu este bloco (sem toolchain Rust): rodar
`cargo test -p tp-core quality` e `tp quality-study` antes do merge.
