# Capitulação de ações e escadas de caixa (bloco 2)

Teste em 15/12/2026, S&P 500 diário do Yahoo de 1990 a 2026, sem olhar
o futuro: o escore de um dia usa só dado até aquele dia. Caixa rende
zero no teste (conservador: na prática renderia juros, o que melhora
todas as escadas contra comprar tudo). Fundo de cada episódio é
conhecido depois e aparece só para relatório.

## Escore de capitulação (0-100)

Componentes e pesos fixados antes do teste: queda desde o topo de
3 anos (25), VIX no percentil dos 5 anos anteriores (20), RSI 14 (15),
VIX contra VIX3M (10, desde 2006), distância da média de 200 dias (10),
velocidade da queda em 20/60 pregões (10), fatia do volume do SPY em
dias de queda nos últimos 10 pregões (10, SPY desde 1993). Componente
faltando sai e o resto reescala.

Fora, documentado: largura do mercado e percentual em mínima de
52 semanas (universo atual em 2000/2008 seria viés de sobrevivência),
put/call e spread de crédito parando de abrir (sem fonte histórica
gratuita confiável no que o projeto já usa). Nada inventado.

Retorno mediano do índice depois, por faixa do escore:

| faixa | 6 meses | 12 meses | 24 meses |
|---|---|---|---|
| 0-30 | +5,6% (neg 23%) | +11,5% (neg 17%) | +20,0% (neg 15%) |
| 30-45 | +8,0% (neg 32%) | +12,9% (neg 31%) | +26,8% (neg 27%) |
| 45-55 | +9,3% (neg 32%) | +16,9% (neg 32%) | +31,2% (neg 25%) |
| 55-65 | +6,1% (neg 35%) | +18,5% (neg 30%) | +33,3% (neg 26%) |
| 65-75 | +7,7% (neg 30%) | +21,7% (neg 16%) | +41,0% (neg 15%) |
| 75+ | +6,6% (neg 28%) | +21,8% (neg 13%) | +33,8% (neg 11%) |

Capitulação alta melhora o retorno de 12/24 meses e corta a chance de
perda, mas em 6 meses ainda é comum cair mais: comprar cedo demais é a
regra, não a exceção. Nas tranches da escada conservadora, 9 de 16
viram o índice cair mais 10% no ano seguinte; na equilibrada, 11 de 17.

## Escadas testadas

Tranche só libera com queda E capitulação nas marcas, uma vez por
episódio (episódio reinicia quando a queda volta a menos de 5%).

- Conservadora: 20% do caixa em queda/capitulação 15/50, 25/60,
  35/70, 45/80, 55/90.
- Equilibrada: 25% em 10/45, 20/55, 30/65, 40/75.
- Front-loaded: 40/30/20/10% em 10/40, 20/55, 30/70, 45/85.
- Alternativas: tudo no primeiro sinal (queda 10% e capitulação 45)
  e nunca comprar (0% em tudo).

## Resultado por episódio (queda máxima de 15% ou mais)

Retorno é da carteira (caixa + índice) 6/12/24 meses depois da primeira
tranche. Pior queda é da carteira, da primeira compra até 2 anos depois
do fim do episódio.

### 2000-2002 (queda máxima 49,1%, fundo 09/10/2002)

| regra | investiu | preço médio | pior queda | 6/12/24m |
|---|---|---|---|---|
| conservadora | 80% | 1025 | -22,3% | +0,8/+2,1/-11,7% |
| equilibrada | 100% | 1095 | -30,4% | -3,2/-6,5/-19,7% |
| front-loaded | 100% | 1160 | -34,4% | -5,2/-10,3/-24,2% |
| tudo no 1º sinal | 100% | 1365 | -43,1% | -13,3/-21,1/-35,6% |

### 2008-2009 (queda máxima 56,8%, fundo 09/03/2009)

| regra | investiu | preço médio | pior queda | 6/12/24m |
|---|---|---|---|---|
| conservadora | 80% | 1052 | -29,6% | -1,0/-18,8/+6,5% |
| equilibrada | 100% | 1121 | -40,0% | -2,6/-19,1/+1,8% |
| front-loaded | 100% | 1196 | -44,0% | -4,2/-24,2/-4,6% |
| tudo no 1º sinal | 100% | 1390 | -51,3% | -10,5/-34,8/-17,9% |

### 2020 (queda máxima 33,9%, fundo 23/03/2020)

| regra | investiu | preço médio | pior queda | 6/12/24m |
|---|---|---|---|---|
| conservadora | 40% | 2607 | -10,3% | +12,6/+19,5/+24,0% |
| equilibrada | 75% | 2558 | -15,9% | +27,0/+36,7/+53,5% |
| front-loaded | 90% | 2632 | -17,6% | +29,0/+40,3/+60,0% |
| tudo no 1º sinal | 100% | 2979 | -24,9% | +16,8/+27,9/+47,2% |

### 2022 (queda máxima 25,4%, fundo 12/10/2022)

| regra | investiu | preço médio | pior queda | 6/12/24m |
|---|---|---|---|---|
| conservadora | 40% | 3778 | -9,8% | +0,3/+3,8/+15,3% |
| equilibrada | 50% | 3994 | -11,5% | -3,0/+1,0/+13,2% |
| front-loaded | 70% | 4031 | -14,8% | -4,8/+0,7/+17,7% |
| tudo no 1º sinal | 100% | 4272 | -16,3% | -12,2/-4,7/+18,2% |

Quedas rasas (1998, 2011, 2018, 2025, todas perto de 19%): as escadas
investiram só a primeira tranche (20-40% do caixa) e ficaram muito
atrás de comprar tudo no primeiro sinal, que rendeu +16 a +19% em
6 meses. É o preço da proteção: em queda que não vira crash, caixa
parado é retorno perdido.

## Hoje (15/12/2026)

S&P 500 em 6.893, queda de 11,8% desde o topo, capitulação 49/100,
VIX 25,4, RSI 31. A escada conservadora não liberou nada neste
episódio; a próxima tranche é queda de 15% com capitulação 50. A
equilibrada já teria liberado a primeira tranche de 25% em 20/11/2026
e a front-loaded 40% no mesmo dia.

## Veredito

Observação apenas, sem alerta. A escada conservadora cumpre o papel de
proteção: nos dois crashes fundos cortou a pior queda da carteira de
-43/-51% (tudo no primeiro sinal) para -22/-30% e comprou bem mais
barato. Mas não bate as alternativas fora da amostra de forma limpa:
perde feio nas quedas rasas e na recuperação rápida, são poucos
episódios (8 com queda de 15% ou mais em 36 anos) e comprar cedo
demais continua sendo a regra. A linha diária mostra o escore e o que
a escada conservadora teria liberado; ligar alerta de tranche é
decisão do dono, com esses números na frente.
