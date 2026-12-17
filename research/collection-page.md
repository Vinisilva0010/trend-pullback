# Bloco 3: página visual da coleta (/coleta)

16 de dezembro de 2026. Os blocos 1 e 2 (PRs #17 e #18) começaram a
coleta ao vivo de todo sinal do setup diário e do contexto do dia do
sinal. O Vini aceitou os dois e perguntou se o desenvolvimento tinha
acabado; o próximo bloco construível agora era a página para ver a
coleta crescendo, pronta para encher conforme os sinais chegam.

## O que a página mostra

Em linguagem prática, com a resposta do dia primeiro: quantos sinais
foram coletados, quantos passaram do gatilho, quantas compras
práticas foram decididas e executaram, quantos trades fecharam, o
resultado somado em R (R explicado na página: o risco de cada
compra), a separação dentro/fora da janela de FOMC/CPI (lado do dia
do sinal), as últimas gravações e o progresso até o critério escrito
antes dos dados: 100 compras práticas fechadas ou 12 meses de coleta
(`research/signal-context.md`). Detalhe técnico atrás de "Como
funciona". Estado vazio honesto: zero é zero, e enquanto os números
não chegam a página diz isso em vez de mostrar número inventado.

## Como o número chega na página

Os CSVs moram no computador do Vini (`data/live/signals/` e
`data/live/signals-context/`). A rodada diária (`tp markets`, 21h15)
já publica um JSON de mercados para o painel; agora ela publica
junto um resumo de contagens da coleta (`collection_json` em
`signal_log.rs`, só leitura dos CSVs), o schema do painel preserva
esse resumo na entrada e a página `/coleta` lê dele. Sem puxar o
código novo no computador dele, a página mostra o aviso de que os
números ainda não chegaram; a coleta dos blocos 1 e 2 continua
gravando do mesmo jeito.

## O que isso decide

Nada. É a vitrine da coleta: nenhum alerta, conta fictícia, ordem ou
sinal lê a coleta nem a página. Setup diário, avisos e Telegram
intocados. A entrada nova ("Coleta") entra no menu Mais do celular,
depois de Eventos, sem tirar nem apertar botão nenhum; Avisos segue
na barra de baixo.
