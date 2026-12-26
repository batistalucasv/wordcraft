# Compilar só o que mudou: um estudo controlado do gate de pull requests do WordCraft

*Relatório técnico, 25 de dezembro de 2026. Tradução de [README.md](README.md), que é a versão de referência. Os dados, os scripts e os gráficos
estão nesta pasta, e o [`analysis.py`](analysis.py) imprime todos os números abaixo. Os textos dentro dos gráficos estão em inglês.*

## Resumo

**Contexto.** Todo pull request do WordCraft executa um job, o gate: `cargo xtask ci` num runner hospedado pelo GitHub, com 4 CPUs. O gate
leva 26,7 minutos (mediana de 2.996 runs de pull request que passaram, de 5 a 25 de dezembro de 2026), e o workflow de CI usou 1.706 horas de runner nesses
21 dias.

**Problema.** Metade do gate é gasta compilando os crates do próprio workspace, todos eles, em todo run, porque o cache guarda só as dependências. Outros 2,6 minutos
vão para um único teste, que roda sozinho enquanto três CPUs ficam ociosas.

**Proposta.** Guardar no cache os crates do workspace já compilados, numa única entrada rolante; rodar o teste longo junto com os outros; e mostrar quanto tempo cada
etapa levou. Todos os testes continuam rodando em todos os pull requests. Nada disso custa dinheiro.

**Método.** Um experimento controlado em runners reais do GitHub: 80 pull requests num fork separado, o CI atual (A) contra a proposta (B), em quatro
cenários, de um crate isolado até o crate da base do workspace, com dez runs por célula.

**Resultados.** O B economizou tempo nos quatro cenários: 53% (intervalo de 95%: 46 a 58) para uma mudança em `validate`, 40% (33 a 47) em `ui-egui`,
26% (17 a 34) em `engine` e 18% (6 a 28) em `geom`, o pior caso. Os 80 runs passaram. Ponderado pelos pull requests reais, e com um cache tão antigo quanto seria em
produção, o modelo indica 4,9 minutos por run (3,4 a 6,4), ou 206 horas de runner (143 a 270) desde 5 de dezembro: 12% do workflow.

**Conclusão.** A proposta funciona, e o risco dela não é velocidade, é espaço. A entrada de cache tem 3,14 GB, contra 1,71 GB, num repositório que já perdeu o cache cinco vezes
em 21 dias, muito provavelmente por causa do limite de 10 GB do GitHub. Ela não deve ser mergeada antes da
correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)), e a entrada sem uso do Windows ARM64 também deveria sair.

## Sumário

