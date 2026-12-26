# Hoje, S ou R: onde o WordCraft ganha tempo no CI e no Printing

*Estudo comparativo, 26 de dezembro de 2026. [English version](README.md). Os dados e os gráficos estão nesta pasta, e o
[`analysis.py`](analysis.py) refaz todos os números do modelo.*

## Em resumo

| | Hoje | Com S | Com R |
|---|---:|---:|---:|
| PR **sem** Printing (cerca de metade) | 27,8 min | **21,8 min** | **21,8 min** |
| PR **com** Printing | 40,5 min | **30,8 min** | **28,8 min** |
| Espera economizada por dia, somando as PRs | | **13,5 h** | **15,1 h** |
| Espaço de cache ocupado | 9,5 GB | 7,7 GB | 8,3 GB |

*Médias. Hoje é o que aconteceu de 14 a 25 de dezembro. S e R são estimativas do pacote completo: CI novo, Printing novo no Windows e
nenhuma PR sem cache. Se as perdas de cache continuarem como hoje, os ganhos caem para 6,8 h (S) e 8,1 h (R) por dia.*

- **Qual economiza mais? A R**, mas por pouco: 1,6 h por dia a mais que a S.
- **O que mais economiza não é a S nem a R.** São as duas coisas que elas têm em comum: parar de perder cache (6,0 h por dia) e o CI novo (5,6 h).
- **Qual é a mais rápida? A R**: uns 2 min a menos que a S na espera de uma PR com Printing.
- **O próximo limite é o Mac.** Com a R, ele passa a ser o teste que mais vezes termina por último.

## 1. O que comparamos

Toda PR do WordCraft roda o **CI** no Linux. Se ela mexe na interface, roda também o **Printing**, no Windows e no Mac. A PR só fica
pronta quando o **mais lento** deles termina. Chamamos esse tempo de **espera**.

| Situação | CI (Linux) | Printing no Windows | Printing no Mac |
|---|---|---|---|
| **Hoje** | recompila todos os nossos crates | compila duas vezes | como está |
| **S** | CI novo: só recompila o que mudou | compila **uma vez** só | como está |
| **R** | CI novo, igual ao da S | uma vez só, e **guarda os nossos crates** no cache | como está |

