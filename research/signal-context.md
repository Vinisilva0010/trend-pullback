# Bloco 2: contexto do dia do sinal, coletado ao vivo

16 de dezembro de 2026. O bloco 1 (eventos FOMC/CPI) foi mergeado no
PR #17 junto com a coleta ao vivo de todo sinal do setup diário. O
Vini perguntou se tinha mais coisa para desenvolver e mandou fazer.

## Por que este bloco, e não os outros

- Página visual da coleta: útil, mas a coleta começou agora. Página
  mostrando zero não prova nada, e página pode ser feita depois, com
  dado acumulado. Dado de hoje não coletado se perde para sempre.
- Estudo de balanço (earnings) no passado: a data histórica de
  balanço de cada empresa não tem fonte gratuita confiável do jeito
  que era conhecida na época. Sem isso, o estudo olharia o futuro sem
  perceber. Não inventar: em vez de estudar o passado com data
  duvidosa, coletar ao vivo a distância para o próximo balanço, que a
  rodada já busca no calendário da Nasdaq para os alertas.
- Contexto do dia: é o bloco 2 do plano do fundo ("histórico de dado
  limpo acumulado todo dia"). Cada sinal passa a gravar, no fechamento
  do dia do sinal, sem olhar o futuro: setor, dia da semana,
  fechamento, variação média de 14 dias (ATR) e ela em % do preço,
  distância do stop em ATRs, tamanho do candle em %, volume contra a
  média de 20 dias, distância das médias de 8 e 80 dias, retorno de
  5 e 20 dias, distância da máxima de 60 dias, retorno de 1 e 5 dias
  e distância da média de 80 do SPY e do QQQ no mesmo dia, e dias até
  o próximo balanço da empresa como conhecido na rodada.

## Onde fica

`data/live/signals-context/AAAA-MM.csv`, um arquivo por mês, uma
linha por sinal, mesma chave do arquivo de sinais
(`data/live/signals/`). Deduplicado por chave. Só sinais dos últimos
14 dias entram, igual à coleta de estágios: nada de preencher passado
com resultado já conhecido. `seen_ms` grava quando foi coletado.

Limitação declarada: o calendário de balanços é lido 14 dias para a
frente. Campo vazio quer dizer "nenhum balanço conhecido dentro dessa
janela na rodada", não prova de que não há balanço. Setor vem do mapa
que o código já usa para avisar dois trades do mesmo setor; ativo fora
do mapa fica vazio, sem chute.

## O que isso decide

Nada. Nenhum alerta, conta fictícia, ordem ou sinal lê esse arquivo.
É coleta, igual ao histórico de notícias: só os dados vão dizer
depois o que é melhor.

## Critério escrito antes dos dados

Quando houver pelo menos 100 compras práticas fechadas coletadas ao
vivo, ou 12 meses de coleta, o que vier primeiro com número que
preste, medir uma pergunta por vez, com a mesma régua do bloco 1:
efeito nas duas metades cronológicas da coleta, sem olhar o futuro,
comparando média em R e pior sequência. Primeira fila: sinal perto de
balanço (até 5 dias) contra longe; sinal forte (stop acima de 1,5 ATR,
que já passou no passado) confirmado ao vivo; SPY longe da média de
80 contra perto. Só vira regra se melhorar resultado ou cortar a pior
perda fora da amostra. Se não, morre registrado, igual aos outros.