1. [Introdução](#1-introdução)
2. [O CI em produção hoje](#2-o-ci-em-produção-hoje)
3. [Diagnóstico](#3-diagnóstico)
4. [Trabalhos relacionados na suíte](#4-trabalhos-relacionados-na-suíte)
5. [Proposta](#5-proposta)
6. [Método](#6-método)
7. [Resultados](#7-resultados)
8. [O laboratório se parece com a produção?](#8-o-laboratório-se-parece-com-a-produção)
9. [Um run numa máquina muito lenta](#9-um-run-numa-máquina-muito-lenta)
10. [Quanto teria sido economizado desde 5 de dezembro](#10-quanto-teria-sido-economizado-desde-5-de-dezembro)
11. [O próximo ano, lado a lado](#11-o-próximo-ano-lado-a-lado)
12. [De quanto em quanto tempo fazer merge na main](#12-de-quanto-em-quanto-tempo-fazer-merge-na-main)
13. [Discussão: os 10 GB](#13-discussão-os-10-gb)
14. [Ameaças à validade](#14-ameaças-à-validade)
15. [Conclusões](#15-conclusões)
16. [Trabalhos futuros](#16-trabalhos-futuros)

Apêndices: [A. Como reproduzir o estudo](#apêndice-a-como-reproduzir-o-estudo), [B. Os 80 runs](#apêndice-b-os-80-runs),
[C. Termos](#apêndice-c-termos)

---

## 1. Introdução

O WordCraft é um processador de texto em Rust, com 19 membros no workspace e cerca de 500.000 linhas. Contribuidores e agentes do mundo todo abrem pull requests a
qualquer hora, e cada push em um deles dispara o gate. O gate define quanto tempo um contribuidor espera e quanto sobra, para os demais, dos runners que a organização
compartilha.

Os runners são gratuitos: o GitHub não cobra pelos runners padrão em repositórios públicos [[1]](#referências). O custo de um gate lento é tempo. Uma pessoa espera
meia hora para descobrir um erro, e os jobs formam fila, porque o plano limita quantos rodam ao mesmo tempo: 20 no Free, 60 no Team e 500 no Enterprise
[[2]](#referências).

Três perguntas guiam este relatório:

- **P1.** Para onde vai o tempo do gate?
- **P2.** Quanto dele dá para economizar sem rodar menos testes e sem gastar dinheiro?
- **P3.** O que isso significa na escala do repositório, e o que poderia desfazer o ganho?

As restrições foram fixadas no início: **nenhum custo e nenhuma perda de proteção**. Runners maiores, cache pago e máquinas próprias não foram considerados.

## 2. O CI em produção hoje

### 2.1 Quais runs foram lidos

O gate mudou de comportamento duas vezes pouco antes do período, então os runs anteriores a essas mudanças medem outro CI:

| Merge (UTC) | Mudança | Efeito |
|---|---|---|
| 3 de dezembro, 23:20 | a etapa wasm também checa os alvos de teste ([#8735](https://github.com/storytold/wordcraft/pull/8735)) | uma etapa mais longa em todo run |
| 4 de dezembro, 16:15 | os runs da `main` esperam a vez, com 30 minutos de intervalo ([craft-common-actions#476](https://github.com/storytold/craft-common-actions/pull/476)) | muda os runs da `main` |

Por isso, o estudo começa em **5 de dezembro de 2026**. As etapas, o perfil de compilação e os inputs do `ci.yml` ficaram iguais até 25 de dezembro, exceto o commit fixado
das fontes. O gate compartilhado recebeu outras atualizações nesse período. Pelos títulos, são correções e opções que o WordCraft não usa, e não testamos cada uma.

Isto é um censo, não uma amostra: todos os 4.320 runs concluídos do workflow `CI` no período, lidos da API do GitHub e dos logs. Os runs que nunca começaram, porque um
mantenedor precisa aprovar o workflow de um contribuidor novo, não são contados. A API do GitHub mostra o gate como uma etapa só, mas cada linha do log tem um horário, e o
`cargo xtask ci` imprime um título antes de cada etapa. Em 45 runs conferidos à parte, a soma das etapas bate com a duração do gate com diferença de até 0,8 segundo.

### 2.2 Quanto tempo leva

| Runs | n | Mediana | Percentil 90 | Horas de runner | Parcela |
|---|---:|---:|---:|---:|---:|
| Pull requests que passaram | 2.996 | 26,7 min | 32,4 min | 1.372 | 80,4% |
| Pull requests que falharam | 422 | 13,4 min | 24,8 min | 88 | 5,1% |
| Pull requests cancelados | 313 | 14,1 min | 26,9 min | 77 | 4,5% |
| `main`, todos os resultados | 380 | | | 169 | 9,9% |
| **Todos** | **4.111** | | | **1.706** | |

Os outros 209 dos 4.320 runs terminaram antes de um job do gate começar, por exemplo quando um commit mais novo tomou a vez na `main`.

![Quatro painéis por dia: duração do job, runs sem cache, espera por um runner e testes por run](figures/01-production-by-day.png)

*Figura 1. O gate, dia a dia. A mediana quase não se move, exceto em 21 de dezembro, quando a maioria dos runs não encontrou cache. Painéis, de cima para baixo: minutos do
job (mediana e início dos 10% mais lentos), % de runs sem cache, minutos de espera por um runner e testes por run.*

Três coisas chamam a atenção:

1. **A mediana é estável enquanto a suíte cresce.** Os testes passaram de cerca de 6.400 para 8.200 por run (+28%) em três semanas.
2. **Os picos têm uma causa só.** Em 12, 21 e 23 de dezembro, os 10% mais lentos saltam para 50 minutos ou mais. São os dias em que runs não encontraram cache.
3. **A espera é recente.** A espera mediana por um runner foi zero até 21 de dezembro, e de 3 a 6 minutos a partir do dia 22.

### 2.3 Quanto custa perder o cache

![Histogramas da duração do job com entrada de cache exata, parcial e ausente](figures/02-production-by-cache.png)

*Figura 2. Duração do job conforme o que a restauração do cache encontrou, em pull requests que passaram: entrada exata, entrada de outro lockfile e nenhum cache.*

| Cache | Runs | Parcela | Mediana | Percentil 90 |
|---|---:|---:|---:|---:|
| Entrada exata | 2.545 | 84,9% | 26,1 min | 31,0 min |
| Entrada de outro lockfile | 374 | 12,5% | 29,7 min | 47,2 min |
| Nenhum | 77 | 2,6% | **53,5 min** | 64,2 min |

Os 2,6% não são pull requests lentos. Eles vêm de seis episódios em que ninguém tinha cache (106 runs, contando a `main` e os runs que falharam):

| Início (UTC) | Duração | Runs sem cache | O que aconteceu |
|---|---:|---:|---|
| 7 de dezembro, 07:04 | 1,1 h | 5 de 5 | a entrada sumiu |
| 12 de dezembro, 06:49 | 5,4 h | 26 de 26 | a entrada sumiu |
| 14 de dezembro, 06:14 | 0,8 h | 6 de 7 | a entrada sumiu |
| 21 de dezembro, 07:50 | 11,0 h | 34 de 34 | a entrada sumiu |
| 23 de dezembro, 18:03 | 3,0 h | 15 de 15 | a entrada sumiu |
| 24 de dezembro, 13:45 | 3,1 h | 20 de 21 | o Rust 1.101 foi lançado e mudou a chave do cache |

Nos cinco primeiros, **a mesma chave funciona antes e depois**, então nenhuma mudança de código ou de toolchain invalidou a entrada: ela desapareceu. A razão provável é o
limite de 10 GB de cache por repositório, além do qual o GitHub expulsa entradas. O GitHub não mostra um registro de expulsões, então isto é uma inferência. Quatro dos cinco começam
entre 02:32 e 07:50 UTC, quando rodam os builds noturnos, um dos quais salva uma entrada de 2 GB.

A recuperação depende de um run da `main` que passe, porque só um run assim salva o cache, e sem cache ele leva cerca de uma hora. Em 24 de dezembro, três runs seguidos da `main`
falharam, e o cache ficou fora por três horas.

## 3. Diagnóstico

### 3.1 Para onde vai o tempo (P1)

Medianas dos 2.545 runs de pull request com entrada de cache exata:

| Etapa | Mediana | O que faz |
|---|---:|---|
| Preparação | 1,4 min | checkouts, pacotes, toolchain, restauração do cache |
| fmt | 0,1 min | |
| clippy | 0,8 min | o workspace inteiro, todos os alvos |
| **Compilar os testes** | **13,5 min** | **22 crates: os 19 membros e três do craft-libs** |
| Rodar os testes | 6,0 min | cerca de 8.000 testes em 4 CPUs |
| **Auditoria da interface** | **2,6 min** | **um teste, sozinho** |
| idioma, doctests, assets, camadas | 0,1 min | |
| wasm | 0,9 min | duas execuções de `cargo check` |

**Compilar é o primeiro custo.** O cache guarda as dependências, e por isso as poupa. Os crates do próprio workspace ficam de fora, e o Cargo compila todos em cada run, não importa o
que o pull request mudou.

**A auditoria é o segundo.** O teste `i18n::audit::untranslated_interface_text` abre todas as abas, painéis, páginas e diálogos e procura textos sem tradução. O gate o deixa fora da
execução principal e o roda depois, sozinho, para que o relatório dele seja impresso. Um teste usa uma CPU, então três ficam ociosas por 2,6 minutos.

### 3.2 Crenças que as medições corrigiram

Uma revisão anterior deste CI precisou estimar, porque tratou o gate como uma etapa opaca. Medir mudou várias prioridades:

| Crença | Medido |
|---|---|
| As etapas dentro do gate não podem ser observadas | Os logs mostram cada uma, com precisão de segundos |
| O clippy num job próprio economiza de 3 a 8 minutos | O clippy leva 0,8 minuto com cache |
| Um linker rápido economiza de 2 a 5 minutos | O Rust já usa o `rust-lld` por padrão no Linux x86-64 |
| A seleção de testes é só uma opção para ligar | Hoje ela falha no WordCraft: cinco leituras de arquivos de outros crates não estão declaradas |
| A espera por um runner não importa | Verdade até 21 de dezembro; de 3 a 6 minutos desde então |

### 3.3 Como são as falhas

A auditoria falha raramente: 2 dos 433 jobs do gate que falharam. As duas falhas estavam certas. Um pull request ([#11397](https://github.com/storytold/wordcraft/pull/11397)) mostrava uma data em inglês numa interface traduzida. O outro ([#8297](https://github.com/storytold/wordcraft/pull/8297)) dava o mesmo
identificador a dois controles, um defeito que não tem relação com tradução e que a auditoria encontrou porque abre tudo.

Os autores esperaram cerca de 47 e 28 minutos, porque a auditoria começa depois de todos os outros testes. Um teste que começa tarde avisa tarde.

## 4. Trabalhos relacionados na suíte

Os apps compartilham um gate, o `craft-common-actions/gate.yml`, então a maior parte do que este relatório propõe já existe como inputs que outros apps usam. O WordCraft define dois dos 58.

| Repositório | Crates do workspace no cache | Job de lint | Shards | Seleção de testes |
|---|---|---|---|---|
| vectorcraft | sim | sim | 5 | sim |
| lightcraft | sim, até 6 GB | sim | 4 | própria |
| photocraft | sim | sim | 4 | própria |
| effectcraft | sim, até 6 GB | sim | 4 ou 6 | própria |
| craft-libs | sim | sim | varia | sim |
| **wordcraft** | **não** | não | não | não |

O histórico deles é uma lista de armadilhas, e ela moldou o desenho:

| Incidente | Lição aplicada aqui |
|---|---|
| O photocraft salvou uma entrada de 7 GB sem poda, que expulsou cerca de 7,7 GB de outras ([craft-common-actions#306](https://github.com/storytold/craft-common-actions/issues/306)) | registrar o que o build usou e podar a entrada para conter só isso |
| O vectorcraft chegou a 12,28 GB com duas entradas rolantes ao mesmo tempo ([craft-common-actions#526](https://github.com/storytold/craft-common-actions/pull/526)) | apagar a entrada substituída assim que a nova é salva |
| O photocraft viu que quase nenhum pull request conseguia reaproveitar os executáveis de teste da interface | deixar esses executáveis fora da entrada |
| O vectorcraft recompilou tudo quando um build nomeou só alguns crates, porque o Cargo resolveu outras features ([vectorcraft#12289](https://github.com/storytold/vectorcraft/pull/12289)) | sempre compilar o workspace inteiro |

Comparar os apps antes e depois dessas mudanças dá resultados mistos, porque os repositórios cresceram e outras mudanças entraram ao mesmo tempo. É por isso que este estudo usa um experimento controlado.

## 5. Proposta

### 5.1 O que muda

| # | Mudança | Onde |
|---|---|---|
| 1 | O cache também guarda os crates do workspace compilados, numa entrada rolante | `ci.yml`: `cache-workspace-crates` |
| 2 | A entrada substituída é apagada na hora | `ci.yml`: `cache-replace`, `actions: write` |
| 3 | Os executáveis do crate da interface e dos três apps ficam fora da entrada | `ci.yml`: `cache-drop-executables` |
| 4 | Os binários de teste não levam informações de depuração | `ci.yml`: `dev-strip` |
| 5 | Toda noite o gate compila tudo do zero | `ci.yml`: `schedule`, `cold-build` |
| 6 | Cada comando do cargo registra as unidades que usou, para a entrada conter só elas | `xtask/src/cache_units.rs` |
| 7 | A auditoria roda com os outros testes e começa primeiro | `.config/nextest.toml`, `xtask` |
| 8 | O `cargo xtask ci` mostra quanto cada etapa levou, também no resumo do job | `xtask` |

### 5.2 Como funciona a entrada rolante

Um run da `main` que passa salva o que compilou. Um pull request restaura a entrada mais nova, o gate dá uma data antiga aos arquivos que não mudaram desde aquele commit, e o Cargo compila
só os crates cujos arquivos mudaram e os que dependem deles.

```text
                          salva                         restaura
 run da main (passa) ─────────▶  uma entrada rolante  ───────────▶  pull request
        │                              ▲                               │
        └── apaga a entrada que ela substituiu                         └── compila os crates alterados
                                                                           e os que dependem deles
 toda noite: um build do zero, que não restaura nada e recomeça a entrada
```

**Segurança.** Um pull request nunca escreve no cache. O build noturno do zero encontra uma quebra que um artefato antigo poderia esconder.

### 5.3 Por que a auditoria começa primeiro

Quatro CPUs rodam os testes. Um teste longo que começa por último deixa as outras ociosas no fim; um que começa primeiro roda ao lado dos curtos. O novo perfil `ci` do nextest dá a maior
prioridade aos dois testes mais longos e continua imprimindo o relatório da auditoria. Com isso, um erro da auditoria também aparece minutos depois da compilação, e não depois de todos os outros testes.

### 5.4 O que não muda, e o que custa

- **Todos os testes rodam em todos os pull requests**, como hoje: 8.191 e a auditoria, mais quatro testes novos do próprio `xtask`.
- **Nenhum código do produto muda.**
- Os backtraces no CI perdem os nomes das funções (mudança 4). Os panics continuam mostrando arquivo e linha, e os builds locais não são afetados. O `printing.yml` já funciona assim.
- A entrada é maior: 3,14 GB contra 1,71 GB. A [seção 13](#13-discussão-os-10-gb) trata disso.

### 5.5 O que foi considerado e ficou de fora

**Rodar só os testes afetados.** O gate da suíte consegue rodar só os testes dos crates que uma mudança alcança. Simulamos isso em 1.498 pull requests recentes; a simulação escolheu os mesmos crates que o seletor real em 24 de 24 merges.

| | Resultado |
|---|---|
| Tempo de teste que ainda roda, média | 79,5% (intervalo de 95%: 78,2 a 80,8) |
| Testes que ainda rodam, mediana | 54% |
| Falhas reais de teste de uma semana que teriam escapado | 0 de 15 (logo, no máximo 18%, com 95% de confiança) |

A economia seria de cerca de 1,3 minuto por run. Ficou de fora porque uma falha que escape só aparece depois do merge, numa `main` que testa vários merges de uma vez. Não foi testada no laboratório.

**Compilar só os crates afetados.** Um comando que nomeia alguns crates faz o Cargo resolver as features só para eles. Na maioria das seleções, o `wordcraft-fonts` ou outros teriam features diferentes das do
build em cache, e o Cargo compilaria de novo esses crates e o que depende deles.

**Mais jobs em paralelo.** Cada job espera por um runner próprio. Com 3 a 6 minutos de espera, uma segunda etapa pode perder o que ganha.

## 6. Método

### 6.1 O laboratório

Um fork público, [`Area-Basal/wordcraft-ci-lab`](https://github.com/Area-Basal/wordcraft-ci-lab), no mesmo commit da `main` (`18b29644b`). Ele usa o mesmo gate compartilhado e o mesmo tipo de runner. Só o workflow `CI` está ativo; não há segredos, e o token só pode ler.

### 6.2 Desenho

| Elemento | Escolha |
|---|---|
| Braços | **A**, o CI atual; **B**, a proposta |
| Fator | o crate que muda: quatro cenários |
| Repetições | 10 por célula, 80 pull requests |
| Mudança | a mesma linha de comentário no fim do `lib.rs` do crate, ou equivalente, o que faz o Cargo compilar o crate de novo |
| Ordem | A e B abertos um depois do outro, em blocos, para que uma hora lenta do GitHub atinja os dois |
| Medida | duração do job do gate, sem a espera pelo runner |
| Cache | cada braço tem o seu, salvo por um run sem cache antes do experimento (48 minutos nos dois braços) |

Os cenários vão do melhor caso ao pior:

| Cenário | Crates recompilados | Pull requests que tocam nele |
|---|---:|---:|
| `validate`: o verificador de `.docx` | 2 | 8% |
| `ui-egui`: a interface | 3 | 44% |
| `engine`: comandos, desfazer, sessões | 7 | 47% |
| `geom`: a base do workspace | 15 | 2% |

Os dois braços têm uma linha a mais, `cache-save-on-dispatch: true`, que permite a uma branch salvar o próprio cache. Nada mais difere dos workflows reais.

### 6.3 Tamanho da amostra

O plano era de três runs por célula. Ele subiu para dez, e o cenário `geom` foi acrescentado, **depois que cinco runs do B e nenhum do A tinham terminado**. O novo tamanho foi registrado naquele momento (19:50 UTC) e não mudou mais. Nenhum run foi repetido ou removido sem menção.

### 6.4 Estatística

- **Efeito:** diferença e razão das médias, com intervalos de 95% por bootstrap percentílico (10.000 reamostragens).
- **Testes:** um teste de permutação bilateral para cada cenário (20.000 permutações), com a correção de Holm para quatro comparações. Os testes de Welch e de Mann-Whitney são apresentados como conferência.
- **Tamanho do efeito:** o delta de Cliff, que é a probabilidade de um run do A ser mais lento que um do B menos a probabilidade inversa, e o g de Hedges.
- **Velocidade da máquina:** as máquinas do GitHub variam. Para cada run, o *fator da máquina* é a mediana, em 1.072 testes de 0,2 segundo ou mais, do tempo do teste dividido pela mediana dele em todos os runs. Uma regressão então separa esse fator dos braços:

$$\log(\text{job}) = \alpha_{\text{cenário}} + \beta_{\text{cenário}} \cdot [\text{braço} = B] + \gamma \cdot \log(\text{fator da máquina}) + \varepsilon$$

- **Equivalência** entre laboratório e produção: dois testes unilaterais com margem de 3 minutos, que escolhemos como a menor diferença relevante.

## 7. Resultados

### 7.1 O gate é mais rápido nos quatro cenários (P2)

![Cada run como um ponto, com médias e intervalos, para A e B em quatro cenários](figures/03-lab-runs.png)

*Figura 3. Todos os runs, menos o da máquina lenta da [seção 9](#9-um-run-numa-máquina-muito-lenta). Laranja: A, o CI atual. Azul: B, a proposta.*

| Mudança em | A, média (DP) | B, média (DP) | Economia, minutos (95%) | Economia, % (95%) | p (Holm) | Delta de Cliff | g de Hedges |
|---|---:|---:|---:|---:|---:|---:|---:|
| `validate` | 28,5 (5,2) | **13,5** (1,8) | 15,0 (11,8 a 18,3) | **53%** (46 a 58) | 0,0004 | 1,00 | 3,7 |
| `ui-egui` | 24,7 (3,3) | **14,9** (2,2) | 9,9 (7,6 a 12,3) | **40%** (33 a 47) | 0,0004 | 1,00 | 3,4 |
| `engine` | 24,7 (3,4) | **18,4** (2,6) | 6,4 (3,8 a 8,9) | **26%** (17 a 34) | 0,0006 | 0,84 | 2,0 |
| `geom` | 25,5 (4,4) | **21,0** (2,7) | 4,5 (1,4 a 7,7) | **18%** (6 a 28) | 0,0135 | 0,60 | 1,2 |

Um delta de Cliff de 1,00 significa que o run mais lento do B foi mais rápido que o mais rápido do A. A economia diminui conforme a mudança alcança mais crates, como o desenho prevê, e continua positiva quando 15 dos 19 precisam ser compilados.

Todos os runs passaram. O A rodou 8.191 testes e a auditoria; o B rodou 8.196: os mesmos, e os quatro testes novos do `xtask`.

### 7.2 Com máquinas de mesma velocidade, o quadro fica mais nítido

![Economia em porcentagem, como medida e pela regressão](figures/04-effect.png)

*Figura 4. A regressão (verde) concorda com as médias medidas (azul), com intervalos de cerca de um terço da largura.*

| Mudança em | Economia com máquinas iguais (95%) |
|---|---:|
| `validate` | 49,7% (47,6 a 51,7) |
| `ui-egui` | 39,9% (37,5 a 42,3) |
| `engine` | 28,7% (25,7 a 31,5) |
| `geom` | 15,9% (12,3 a 19,3) |

O modelo explica 97,8% da variância, com resíduo de 4,6%. **A máquina explica 90% da variância que o cenário e o braço deixam.** Dois runs do mesmo commit diferem principalmente porque o GitHub lhes deu máquinas diferentes. Os braços foram atendidos
por igual: o fator médio da máquina é 1,03 no A e 1,02 no B.

### 7.3 Onde o tempo foi economizado

![Barras empilhadas com os minutos médios de cada etapa](figures/05-steps.png)

*Figura 5. A compilação encolhe conforme o alcance da mudança; a auditoria não tem mais um turno só dela. Cores: preparação (azul), fmt, clippy, wasm e outras (laranja), compilar os testes (verde), rodar os testes (amarelo) e auditoria sozinha (rosa).*

| Minutos, média | A, todos | B `validate` | B `ui-egui` | B `engine` | B `geom` |
|---|---:|---:|---:|---:|---:|
| Preparação | 1,6 | 1,9 | 1,8 | 1,8 | 2,1 |
| clippy e wasm | 1,5 | 0,2 | 0,4 | 1,0 | 1,4 |
| **Compilar os testes** | **13,5** | **3,7** | **5,3** | **7,5** | **9,9** |
| Rodar os testes | 6,2 | 7,3 | 6,9 | 7,5 | 7,1 |
| Auditoria, sozinha | 2,5 | 0 | 0 | 0 | 0 |
| Crates compilados para os testes | 22 | 5 | 4 | 7 | 15 |

- **O cache** é o que mais economiza: de 3,6 a 9,8 minutos de compilação.
- **A auditoria** economiza 1,5 minuto (0,8 a 2,2) em todos os cenários, com ou sem cache. O teste em si demora mais ao lado dos outros (mediana de 4,1 minutos contra 2,4), mas não se soma mais ao final.
- **A entrada maior** custa de 0,2 a 0,5 minuto de preparação.

O `validate` compila cinco crates, e não dois, porque os quatro pacotes da mudança 3 religam os testes em todo run. A maior parte dos 3,7 minutos dele é provavelmente o executável de testes da interface, que essa mudança nem afeta. É o preço de uma entrada menor.

## 8. O laboratório se parece com a produção?

| | n | Média | Mediana |
|---|---:|---:|---:|
| Laboratório, A | 39 | 25,9 min | 25,2 min |
| Produção com entrada exata, 5 a 25 de dezembro | 2.545 | 26,0 min | 26,1 min |
| Produção com entrada exata, 22 a 25 de dezembro | 338 | 27,9 min | 27,3 min |

Contra o período inteiro, o laboratório é **equivalente dentro de 3 minutos** (diferença de -0,1, intervalo de 90% de -1,3 a 1,0). Contra os últimos quatro dias, quando a suíte tinha o tamanho que tem no laboratório, o laboratório é **2,0 minutos mais rápido** (intervalo de 90%: 0,8 a 3,2), e a equivalência não fica demonstrada.

A ordem e as proporções das etapas coincidem, como mostra a Figura 5. A comparação entre A e B não é afetada, porque os dois rodaram no laboratório. Mas os minutos medidos no laboratório podem estar cerca de 7% baixos para a produção, então nos apoiamos nas diferenças, e não nos tempos absolutos do laboratório.

## 9. Um run numa máquina muito lenta

Um dos 80 runs, do A em `geom`, levou **144,6 minutos**. O segundo mais longo levou 38. Ele passou, 5,4 minutos antes do limite de 150, em que o GitHub o teria cancelado.

A princípio parecia um teste travado. Não era. Comparamos 15 testes que o log ao vivo mostrava com as medianas deles nos outros runs, e todos estavam mais lentos por um fator parecido, de 5,3 a 8,6. O log completo confirma: **o fator da máquina é 5,9, e todas as etapas foram mais lentas.**

![Esquerda: distribuição da velocidade dos runners em produção. Direita: quanto mais lenta foi cada etapa na máquina lenta](figures/06-hosts.png)

*Figura 6. Esquerda: a produção tem pelo menos três grupos de máquinas (mais à direita é mais lento). Direita: a máquina lenta, etapa por etapa, em vezes o normal.*

| Etapa | Máquina lenta | Normal (mediana) | Vezes |
|---|---:|---:|---:|
| Preparação | 5,3 min | 1,4 min | 3,9 |
| Compilar os testes | 79,9 min | 12,8 min | 6,3 |
| Rodar os testes | 35,3 min | 6,3 min | 5,6 |
| Auditoria, sozinha | 13,9 min | 2,5 min | 5,6 |
| **Job** | **144,6 min** | **25,2 min** | **5,7** |

**O que sabemos.** A preparação já estava lenta antes de qualquer código do WordCraft rodar. Os 8.191 testes passaram, entre eles os que exigem tempo linear. O GitHub não informa o que havia de errado com a máquina.

**Quão raro é?** Nenhum dos 4.111 jobs em produção passou de 72 minutos, e nenhum dos que passaram rodou com metade da velocidade usual. Com 95% de confiança, menos de 0,07% dos jobs de produção encontram uma máquina assim. Um caso em 80 no laboratório é compatível com qualquer valor entre 0,03% e 6,8%, então o laboratório sozinho diz pouco.

**Por que importa.**

1. **Um pull request correto pode ficar vermelho.** Nada teria falhado, e o job teria sido cancelado.
2. **A margem encolhe.** A suíte cresceu 28% em três semanas. Com alguns minutos a mais de trabalho, este run não teria passado.
3. **Etapas em série pioram tudo.** A auditoria sozinha levou 14 minutos aqui, com três CPUs ociosas.
4. **As diferenças comuns também são grandes.** Em produção, as 5% de máquinas mais lentas levam 1,9 vez o tempo das 5% mais rápidas. Parte da diferença entre dois pull requests é sorte.

Os grupos da Figura 6 sugerem várias gerações de processadores por trás do mesmo tipo de runner. Não verificamos isso; os logs não informam o processador.

**Tratamento neste estudo.** O run mede a máquina, e não o CI, então fica fora da comparação. Deixá-lo de fora é a escolha conservadora, porque ele pertence ao A. Com ele, a média do A em `geom` seria de 37,4 minutos; as medianas, que um run sozinho quase não move, são 25,0 e 21,0 (Mann-Whitney, p = 0,017).

### 9.1 Uma proposta: um valor de corte para máquinas lentas

O GitHub não sinaliza uma máquina assim, mas o gate poderia, e cedo. Um bom sinal aparece logo, faz sempre o mesmo trabalho e não depende do cache nem da rede. **A etapa `fmt` atende aos três**: é a primeira etapa, usa só a CPU e verifica os mesmos fontes em qualquer máquina. Em produção, o tempo dela acompanha de perto a velocidade dos testes (Spearman de 0,79, em 3.365 jobs).

![Histograma da etapa fmt em produção, com o corte em 21 segundos e a máquina lenta em 34](figures/12-slow-host-cutoff.png)

*Figura 7. Segundos da etapa `fmt` em 3.797 jobs de produção. Não há nada entre 14 e 34 segundos. Linha tracejada: o corte. Ponto laranja: a máquina lenta.*

| Corte | Segundos | Jobs normais sinalizados, de 3.797 | Encontra a máquina lenta |
|---|---:|---:|---|
| 1,5 vez a mediana | 10 | 4 | sim |
| 2 vezes | 14 | 0 | sim, mas o job normal mais longo está em 14 |
| **3 vezes** | **21** | **0** | **sim** |
| 4 vezes | 28 | 0 | sim, com pouca folga |
| 5 vezes | 35 | 0 | **não** |

**Propomos 3 vezes a mediana, hoje 21 segundos.** O valor deixa folga dos dois lados: fica 1,5 vez acima do job normal mais longo e 1,6 vez abaixo da máquina lenta. Sem nenhum alarme falso em 3.797 jobs, a taxa de alarmes falsos é de no máximo 0,08%, com 95% de confiança. Uma máquina 3 vezes mais lenta que o normal ainda precisaria de cerca de 80 minutos, bem dentro do limite de 150, então o aviso chega antes do perigo.

A preparação, a única etapa anterior, não serve como sinal: ela depende da rede, e jobs normais já levaram até 532 segundos, mais que os 319 da máquina lenta.

**O que fazer ao atingir o corte**, em dois estágios:

1. **Só avisar.** O job continua e mostra "este runner está cerca de 5 vezes mais lento que o normal" como aviso e no resumo. Nada pode ficar vermelho por engano, e os avisos mostram quão comuns são essas máquinas.
2. **Parar cedo, depois que os avisos se mostrarem corretos.** O job termina com "runner lento, rode de novo". No nosso caso, o autor saberia após 6 minutos, e um run normal terminaria após cerca de 32, e não 145.

**Limites.** Conhecemos uma única máquina lenta, então não sabemos dizer quantas outras o corte encontraria. Ele não percebe uma máquina que fica lenta mais tarde, nem uma com disco ou rede lentos. O tempo do `fmt` também cresce com o código, então a mediana precisa ser medida de novo de tempos em tempos, por exemplo com a última semana de runs da `main`. Isto é uma proposta: não faz parte da mudança estudada aqui.

## 10. Quanto teria sido economizado desde 5 de dezembro

A pergunta: **se a proposta estivesse em vigor em 5 de dezembro, quantas horas de runner ela teria economizado?** A resposta é um modelo, não uma medição. Ele aplica as diferenças do laboratório aos runs reais.

### 10.1 O modelo

1. **Quais pull requests?** 1.498 recentes, cada um associado ao cenário de alcance mais próximo.
2. **Quão antigo é o cache?** No laboratório, a entrada veio do próprio commit em que os pull requests se baseavam. Em produção, um pull request restaura a entrada do último run da `main` que passou, e enquanto isso outros foram mergeados. Pelos horários reais, faltam à entrada 2,4 pull requests mergeados na mediana (média de 2,7, percentil 90 de 7,2). O modelo soma a cada pull request o alcance dessa quantidade de outros, sorteados ao acaso.
3. **Quais runs?** Só os 2.545 runs de pull request que passaram com entrada exata. Todos os outros contam como **economia zero**: runs que falharam ou foram cancelados, runs da `main` e pull requests que mudam o `Cargo.lock`, ou cujos merges ausentes o mudam.
4. **Incerteza:** 1.500 sorteios, que reamostram os runs do laboratório e os pull requests.

| Parcela dos pull requests | Entrada fresca | Entrada envelhecida |
|---|---:|---:|
| Como `validate` | 11% | 5% |
| Como `ui-egui` | 20% | 10% |
| Como `engine` | 30% | 19% |
| Como `geom` | 31% | 42% |
| Lockfile mudou: sem economia | 8% | 24% |

A idade importa: a parcela que não economiza nada triplica. **A entrada envelhecida é a nossa estimativa principal, e a fresca, um limite superior.**

### 10.2 O resultado

![Horas de runner acumuladas que teriam sido economizadas desde 5 de dezembro, com intervalos](figures/07-savings-since-5-december.png)

*Figura 8. Horas de runner que a proposta teria economizado. Azul: entrada envelhecida (estimativa principal). Verde: entrada fresca (limite superior).*

| | Entrada envelhecida | Entrada fresca (limite superior) |
|---|---:|---:|
| Economia por run | **4,9 min** (3,4 a 6,4), 19% | 6,9 min (5,4 a 8,3), 26% |
| Horas de runner desde 5 de dezembro | **206** (143 a 270) | 291 (231 a 352) |
| Parcela das 1.706 horas usadas | **12%** | 17% |
| Por dia | 9,9 h | 14,0 h |

**Em dinheiro?** Ninguém paga por esses runners, então a proposta não economiza dinheiro. Só para dar a escala: pelo preço do runner pago do GitHub com 4 CPUs, 0,012 dólar por minuto [[3]](#referências), o workflow usa o equivalente a 59 dólares por dia, e a economia vale cerca de 7.

**Em espera?** As horas liberadas voltam para um conjunto em que os jobs hoje esperam de 3 a 6 minutos. Não sabemos dizer quanto a espera diminuiria, porque não conhecemos o plano da organização nem a carga dos outros repositórios.

## 11. O próximo ano, lado a lado

![Horas de runner acumuladas de A e B ao longo de um ano, em três casos](figures/10-projection.png)

*Figura 9. Milhares de horas de runner do workflow de CI: volume estável, crescendo 10% ao mês e caindo 10% ao mês. O volume de pull requests varia muito, por isso os três casos.*

| Caso | Dias | A: CI atual | B: a proposta | Economia (95%) |
|---|---:|---:|---:|---:|
| Volume estável | 30 | 2.461 h | 2.163 h | **297 h** (206 a 389) |
| | 90 | 7.382 h | 6.490 h | **892 h** (619 a 1.167) |
| | 365 | 29.938 h | 26.322 h | **3.616 h** (2.509 a 4.734) |
| Cresce 10% ao mês | 30 | 2.582 h | 2.270 h | 312 h (216 a 408) |
| | 90 | 8.545 h | 7.513 h | 1.032 h (716 a 1.351) |
| | 365 | 56.506 h | 49.681 h | 6.824 h (4.735 a 8.935) |
| Cai 10% ao mês | 30 | 2.335 h | 2.053 h | 282 h (196 a 369) |
| | 90 | 6.329 h | 5.565 h | 764 h (530 a 1.001) |
| | 365 | 16.873 h | 14.835 h | 2.038 h (1.414 a 2.668) |

Os intervalos contêm a incerteza do experimento, **não a do futuro**. A projeção supõe que a mistura de pull requests, o tamanho da suíte e a parcela de caches perdidos fiquem como estão. A suíte está crescendo, o que acrescenta o mesmo tempo de teste aos dois braços, então a economia em porcentagem cairia aos poucos. Leia a linha de 30 dias como uma estimativa e a de 365 dias como uma ilustração.

## 12. De quanto em quanto tempo fazer merge na main

Uma pergunta paralela surgiu durante o estudo: se os pull requests entrassem na `main` em lotes, a cada *H* horas, quanto CI isso economizaria? Simulamos sobre os pushes reais na `main`.

**O teto é baixo.** Os runs da `main` são 9,9% do workflow. O resto são pull requests, em que os lotes não mexem.

![Esquerda: tempo de CI economizado contra a espera acrescentada. Direita: pull requests num lote](figures/09-merge-interval.png)

*Figura 10. A economia se estabiliza cedo; a espera e o tamanho do lote continuam crescendo. Esquerda: % do CI economizado contra a espera média, em horas. Direita: pull requests por lote, mediana e 10% maiores.*

| Merge a cada | Runs da `main` por dia | Economia por dia | De todo o CI | Espera média acrescentada | Pull requests num lote, mediana (percentil 90) |
|---:|---:|---:|---:|---:|---:|
| hoje | 18,3 | | | | |
| 1 h | 12,2 | 2,7 h | 3,3% | 0,5 h | 5 (10) |
| **2 h** | **7,7** | **4,7 h** | **5,7%** | **1,0 h** | **7 (17)** |
| 3 h | 5,9 | 5,5 h | 6,7% | 1,5 h | 7 (23) |
| 4 h | 4,9 | 6,0 h | 7,3% | 2,1 h | 10 (29) |
| 6 h | 3,4 | 6,6 h | 8,1% | 3,0 h | 12 (38) |
| 8 h | 2,7 | 6,9 h | 8,5% | 4,2 h | 18 (47) |
| 12 h | 1,9 | 7,3 h | 8,9% | 6,2 h | 28 (72) |
| 24 h | 1,0 | 7,7 h | 9,4% | 12,1 h | 53 (129) |

**Existe um intervalo ideal?** Nossa hipótese de trabalho era de duas horas. Os dados só a sustentam para uma equipe que valoriza esperar pouco:

| Peso economia : espera | Melhor intervalo |
|---|---:|
| 10 : 90 | 1 h |
| 20 : 80 a 30 : 70 | **2 h** |
| 40 : 60 | 3 h |
| 50 : 50 | 5 h |
| 60 : 40 | 6 h |

O ponto da curva mais distante da reta entre as pontas dela fica em 6 horas. Nenhuma das duas regras considera o tamanho do lote. Quando a `main` quebra, todo pull request do lote é suspeito: cerca de 7 com duas horas, 12 com seis e 53 com um dia.

Portanto, **de duas a três horas é uma escolha sensata, não um ótimo provado.** Ela captura de 60% a 70% do que os lotes podem economizar, por mais ou menos uma hora de espera. Além de seis horas, não há quase nada a ganhar.

**Dois cuidados:**

- **Os lotes trabalham contra a proposta.** Só um run da `main` renova a entrada rolante. Menos runs significam uma entrada mais velha e mais compilação em cada pull request. Não medimos quanto.
- **Espaçar os runs, em vez dos merges, não sai de graça.** O `main-ci-interval-minutes` do gate mantém os runs da `main` afastados, mas a espera acontece num job que ocupa um runner. Com um intervalo longo, esse job poderia segurar um runner por mais tempo do que os runs evitados teriam usado.

## 13. Discussão: os 10 GB

### 13.1 A proposta torna mais escasso o recurso mais escasso (P3)

O GitHub inclui 10 GB de cache por repositório [[4]](#referências). O WordCraft já está no limite.

![Barras empilhadas das entradas de cache em seis situações, contra o limite de 10 GB](figures/11-cache-budget.png)

*Figura 11. As entradas de cache do repositório, na mesma ordem da tabela abaixo. "Printing gates" são as entradas de macOS e Windows do workflow Printing.*

| Situação | Entradas |
|---|---:|
| 25 de dezembro, como listado (a entrada do Windows tinha se perdido) | 8,7 GB |
| Com a entrada do Windows de volta | **10,8 GB** |
| Com a correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)), que elimina as entradas de lint do Printing | 8,5 GB |
| A proposta **sem** essa correção ([#12050](https://github.com/storytold/wordcraft/pull/12050)) | **12,2 GB** |
| A proposta com essa correção ([#12050](https://github.com/storytold/wordcraft/pull/12050)) | 9,9 GB |
| ... e sem a entrada do build noturno do Windows ARM64 | **7,9 GB** |

Sozinha, a proposta não cabe. Com a correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)), cabe por 0,1 GB, o que não é margem nenhuma. O build noturno do ARM64 salva 2,0 GB toda noite e não encontrou cache em nenhuma das últimas oito noites, então a entrada dele hoje não serve a ninguém.

Há também um pico breve: cada run da `main` salva a entrada nova antes de apagar a antiga, o que ocupa outros 3,1 GB por um momento. Mesmo na melhor linha, isso dá 11,0 GB. O GitHub expulsa primeiro as entradas que estão há mais tempo sem uso, que seriam as dos builds noturnos, e não as dos pull requests. Isso é uma expectativa, não uma medição.

> **Nota de 26 de dezembro.** A tabela mostra o dia 25. Desde então, a correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)) foi mergeada e a entrada do Windows voltou, as duas coisas como esperado. Às 03:39 UTC, o build noturno do FreeBSD salvou uma entrada de 1,0 GB, que não estava na lista do dia anterior. As entradas agora somam 9,5 GB, e a proposta precisaria de **10,9 GB**: ela não cabe mais antes de a entrada do ARM64 sair, e cabe, com 8,9 GB, depois. Sem a entrada do FreeBSD também, seriam 7,9 GB, a última linha da tabela. Nenhuma das duas ajuda alguém hoje: nos últimos runs com log, o build do ARM64 não encontrou cache em 13 de 14, e os do FreeBSD, em 26 de 26.

### 13.2 Quanta perda de cache ela suporta

Um run sem cache leva 27,4 minutos a mais. Mais runs assim consumiriam a economia:

![Minutos economizados por run contra o aumento de runs sem cache](figures/08-break-even.png)

*Figura 12. O ponto de equilíbrio: minutos economizados por run conforme aumentam, em pontos percentuais, os runs sem cache. Azul: entrada envelhecida. Verde: entrada fresca.*

Hoje, 2,6% dos runs não têm cache. A economia acaba quando essa parcela sobe **15 pontos percentuais**. A margem é larga, cerca de seis vezes a taxa atual, mas só em 21 de dezembro foram 56%. Depois da mudança, este é o número a acompanhar.

### 13.3 Em que ordem

1. Fazer o merge da correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)).
2. Parar de salvar a entrada do build noturno do ARM64 (no craft-common-actions), ou torná-la útil.
3. Fazer o merge desta proposta.
4. Acompanhar por uma semana a parcela de runs sem cache. Acima de 10%, reverter: é um commit só.

### 13.4 Para quem contribui

- Uma mudança na interface: 15 minutos em vez de 25.
- Um erro na auditoria: esperamos cerca de 10 a 17 minutos, em vez de 28 a 47. O laboratório não teve pull requests com falha, então isto é uma estimativa.
- **Cerca de metade dos pull requests também dispara o Printing**, no Windows e no macOS, cuja última parte termina após 44 minutos, na mediana. Para esses, o "tudo verde" não chega antes.

## 14. Ameaças à validade

**Interna**

- *O tamanho da amostra foi escolhido depois de uma primeira olhada*, em cinco runs do B. Ele foi fixado antes de qualquer run do A terminar. O p corrigido de `geom` (0,0135) é o único para o qual isso poderia importar.
- *O B é um pacote.* O cache, os binários sem depuração e a auditoria foram testados juntos. A parte da auditoria pode ser lida nas etapas; a do cache e a dos binários não podem ser separadas.
- *Um run ficou de fora.* A seção 9 dá os motivos e os números com ele.
- *O fator da máquina vem dos mesmos runs que ele ajusta.* Ele usa testes que os dois braços rodaram, mas o B roda a auditoria ao lado deles, o que pode fazer os testes dele parecerem um pouco mais lentos.

**Externa**

- *O cache do laboratório está no melhor estado possível*: a entrada corresponde ao commit de base. As seções 10 e 11 usam um modelo da idade dele, e o próprio modelo não foi testado.
- *Um comentário não é uma funcionalidade.* A mudança faz o Cargo compilar os mesmos crates, mas pull requests reais mudam vários arquivos e mais de um crate.
- *Um dia só.* Todos os runs do laboratório são de 25 de dezembro, um feriado.
- *O laboratório foi 2 minutos mais rápido* que a produção dos mesmos dias (seção 8).

**De construto**

- *A duração do job não é o tempo de espera.* Ela não inclui a fila nem os outros workflows.
- *Horas de runner não são dinheiro*, e uma hora liberada só ajuda quando alguém esperava por ela.

**De conclusão**

- *As expulsões são inferidas* a partir de chaves, horários e tamanhos.
- *Dez runs por célula* mostram bem os efeitos grandes. O intervalo de `geom` é largo: de 6% a 28%, ou de 12% a 19% com máquinas de mesma velocidade.

## 15. Conclusões

- **P1.** Metade do gate compila crates que não mudaram. Um teste que roda sozinho leva um décimo.
- **P2.** Guardar os crates compilados e rodar aquele teste ao lado dos outros economiza de 18% a 53% do gate no laboratório, com todos os testes ainda rodando e sem custo. Ajuda até quando quase tudo precisa ser compilado.
- **P3.** Na escala do repositório, o modelo indica 4,9 minutos por run, 12% das horas de runner do workflow, ou cerca de 300 horas por mês. A ameaça é o limite de 10 GB de cache, que já tirou o cache do ar cinco vezes em 21 dias.

O gate pode ser mais rápido sem testar menos. Mas o cache agora faz parte da infraestrutura do produto, e precisa de um orçamento tanto quanto de uma chave.

## 16. Trabalhos futuros

**A direção principal é o workflow Printing.** Cerca de metade dos pull requests o dispara, e para eles é ele, e não o gate, que define a duração da espera. Este estudo indica por onde começar:

1. **A segunda compilação no Windows.** O Printing compila o engine de novo, por 5 a 13,5 minutos, para rodar 17 testes que levam menos de um segundo.
2. **O cache dele.** A entrada do Windows foi expulsa, o que levou a runs de 90 minutos cancelados no limite. Um pull request aberto trata disso ([#12050](https://github.com/storytold/wordcraft/pull/12050)).
3. **A mesma entrada rolante.** Ele também compila os crates do workspace em todo run. O orçamento da seção 13 não tem espaço para mais duas entradas grandes, então isso precisa de um desenho próprio.
4. **O macOS.** É o runner com menos jobs em paralelo: 5 nos planos Free e Team do GitHub [[2]](#referências).

**Para o próprio gate:**

- **Dividir a auditoria da interface**, por exemplo por aba, para que use todas as CPUs. É o teste mais longo da suíte.
- **Fixar a versão do Rust** e atualizá-la por pull request. Isso teria evitado o episódio de 24 de dezembro.
- **Salvar o cache mesmo quando um teste falha na `main`**, com o `warm-command` do gate, para que uma `main` vermelha não deixe todos sem cache.
- **Sinalizar máquinas lentas** com o corte da [seção 9.1](#91-uma-proposta-um-valor-de-corte-para-máquinas-lentas), primeiro como aviso.
- **Medir o intervalo entre merges** junto com a entrada rolante.
- **A seleção de testes**, se os mantenedores aceitarem a troca.

## Referências

1. GitHub Docs, [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners): "Use of the standard GitHub-hosted runners is free and unlimited on public repositories." (O uso dos runners padrão é gratuito e ilimitado em repositórios públicos.) Lido em 25 de dezembro de 2026, assim como as páginas abaixo.
2. GitHub Docs, [Actions limits](https://docs.github.com/en/actions/reference/limits).
3. GitHub Docs, [Actions runner pricing](https://docs.github.com/en/billing/reference/actions-runner-pricing).
4. GitHub Docs, [GitHub Actions billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions).
5. O gate compartilhado: [storytold/craft-common-actions](https://github.com/storytold/craft-common-actions), `gate.yml` e o README dele.

---

## Apêndice A. Como reproduzir o estudo

| Arquivo | Conteúdo |
|---|---|
| [`data/production_runs.csv`](data/production_runs.csv) | 4.320 runs do workflow de CI, de 5 a 25 de dezembro: resultado, espera, duração, cache e segundos de cada etapa |
| [`data/lab_runs.csv`](data/lab_runs.csv) | os 80 runs do laboratório, identificados pelo ID do run, com o fator da máquina |
| [`data/pull_requests.csv`](data/pull_requests.csv) | 1.498 pull requests: os crates que cada um muda e alcança |
| [`analysis.py`](analysis.py) | todos os números e gráficos |
| [`collect.py`](collect.py) | lê esse tipo de dado do GitHub de novo, enquanto os logs existirem (90 dias) |

```sh
python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
venv/bin/python analysis.py
```

Leva menos de um minuto. A semente é fixa. O estudo usou Python 3.14, NumPy 2.5.5, SciPy 1.18.1 e Matplotlib 3.11.2.

Para repetir o experimento: faça um fork do repositório, deixe só o workflow `CI` ativo, envie uma branch com o `ci.yml` atual e outra com a proposta, cada uma com `cache-save-on-dispatch: true`, rode o `CI` manualmente uma vez em cada uma e abra a mesma mudança contra as duas.

Alguns números vêm de trabalho fora destes arquivos: os seis episódios de cache (chaves lidas dos logs), os tamanhos das entradas (a lista de cache do GitHub em 25 de dezembro, e a correção do cache do Printing ([#12050](https://github.com/storytold/wordcraft/pull/12050)) para a entrada do Windows), a simulação e o teste retroativo da seleção de testes, e os tempos do Printing (12 runs).

## Apêndice B. Os 80 runs

Minutos do job do gate. O link abre o run no laboratório.

| Cenário | Braço | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | Média |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `validate` | A | [38,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836505433) | [29,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836547970) | [27,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836587115) | [32,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839211684) | [25,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839264663) | [23,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839326876) | [31,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839384837) | [30,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839441829) | [25,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839500989) | [20,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839558017) | **28,5** |
| `validate` | B | [11,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836513101) | [11,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836553330) | [14,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836594774) | [11,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839217626) | [12,5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839273052) | [12,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839332446) | [15,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839391848) | [15,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839448887) | [13,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839508489) | [15,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839566457) | **13,5** |
| `ui-egui` | A | [27,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836473020) | [31,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836519719) | [22,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836560660) | [22,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839180937) | [23,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839237928) | [26,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839296309) | [20,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839353666) | [23,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839413275) | [23,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839470340) | [26,5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839530712) | **24,7** |
| `ui-egui` | B | [17,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836482011) | [13,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836527185) | [13,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836566489) | [17,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839189385) | [12,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839245591) | [13,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839303721) | [13,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839363289) | [12,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839420004) | [18,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839477469) | [14,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839538315) | **14,9** |
| `engine` | A | [23,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836488995) | [25,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836532774) | [25,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836572797) | [21,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839196262) | [21,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839252003) | [27,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839310212) | [25,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839370571) | [22,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839427391) | [22,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839486222) | [32,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839545149) | **24,7** |
| `engine` | B | [18,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836497342) | [22,0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836539350) | [18,5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836579884) | [16,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839203884) | [15,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839258933) | [18,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839318770) | [23,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839377894) | [18,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839434573) | [16,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839491541) | [16,5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839552558) | **18,4** |
| `geom` | A | [31,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839137866) | [144,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839154041)\* | [26,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839166894) | [32,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839224752) | [22,7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839281224) | [20,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839339544) | [28,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839397363) | [22,5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839456647) | [21,1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839513252) | [23,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839573877) | **25,5** |
| `geom` | B | [26,9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839146083) | [21,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839159695) | [17,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839174277) | [20,8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839232669) | [21,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839288977) | [19,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839347323) | [23,6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839405993) | [21,3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839463759) | [19,4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839522888) | [18,2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839578278) | **21,0** |

\* A máquina lenta da seção 9, fora das médias.

## Apêndice C. Termos

| Termo | Significado |
|---|---|
| Gate | o job de CI que decide se um pull request passa; ele roda `cargo xtask ci` |
| Run | uma execução de um workflow |
| Runner | a máquina do GitHub que executa um job |
| Crate | uma unidade de compilação do Rust; o WordCraft é dividido em 19 |
| Entrada rolante | uma entrada de cache que cada run da `main` substitui por uma nova |
| Entrada exata, parcial | a chave do cache coincide por inteiro, ou só o começo dela (outro `Cargo.lock`) |
| Expulsão | o GitHub apaga entradas de cache de um repositório que passa do limite |
| Alcance | os crates que precisam ser compilados de novo depois de uma mudança: o alterado e os que dependem dele |
| Fator da máquina | quão lenta era a máquina de um run: 1 é o típico, 2 leva o dobro do tempo |
| Intervalo de 95% | a faixa de valores compatíveis com os dados; um método que produz faixas assim contém o valor verdadeiro em 95 de cada 100 vezes |
| Valor p | com que frequência só o acaso daria uma diferença pelo menos deste tamanho |