- **Crate** é cada um dos pedaços em que o programa é dividido.
- **Cache** é o que fica guardado já compilado, para não refazer. O GitHub dá 10 GB por repositório.
- O **CI novo** é a PR ([#12089](https://github.com/storytold/wordcraft/pull/12089)). Ele é o mesmo na S e na R.
- **Nenhum teste foi retirado**: no Windows, as três versões passam os mesmos 1.689.

## 2. De onde vêm os números

| Dado | Quantidade | Para que serve |
|---|---:|---|
| Pushes de PR no WordCraft em que tudo passou, 14 a 25 de dezembro | 1.255 (584 com Printing) | a situação real |
| Os mesmos dados em 26 de dezembro | 264 | conferir o dia de hoje |
| Experimento no Windows: hoje, S e R, com a mesma mudança | 135 rodadas | quanto S e R ganham |
| Experimento do CI, do [primeiro estudo](../pr-gate-study/README.pt-BR.md) | 80 rodadas | quanto o CI novo ganha |
| Simulação com atualizações reais em repositórios de teste | 85 rodadas até as 19h | conferir o cache e os tempos |

"Hoje" foi **medido**. "S" e "R" foram **calculadas**: pegamos cada PR real e aplicamos a ela o ganho medido nos experimentos. As contas
usam o tempo de máquina de cada teste e não incluem o tempo na fila.

## 3. Metade das PRs não usa o Printing

De 1.569 pushes de PR em 12 dias, 795 (51%) rodaram o Printing e 774 (49%) não. São dois mundos diferentes:

![Espera média por situação](figures/pt-BR/1-wait.png)

**Sem Printing**, a PR espera só o CI. S e R dão o mesmo resultado, e todo o ganho vem do CI novo: de 27,8 para 22,7 min, ou 21,8 se o
cache nunca se perder.

**Com Printing**, o CI novo sozinho quase não ajuda (de 40,5 para 39,9 min), porque a PR continua esperando o Windows ou o Mac.

| PR com Printing | Espera média | Metade fica pronta em até | Prontas em 30 min |
|---|---:|---:|---:|
| Hoje | 40,5 min | 33,5 min | 24% |
| S, com as mesmas perdas de cache | 38,1 min | 30,4 min | |
| R, com as mesmas perdas de cache | 36,5 min | 28,0 min | |
| S, sem perder cache | 30,8 min | 28,9 min | 59% |
| **R, sem perder cache** | **28,8 min** | **26,5 min** | **73%** |

![Parte das PRs prontas ao longo do tempo](figures/pt-BR/4-ready.png)

## 4. Perder o cache é o que mais custa

Em 21% das PRs com Printing, faltou o cache do Windows ou do Mac. Elas esperaram **65 min**, contra **34 min** das outras.

![Espera e perdas de cache por dia](figures/pt-BR/2-days.png)

Os dias lentos são os dias sem cache: em 21 de dezembro, 71% das PRs com Printing ficaram sem ele, e a espera média foi de 62 min. Além
disso, 28 rodadas do Windows foram canceladas ao bater no limite de 90 min. Elas não entram nas contas, então a situação real foi um pouco
pior do que mostramos.

**A causa mais provável é a falta de espaço.** O repositório ocupa 9,5 dos 10 GB, e o GitHub apaga caches quando falta lugar. A PR
([#12050](https://github.com/storytold/wordcraft/pull/12050)) já ajudou: em 26 de dezembro, nenhuma das 111 PRs com Printing ficou sem o cache do
Windows. Mas 7 ficaram sem o do Mac.

## 5. Como a economia acontece

![De onde vêm as horas economizadas](figures/pt-BR/3-hours.png)

| Passo | Horas por dia | Quem ganha |
|---|---:|---|
| 1. Parar de perder cache | **6,0** | principalmente as PRs com Printing |
| 2. CI novo | **5,6** | principalmente as PRs sem Printing |
| 3. S: o Windows compila uma vez só | 1,8 | só as PRs com Printing |
| 4. R: o Windows guarda os nossos crates | 1,6 | só as PRs com Printing |
| **Total com S** (passos 1 a 3) | **13,5** (de 11,4 a 15,6) | |
| **Total com R** (passos 1 a 4) | **15,1** (de 13,2 a 17,0) | |

Os passos foram somados nesta ordem; em outra ordem, a divisão entre eles mudaria um pouco. O passo 1 é um **teto**: supõe que nenhuma
PR perca o cache. Se só metade das perdas acabar, o total fica perto de 10 h com S e de 12 h com R.

São horas somadas de todas as PRs. Quem abre uma PR economiza minutos.

## 6. Por que ganhar no Windows não vira tudo ganho na espera

No Windows, a R economiza bem mais que a S. Na espera, a diferença entre elas encolhe para uns 2 min:

![Os três testes e a espera](figures/pt-BR/5-jobs.png)

- **A PR espera o mais lento dos três.** Com a R, os três ficam quase iguais (23, 25 e 24 min), e basta um deles cair numa máquina lenta
  para segurar a PR. Por isso a espera média é de 28,8 min, e não de 25.
- **O gargalo muda de lugar.** Hoje o Windows é o último em 59% das PRs. Com a R, o Mac passa a ser o último em 39%, o Windows em 35% e o
  CI em 26%.

A partir daí, melhorar só o Windows rende cada vez menos. **O próximo ganho tem que vir do Mac.**

## 7. S contra R no Windows

![As 135 rodadas do experimento](figures/pt-BR/6-windows.png)

| Mudança em | Hoje | S | R |
|---|---:|---:|---:|
| só a interface | 30,9 min | 28,0 min | **20,2 min** |
| interface + `engine` | 31,7 min | 27,8 min | **24,9 min** |
| interface + `layout` | 31,6 min | 25,9 min | **22,5 min** |
| **Média, com o peso das PRs reais** | 31,3 min | 27,4 min | **22,1 min** |

- **Hoje**, o Windows compila tudo e depois compila uma parte de novo, por uns 6 min, para rodar 17 testes que levam menos de 1 segundo.
- **A S** faz os dois comandos usarem a mesma compilação. A segunda cai pela metade.
- **A R** também guarda os nossos crates e recompila só o que a PR atinge: uns 5 em vez de 28.

**Nos pushes para a `main`, S e R empatam** (25,1 e 25,9 min na simulação, contra 29,5 hoje), porque a R gasta uns 3 min no fim guardando a
cópia nova.

**A nossa regra.** Antes de medir, decidimos que a S precisaria cortar 3 min da espera do Printing. Contando só as PRs com o cache exato, como
nas análises que fixaram a regra, ela cortou **2,9 min** (de 1,4 a 4,2): **não passou, por muito pouco**. Com as PRs que acharam um cache mais velho, seriam 3,2
min, então a S está em cima da linha. A R precisaria cortar 8 min a mais que a S. Só com o Windows, a diferença é de
uns 3 min, então ela também não passa; falta medir o Mac. Os ganhos existem, mas são menores do que exigimos. Adotar uma delas é uma escolha, não uma
aprovação pela regra.

## 8. O espaço de cache

![Espaço de cache por situação](figures/pt-BR/7-cache.png)

As três colunas novas supõem que o FreeBSD e o ARM64 saiam do cache. Eles ocupam 3 GB e quase nunca são aproveitados: compilaram do
zero em 26 de 26 noites e em 13 de 14.

**O momento delicado é a troca.** Ao salvar a cópia nova antes de apagar a velha, o total passa de 10 GB por cerca de 1 min. Foi o que a
simulação testou:

| Até as 19h de 26 de dezembro | S | R |
|---|---:|---:|
| Trocas de cache | 8 | 16 |
| Maior total gravado | 12,6 GB | 11,4 GB |
| Cache útil apagado pelo GitHub | nenhum | **1, o do Mac** |

**A perda da R teve causa conhecida.** Uma cópia velha ficou esquecida e manteve o total acima do limite por mais de 20 min. Corrigimos a
limpeza, que agora também roda depois do Printing. Desde então foram 6 trocas, inclusive a situação que causava o problema, sem nenhuma
perda. Mais três repetições estão rodando para confirmar.

### E o SonarCloud?

Tirar o cache dele libera mais 1,35 GB e deixa a R em 7,0 GB. Não atrasa PRs comuns, mas custa caro em máquina: sem cache, a compilação
dele leva 49 min em vez de 20. No movimento de 26 de dezembro, seriam **até 39 h de máquina a mais por dia, mais que as 25 h que o pacote R
economiza**. Não custa dinheiro, mas pode aumentar a fila das máquinas Linux. **Recomendamos deixar como reserva**, para usar só se a R
voltar a perder cache.

## 9. Qual escolher

| | S | R |
|---|---|---|
| Espera economizada por dia | 13,5 h | **15,1 h** |
| PR com Printing | 30,8 min | **28,8 min** |
| Folga até 10 GB | **2,3 GB** | 1,7 GB |
| Trocas de cache no Windows | **só quando as bibliotecas mudam** | a cada rodada do Printing na `main` |
| Precisa da limpeza corrigida | **não** | sim |
| Perdeu cache útil na simulação | **não** | uma vez, antes da correção |

**Nossa recomendação:**

1. **Fazer primeiro o que vale para as duas:** tirar o FreeBSD e o ARM64 do cache e, em seguida, o CI novo. É daí que vêm 11,6 das 15,1 h.
2. **Usar a R no Windows se as repetições terminarem sem perda de cache.** Ela economiza mais e prepara o terreno para o Mac.
3. **Se houver perda, ficar com a S.** Custa só 1,6 h por dia a menos e é mais simples.

## 10. Até onde confiar

- **S e R são estimativas.** Só uma semana de uso no WordCraft confirma.
- **O "sem perder cache" é o melhor caso.** Uma versão nova do Rust, por exemplo, sempre obriga a compilar tudo uma vez.
- **16% das PRs com Printing mudam as bibliotecas** (`Cargo.lock`). Não testamos esse caso e contamos ganho zero.
- **Quando não havia cache, também contamos ganho zero** para o CI novo, a S e a R.
- **Cada PR real recebeu o ganho de uma PR parecida, sorteada**, porque os dados não dizem quais arquivos cada rodada mudou.
- **Os intervalos** (95%) cobrem o acaso das rodadas, não erros do modelo.
- **Na simulação, o Mac e o SonarCloud são arquivos do mesmo tamanho**, não os testes de verdade.
- **As PRs que falharam ou foram canceladas** ficaram fora.

## 11. O próximo estudo: o Mac

Este estudo deixa o Mac como está. O próximo vai variar o Mac também:

- **Já sabemos** que guardar os nossos crates no Mac ocuparia 1,71 GB em vez de 1,22 GB. Com o Windows, dá 4,21 GB, abaixo do limite de 4,89 GB que
  definimos antes.
- **Falta saber** quanto tempo isso economiza. O experimento depende de máquinas Mac livres no GitHub, que estão em falta.
- **Por que importa:** com a R no Windows, o Mac vira o teste que mais vezes segura a PR.

## Como refazer

```sh
python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
venv/bin/python analysis.py
```

| Arquivo em `data/` | O que tem |
|---|---|
| `pull_request_pushes.csv` | cada push de PR, com o tempo e o cache dos três testes |
| `windows_experiment.csv` | as 135 rodadas do experimento no Windows |
| `replay_runs.csv`, `cache_log.csv` | a simulação e o que entrou e saiu do cache |
| `sonar_26_december.csv` | as rodadas do SonarCloud em 26 de dezembro |

As rodadas estão em repositórios públicos: o [experimento](https://github.com/Area-Basal/wordcraft-ci-lab) e a simulação com
[R](https://github.com/Area-Basal/wordcraft-ci-full-r) e [S](https://github.com/Area-Basal/wordcraft-ci-full-s).
