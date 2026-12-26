# Compiling only what changed: a controlled study of WordCraft's pull request gate

*Technical report, 25 December 2026. [Versão em português](README.pt-BR.md). Data, scripts and figures are in this folder; [`analysis.py`](analysis.py) prints every
number below.*

## Abstract

**Background.** Every pull request to WordCraft runs one job, the gate: `cargo xtask ci` on a GitHub-hosted runner with 4 CPUs. The
gate takes 26.7 minutes (median of 2,996 pull request runs that passed, 5 to 25 December 2026), and the CI workflow used 1,706 runner hours in
those 21 days.

**Problem.** Half of the gate is spent on compiling the workspace's own crates, all of them, in every run, because the cache keeps only
the dependencies. A further 2.6 minutes go to one test that runs alone while three CPUs are idle.

**Proposal.** Keep the compiled workspace crates in the cache as one rolling entry, run the long test beside the others, and print what
each step took. Every test still runs on every pull request. Nothing costs money.

**Method.** A controlled experiment on real GitHub runners: 80 pull requests in a separate fork, today's CI (A) against the proposal (B),
in four scenarios from an isolated crate to the crate at the bottom of the workspace, ten runs a cell.

**Results.** B saved time in all four scenarios: 53% (95% interval 46 to 58) for a change in `validate`, 40% (33 to 47) in `ui-egui`,
26% (17 to 34) in `engine` and 18% (6 to 28) in `geom`, the worst case. All 80 runs passed. Weighted by real pull requests, and with a cache that
is as old as it would be in production, the model gives 4.9 minutes a run (3.4 to 6.4), or 206 runner hours (143 to 270) since 5 December: 12% of
the workflow.

**Conclusion.** The proposal works, and its risk is not speed but space. Its cache entry is 3.14 GB against 1.71 GB, in a repository
that already lost its cache five times in 21 days, most likely to GitHub's 10 GB limit. It should not be merged before
the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)), and the unused Windows ARM64 entry should go as well.

## Contents

1. [Introduction](#1-introduction)
2. [The CI in production today](#2-the-ci-in-production-today)
3. [Diagnosis](#3-diagnosis)
4. [Related work in the suite](#4-related-work-in-the-suite)
5. [Proposal](#5-proposal)
6. [Method](#6-method)
7. [Results](#7-results)
8. [Is the lab like production?](#8-is-the-lab-like-production)
9. [A run on a very slow host](#9-a-run-on-a-very-slow-host)
10. [What it would have saved since 5 December](#10-what-it-would-have-saved-since-5-december)
11. [The next year, side by side](#11-the-next-year-side-by-side)
12. [How often to merge into main](#12-how-often-to-merge-into-main)
13. [Discussion: the 10 GB](#13-discussion-the-10-gb)
14. [Threats to validity](#14-threats-to-validity)
15. [Conclusions](#15-conclusions)
16. [Future work](#16-future-work)

Appendices: [A. Reproducing the study](#appendix-a-reproducing-the-study), [B. All 80 runs](#appendix-b-all-80-runs),
[C. Terms](#appendix-c-terms)

---

## 1. Introduction

WordCraft is a word processor in Rust: 19 workspace members and about 500,000 lines. Contributors and agents all over the world
open pull requests around the clock, and each push to one starts the gate. The gate decides how long a contributor waits, and how much of the
organisation's shared pool of runners is left for the others.

The runners are free: GitHub does not charge for standard runners in public repositories [[1]](#references). The cost of a slow gate is time. A person waits
half an hour to learn of a mistake, and jobs queue, because the number of jobs that run at once is limited by plan: 20 on Free, 60 on Team
and 500 on Enterprise [[2]](#references).

Three questions guide this report:

- **RQ1.** Where does the gate's time go?
- **RQ2.** How much of it can be saved without running fewer tests and without spending money?
- **RQ3.** What does that mean at the scale of the repository, and what could undo it?

The constraints were fixed at the start: **no cost, and no loss of protection**. Larger runners, paid caches and self-hosted machines were
not considered.

## 2. The CI in production today

### 2.1 Which runs were read

The gate changed its behaviour twice just before the period, so runs from before those changes measure another CI:

| Merged (UTC) | Change | Effect |
|---|---|---|
| 3 December, 23:20 | the wasm step also checks test targets ([#8735](https://github.com/storytold/wordcraft/pull/8735)) | a longer step on every run |
| 4 December, 16:15 | runs on `main` take turns, 30 minutes apart ([craft-common-actions#476](https://github.com/storytold/craft-common-actions/pull/476)) | changes the runs on `main` |

The study therefore starts on **5 December 2026**. The steps, the build profile and the inputs of `ci.yml` stayed the same until 25 December, apart from
the pinned fonts commit. The shared gate did receive other updates in this time. Their titles suggest fixes and options WordCraft does not use, and we did not test each one.

This is a census, not a sample: all 4,320 finished runs of the `CI` workflow in the period, read from GitHub's API and from the logs. Runs that never started because a
maintainer has to approve a new contributor's workflow are not counted. GitHub's API shows the gate as one step,
but each log line has a time, and `cargo xtask ci` prints a heading before each of its steps. In 45 runs that were checked separately, the
steps add up to the gate's own duration within 0.8 seconds.

### 2.2 How long it takes

| Runs | n | Median | 90th percentile | Runner hours | Share |
|---|---:|---:|---:|---:|---:|
| Pull requests that passed | 2,996 | 26.7 min | 32.4 min | 1,372 | 80.4% |
| Pull requests that failed | 422 | 13.4 min | 24.8 min | 88 | 5.1% |
| Pull requests cancelled | 313 | 14.1 min | 26.9 min | 77 | 4.5% |
| `main`, all results | 380 | | | 169 | 9.9% |
| **All** | **4,111** | | | **1,706** | |

The other 209 of the 4,320 runs ended before a gate job started, for example when a newer commit took the turn on `main`.

![Four panels by day: job duration, runs without a cache, wait for a runner, tests per run](figures/01-production-by-day.png)

*Figure 1. The gate by day. The median hardly moves, except on 21 December, when most runs found no cache.*

Three things stand out:

1. **The median is steady while the suite grows.** The tests went from about 6,400 to 8,200 a run (+28%) in three weeks.
2. **The peaks have one cause.** On 12, 21 and 23 December the slowest 10% jump to 50 minutes and more. Those are the days when runs found no cache.
3. **Waiting is new.** The median wait for a runner was zero until 21 December, and 3 to 6 minutes from the 22nd on.

### 2.3 What a lost cache costs

![Histograms of job duration with an exact cache entry, a partial one and none](figures/02-production-by-cache.png)

*Figure 2. Job duration by what the cache restore found, pull requests that passed.*

| Cache | Runs | Share | Median | 90th percentile |
|---|---:|---:|---:|---:|
| Exact entry | 2,545 | 84.9% | 26.1 min | 31.0 min |
| Entry of another lockfile | 374 | 12.5% | 29.7 min | 47.2 min |
| None | 77 | 2.6% | **53.5 min** | 64.2 min |

The 2.6% are not slow pull requests. They come in six episodes in which nobody had a cache (106 runs, counting `main` and runs that failed):

| Start (UTC) | Length | Runs without a cache | What happened |
|---|---:|---:|---|
| 7 December, 07:04 | 1.1 h | 5 of 5 | the entry was gone |
| 12 December, 06:49 | 5.4 h | 26 of 26 | the entry was gone |
| 14 December, 06:14 | 0.8 h | 6 of 7 | the entry was gone |
| 21 December, 07:50 | 11.0 h | 34 of 34 | the entry was gone |
| 23 December, 18:03 | 3.0 h | 15 of 15 | the entry was gone |
| 24 December, 13:45 | 3.1 h | 20 of 21 | Rust 1.101 came out and changed the cache key |

In the first five, **the same key works before and after**, so no change of code or toolchain made the entry invalid: it had disappeared. The likely reason is
GitHub's limit of 10 GB of cache per repository, beyond which it evicts entries. GitHub shows no eviction log, so this is an inference. Four of the five begin
between 02:32 and 07:50 UTC, when the nightly builds run, one of which saves an entry of 2 GB.

Recovery needs a run on `main` that passes, because only such a run saves the cache, and without a cache it takes about an hour. On 24 December three runs on `main` failed
in a row, and the cache stayed away for three hours.

## 3. Diagnosis

### 3.1 Where the time goes (RQ1)

Medians of the 2,545 pull request runs with an exact cache entry:

| Step | Median | What it does |
|---|---:|---|
| Setup | 1.4 min | checkouts, packages, toolchain, cache restore |
| fmt | 0.1 min | |
| clippy | 0.8 min | the whole workspace, all targets |
| **Compile the tests** | **13.5 min** | **22 crates: all 19 members and three from craft-libs** |
| Run the tests | 6.0 min | about 8,000 tests on 4 CPUs |
| **Interface audit** | **2.6 min** | **one test, alone** |
| language, doctests, assets, layers | 0.1 min | |
| wasm | 0.9 min | two `cargo check` runs |

**Compiling is the first cost.** The cache holds the dependencies, so it saves them. The workspace's own crates are left out of it, and Cargo compiles all of them
in each run, whatever the pull request changed.

**The audit is the second.** `i18n::audit::untranslated_interface_text` opens every tab, pane, page and dialog and looks for text without a translation. The gate leaves it out of the
main test run and runs it afterwards on its own, so that its report is printed. One test uses one CPU, so three are idle for 2.6 minutes.

### 3.2 Beliefs the measurements corrected

An earlier review of this CI had to estimate, because it treated the gate as one opaque step. Measuring changed several priorities:

| Belief | Measured |
|---|---|
| The steps inside the gate cannot be observed | The logs give each one to the second |
| Clippy in a job of its own saves 3 to 8 minutes | Clippy takes 0.8 minutes with a cache |
| A fast linker saves 2 to 5 minutes | Rust already links with `rust-lld` on x86-64 Linux by default |
| Test selection is a switch to turn on | It fails on WordCraft today: five reads of another crate's files are not declared |
| Waiting for a runner does not matter | True until 21 December; 3 to 6 minutes since |

### 3.3 What failures look like

The audit fails rarely: 2 of the 433 failed gate jobs. Both failures were right. One pull request ([#11397](https://github.com/storytold/wordcraft/pull/11397)) showed a date in English in a translated interface. The other ([#8297](https://github.com/storytold/wordcraft/pull/8297)) gave two
controls the same identifier, a defect that has nothing to do with translation and that the audit met because it opens everything.

Their authors waited about 47 and 28 minutes, because the audit starts after every other test. A test that starts late reports late.

## 4. Related work in the suite

The apps share one gate, `craft-common-actions/gate.yml`, so most of what this report proposes exists as inputs that other apps use. WordCraft sets two of the 58.

| Repository | Workspace crates in the cache | Lint job | Shards | Test selection |
|---|---|---|---|---|
| vectorcraft | yes | yes | 5 | yes |
| lightcraft | yes, at most 6 GB | yes | 4 | its own |
| photocraft | yes | yes | 4 | its own |
| effectcraft | yes, at most 6 GB | yes | 4 or 6 | its own |
| craft-libs | yes | yes | varies | yes |
| **wordcraft** | **no** | no | no | no |

Their history is a list of traps, and it shaped the design:

| Incident | Lesson used here |
|---|---|
| photocraft saved an untrimmed entry of 7 GB, which pushed out about 7.7 GB of others ([craft-common-actions#306](https://github.com/storytold/craft-common-actions/issues/306)) | record what a build used, and trim the entry to it |
| vectorcraft reached 12.28 GB with two rolling entries at once ([craft-common-actions#526](https://github.com/storytold/craft-common-actions/pull/526)) | delete the replaced entry as soon as the new one is saved |
| photocraft found that almost no pull request could reuse its interface tests' executables | leave those executables out of the entry |
| vectorcraft compiled everything again when a build named only some crates, because Cargo resolved other features ([vectorcraft#12289](https://github.com/storytold/vectorcraft/pull/12289)) | always build the whole workspace |

Comparing the apps before and after such changes gives mixed results, because the repositories grew and other changes landed at the same time. That is why this study uses a controlled experiment.

## 5. Proposal

### 5.1 What changes

| # | Change | Where |
|---|---|---|
| 1 | The cache also keeps the compiled workspace crates, as one rolling entry | `ci.yml`: `cache-workspace-crates` |
| 2 | The replaced entry is deleted at once | `ci.yml`: `cache-replace`, `actions: write` |
| 3 | The executables of the interface crate and the three apps stay out of the entry | `ci.yml`: `cache-drop-executables` |
| 4 | Test binaries carry no debug information | `ci.yml`: `dev-strip` |
| 5 | Every night the gate builds everything from source | `ci.yml`: `schedule`, `cold-build` |
| 6 | Each cargo command records the build units it used, so the entry holds only those | `xtask/src/cache_units.rs` |
| 7 | The audit runs with the other tests, and starts first | `.config/nextest.toml`, `xtask` |
| 8 | `cargo xtask ci` prints what each step took, also in the job summary | `xtask` |

### 5.2 How the rolling entry works

A run on `main` that passes saves what it compiled. A pull request restores the newest entry, the gate sets the time stamps of files that did not change since that commit to
an old date, and Cargo compiles only the crates whose files changed and the crates that depend on them.

```text
                        saves                          restores
 run on main (passes) ────────▶  one rolling entry  ────────────▶  pull request
        │                              ▲                               │
        └── deletes the entry it replaced                              └── compiles the changed crates
                                                                           and their dependents
 every night: a build from source, which restores nothing and starts the entry afresh
```

**Safety.** A pull request never writes the cache. The nightly build from source finds a break that an old artifact might hide.

### 5.3 Why the audit starts first

Four CPUs run the tests. A long test that starts last leaves the others idle at the end; one that starts first runs beside the short ones. The new nextest profile `ci` gives the two
longest tests the highest priority and still prints the audit's report. It also reports an error in the audit minutes after the build, not after every other test.

### 5.4 What it does not change, and what it costs

- **Every test runs on every pull request**, as today: 8,191 and the audit, plus four new tests of `xtask` itself.
- **No product code changes.**
- Backtraces in CI lose function names (change 4). Panics still name their file and line, and local builds are not affected. `printing.yml` already works this way.
- The entry is larger: 3.14 GB against 1.71 GB. [Section 13](#13-discussion-the-10-gb) is about this.

### 5.5 Considered and left out

**Running only the affected tests.** The suite's gate can run only the tests of the crates that a change reaches. We simulated it over 1,498 recent pull requests; the simulation chose the same crates as the real selector in 24 of 24 merges.

| | Result |
|---|---|
| Test time that still runs, mean | 79.5% (95% interval 78.2 to 80.8) |
| Tests that still run, median | 54% |
| Real test failures of one week that it would have missed | 0 of 15 (so at most 18%, with 95% confidence) |

It would save about 1.3 minutes a run. We left it out because a failure it misses shows up only after the merge, on a `main` that tests several merges at once. It was not tested in the lab.

**Compiling only the affected crates.** A command that names some crates makes Cargo resolve features over those crates only. For most selections, `wordcraft-fonts` or others would get other
features than in the cached build, so Cargo would compile them and what depends on them again.

**More jobs in parallel.** Each job waits for a runner of its own. With 3 to 6 minutes of waiting, a second stage can lose what it gains.

## 6. Method

### 6.1 The lab

A public fork, [`Area-Basal/wordcraft-ci-lab`](https://github.com/Area-Basal/wordcraft-ci-lab), at the same commit as `main` (`18b29644b`). It uses the same shared gate and the same type of runner. Only the `CI` workflow is active; there are no secrets, and the token can only read.

### 6.2 Design

| Element | Choice |
|---|---|
| Arms | **A**, today's CI; **B**, the proposal |
| Factor | the crate that changes: four scenarios |
| Repetitions | 10 a cell, 80 pull requests |
| Change | the same comment line at the end of the crate's `lib.rs` or equivalent, which makes Cargo compile the crate again |
| Order | A and B opened one after the other, in blocks, so that a slow hour on GitHub meets both |
| Outcome | duration of the gate job, without the wait for a runner |
| Cache | each arm has its own, saved by one run without a cache before the experiment (48 minutes in both arms) |

The scenarios cover the range from the best case to the worst:

| Scenario | Crates compiled again | Pull requests that touch it |
|---|---:|---:|
| `validate`: the `.docx` checker | 2 | 8% |
| `ui-egui`: the interface | 3 | 44% |
| `engine`: commands, undo, sessions | 7 | 47% |
| `geom`: the bottom of the workspace | 15 | 2% |

Both arms carry one extra line, `cache-save-on-dispatch: true`, which lets a branch save its own cache. Nothing else differs from the real workflows.

### 6.3 Sample size

The plan was three runs a cell. It was raised to ten, and the `geom` scenario added, **after five runs of B and none of A had finished**. The new size was written down at that moment (19:50 UTC) and was not changed again. No run was repeated or removed without mention.

### 6.4 Statistics

- **Effect:** difference and ratio of means, with 95% percentile bootstrap intervals (10,000 resamples).
- **Tests:** a two-sided permutation test for each scenario (20,000 permutations), with Holm's correction for four comparisons. Welch's and the Mann-Whitney test are reported as checks.
- **Effect size:** Cliff's delta, the probability that a run of A is slower than one of B minus the reverse, and Hedges' g.
- **Host speed:** GitHub's machines differ. For each run, the *host factor* is the median, over 1,072 tests of 0.2 seconds or more, of the test's time divided by its median over all runs. A regression then separates it from the arms:

$$\log(\text{job}) = \alpha_{\text{scenario}} + \beta_{\text{scenario}} \cdot [\text{arm} = B] + \gamma \cdot \log(\text{host factor}) + \varepsilon$$

- **Equivalence** of the lab and production: two one-sided tests with a margin of 3 minutes, chosen by us as the smallest difference that would matter.

## 7. Results

### 7.1 The gate is faster in all four scenarios (RQ2)

![Each run as a dot, with means and intervals, for A and B in four scenarios](figures/03-lab-runs.png)

*Figure 3. All runs but the slow host of [section 9](#9-a-run-on-a-very-slow-host).*

| Change in | A, mean (SD) | B, mean (SD) | Saved, minutes (95%) | Saved, % (95%) | p (Holm) | Cliff's delta | Hedges' g |
|---|---:|---:|---:|---:|---:|---:|---:|
| `validate` | 28.5 (5.2) | **13.5** (1.8) | 15.0 (11.8 to 18.3) | **53%** (46 to 58) | 0.0004 | 1.00 | 3.7 |
| `ui-egui` | 24.7 (3.3) | **14.9** (2.2) | 9.9 (7.6 to 12.3) | **40%** (33 to 47) | 0.0004 | 1.00 | 3.4 |
| `engine` | 24.7 (3.4) | **18.4** (2.6) | 6.4 (3.8 to 8.9) | **26%** (17 to 34) | 0.0006 | 0.84 | 2.0 |
| `geom` | 25.5 (4.4) | **21.0** (2.7) | 4.5 (1.4 to 7.7) | **18%** (6 to 28) | 0.0135 | 0.60 | 1.2 |

A Cliff's delta of 1.00 means that the slowest run of B was faster than the fastest run of A. The saving shrinks as the change reaches more crates, as the design predicts, and it stays positive when 15 of the 19 have to be compiled.

Every run passed. A ran 8,191 tests and the audit; B ran 8,196: the same ones, and the four new tests of `xtask`.

### 7.2 At equal host speed the picture is sharper

![Savings in percent as measured and from the regression](figures/04-effect.png)

*Figure 4. The regression agrees with the raw means, with intervals about a third as wide.*

| Change in | Saved at equal host speed (95%) |
|---|---:|
| `validate` | 49.7% (47.6 to 51.7) |
| `ui-egui` | 39.9% (37.5 to 42.3) |
| `engine` | 28.7% (25.7 to 31.5) |
| `geom` | 15.9% (12.3 to 19.3) |

The model explains 97.8% of the variance, with a residual of 4.6%. **The machine explains 90% of the variance that scenario and arm leave.** Two runs of the same commit differ mostly because GitHub gave them different machines. The arms were served
equally: the mean host factor is 1.03 for A and 1.02 for B.

### 7.3 Where the time was saved

![Stacked bars of the mean minutes of each step](figures/05-steps.png)

*Figure 5. Compiling shrinks with the reach of the change; the audit no longer has a turn of its own.*

| Mean minutes | A, all | B `validate` | B `ui-egui` | B `engine` | B `geom` |
|---|---:|---:|---:|---:|---:|
| Setup | 1.6 | 1.9 | 1.8 | 1.8 | 2.1 |
| clippy and wasm | 1.5 | 0.2 | 0.4 | 1.0 | 1.4 |
| **Compile the tests** | **13.5** | **3.7** | **5.3** | **7.5** | **9.9** |
| Run the tests | 6.2 | 7.3 | 6.9 | 7.5 | 7.1 |
| Audit, alone | 2.5 | 0 | 0 | 0 | 0 |
| Crates compiled for the tests | 22 | 5 | 4 | 7 | 15 |

- **The cache** saves most: 3.6 to 9.8 minutes of compiling.
- **The audit** saves 1.5 minutes (0.8 to 2.2) in every scenario, cache or not. The test itself takes longer beside the others (a median of 4.1 minutes against 2.4), but it no longer adds to the end.
- **The larger entry** costs 0.2 to 0.5 minutes of setup.

`validate` compiles five crates and not two, because the four packages of change 3 link their tests again in every run. The largest part of its 3.7 minutes is probably the interface crate's test executable, which this change does not even affect. That is the price of a smaller entry.

## 8. Is the lab like production?

| | n | Mean | Median |
|---|---:|---:|---:|
| Lab, A | 39 | 25.9 min | 25.2 min |
| Production with an exact entry, 5 to 25 December | 2,545 | 26.0 min | 26.1 min |
| Production with an exact entry, 22 to 25 December | 338 | 27.9 min | 27.3 min |

Against the whole period, the lab is **equivalent within 3 minutes** (difference -0.1, 90% interval -1.3 to 1.0). Against the last four days, when the suite had the size it has in the lab, the lab is **2.0 minutes faster** (90% interval 0.8 to 3.2), and equivalence is not shown.

The order and the proportions of the steps match, as Figure 5 shows. The comparison between A and B is not affected, since both ran in the lab. But minutes measured in the lab may be about 7% low for production, so we rely on differences and not on the lab's absolute times.

## 9. A run on a very slow host

One of the 80 runs, A in `geom`, took **144.6 minutes**. The next longest took 38. It passed, 5.4 minutes before the limit of 150 at which GitHub would have cancelled it.

It looked like a hung test at first. It was not. We compared 15 tests that the live log showed with their medians in the other runs, and all were slower by a similar factor, 5.3 to 8.6. The full log confirms it: **the host factor is 5.9, and every step was slower.**

![Left: distribution of runner speed in production. Right: how much slower each step of the slow host was](figures/06-hosts.png)

*Figure 6. Left: production has at least three groups of machines. Right: the slow host, step by step.*

| Step | Slow host | Normal (median) | Times |
|---|---:|---:|---:|
| Setup | 5.3 min | 1.4 min | 3.9 |
| Compile the tests | 79.9 min | 12.8 min | 6.3 |
| Run the tests | 35.3 min | 6.3 min | 5.6 |
| Audit, alone | 13.9 min | 2.5 min | 5.6 |
| **Job** | **144.6 min** | **25.2 min** | **5.7** |

**What we know.** Setup was already slow before any code of WordCraft ran. All 8,191 tests passed, among them the tests that require linear time. GitHub does not say what was wrong with the machine.

**How rare is it?** None of the 4,111 jobs in production took more than 72 minutes, and none that passed ran at half the usual speed. With 95% confidence, fewer than 0.07% of production jobs meet such a host. One in 80 in the lab is compatible with anything from 0.03% to 6.8%, so the lab alone says little.

**Why it matters.**

1. **A correct pull request can turn red.** Nothing would have failed, and the job would have been cancelled.
2. **The margin shrinks.** The suite grew by 28% in three weeks. With a few more minutes of work, this run would not have passed.
3. **Serial steps make it worse.** The audit alone took 14 minutes here, with three CPUs idle.
4. **Ordinary differences are large too.** In production, the slowest 5% of machines take 1.9 times as long as the fastest 5%. Part of the difference between two pull requests is luck.

The groups in Figure 6 suggest several generations of processors behind one runner label. We did not verify it; the logs do not name the processor.

**Treatment in this study.** The run measures the machine and not the CI, so it is left out of the comparison. Leaving it out is the conservative choice, since it belongs to A. With it, the mean of A in `geom` would be 37.4 minutes; the medians, which one run hardly moves, are 25.0 and 21.0 (Mann-Whitney p = 0.017).

### 9.1 A proposal: a cut-off for slow hosts

GitHub does not flag such a machine, but the gate could, early. A good signal comes soon, always does the same work, and does not depend on the cache or the network. **The `fmt` step has all three**: it is the first step, it uses only the CPU, and it checks the same sources on every machine. In production its time follows the speed of the tests closely (Spearman 0.79, 3,365 jobs).

![Histogram of the fmt step in production, with the cut-off at 21 seconds and the slow host at 34](figures/12-slow-host-cutoff.png)

*Figure 7. Seconds of the `fmt` step in 3,797 production jobs. Nothing lies between 14 and 34 seconds.*

| Cut-off | Seconds | Normal jobs flagged, of 3,797 | Finds the slow host |
|---|---:|---:|---|
| 1.5 times the median | 10 | 4 | yes |
| 2 times | 14 | 0 | yes, but the longest normal job is at 14 |
| **3 times** | **21** | **0** | **yes** |
| 4 times | 28 | 0 | yes, with little room |
| 5 times | 35 | 0 | **no** |

**We propose 3 times the median, 21 seconds today.** It leaves room on both sides: 1.5 times above the longest normal job, and 1.6 times below the slow host. With no false alarm in 3,797 jobs, the rate of false alarms is at most 0.08% with 95% confidence. A machine 3 times slower than normal would still need about 80 minutes, well within the limit of 150, so the warning comes before the danger does.

Setup, the only earlier step, does not work as a signal: it depends on the network, and normal jobs have taken up to 532 seconds, more than the 319 of the slow host.

**What to do at the cut-off**, in two stages:

1. **Warn only.** The job goes on and shows "this runner is about 5 times slower than usual" as a warning and in its summary. Nothing can turn red by mistake, and the warnings show how common such hosts are.
2. **Stop early, once the warnings have proved right.** The job ends with "slow runner, run it again". In our case the author would have known after 6 minutes, and a normal run would have been done after about 32, not 145.

**Limits.** We know one slow host, so we cannot say how many others the cut-off would find. It does not see a machine that slows down later, or one whose disk or network is slow. The time of `fmt` also grows with the code, so the median must be measured again from time to time, for example from the last week of runs on `main`. This is a proposal: it is not part of the change studied here.

## 10. What it would have saved since 5 December

The question: **had the proposal been in place on 5 December, how many runner hours would it have saved?** The answer is a model, not a measurement. It applies the lab's differences to the real runs.

### 10.1 The model

1. **Which pull requests?** 1,498 recent ones, each assigned to the scenario with the nearest reach.
2. **How old is the cache?** In the lab, the entry came from the very commit the pull requests were based on. In production, a pull request restores the entry of the last run on `main` that passed, and meanwhile others were merged. From the real times, an entry misses a median of 2.4 merged pull requests (mean 2.7, 90th percentile 7.2). The model adds the reach of that many randomly drawn pull requests to each one.
3. **Which runs?** Only the 2,545 pull request runs that passed with an exact entry. All others count as **no saving**: failed and cancelled runs, runs on `main`, and pull requests that change `Cargo.lock` or whose missed merges do.
4. **Uncertainty:** 1,500 draws, which resample the lab's runs and the pull requests.

| Share of pull requests | Fresh entry | Aged entry |
|---|---:|---:|
| Like `validate` | 11% | 5% |
| Like `ui-egui` | 20% | 10% |
| Like `engine` | 30% | 19% |
| Like `geom` | 31% | 42% |
| Lockfile changed: no saving | 8% | 24% |

Age matters: the share that saves nothing triples. **The aged entry is our main estimate, and the fresh one an upper bound.**

### 10.2 The result

![Cumulative runner hours saved since 5 December, with intervals](figures/07-savings-since-5-december.png)

*Figure 8. Runner hours the proposal would have saved.*

| | Aged entry | Fresh entry (upper bound) |
|---|---:|---:|
| Saved per run | **4.9 min** (3.4 to 6.4), 19% | 6.9 min (5.4 to 8.3), 26% |
| Runner hours since 5 December | **206** (143 to 270) | 291 (231 to 352) |
| Share of the 1,706 hours used | **12%** | 17% |
| A day | 9.9 h | 14.0 h |

**In money?** Nobody pays for these runners, so the proposal saves no money. For scale only: at the price of GitHub's paid runner with 4 CPUs, 0.012 USD a minute [[3]](#references), the workflow uses the equivalent of 59 USD a day, and the saving is worth about 7.

**In waiting?** Hours freed go back to a pool in which jobs now wait 3 to 6 minutes. We cannot say how much shorter the wait would be, because we do not know the organisation's plan or the other repositories' load.

## 11. The next year, side by side

![Cumulative runner hours of A and B over a year in three cases](figures/10-projection.png)

*Figure 9. Runner hours of the CI workflow. The volume of pull requests varies a lot, so three cases are shown.*

| Case | Days | A: today's CI | B: the proposal | Saved (95%) |
|---|---:|---:|---:|---:|
| Steady volume | 30 | 2,461 h | 2,163 h | **297 h** (206 to 389) |
| | 90 | 7,382 h | 6,490 h | **892 h** (619 to 1,167) |
| | 365 | 29,938 h | 26,322 h | **3,616 h** (2,509 to 4,734) |
| Grows 10% a month | 30 | 2,582 h | 2,270 h | 312 h (216 to 408) |
| | 90 | 8,545 h | 7,513 h | 1,032 h (716 to 1,351) |
| | 365 | 56,506 h | 49,681 h | 6,824 h (4,735 to 8,935) |
| Falls 10% a month | 30 | 2,335 h | 2,053 h | 282 h (196 to 369) |
| | 90 | 6,329 h | 5,565 h | 764 h (530 to 1,001) |
| | 365 | 16,873 h | 14,835 h | 2,038 h (1,414 to 2,668) |

The intervals hold the uncertainty of the experiment, **not that of the future**. The projection assumes that the mix of pull requests, the size of the suite and the share of lost caches stay as they are. The suite is growing, which adds the same test time to both arms, so the saving in percent would fall slowly. Read the 30-day line as an estimate and the 365-day line as an illustration.

## 12. How often to merge into main

A side question came up during the study: if pull requests were merged into `main` in batches, every *H* hours, how much CI would that save? We replayed the real pushes to `main`.

**The ceiling is low.** Runs on `main` are 9.9% of the workflow. The rest is pull requests, which batches do not touch.

![Left: CI time saved against the wait it adds. Right: pull requests in one batch](figures/09-merge-interval.png)

*Figure 10. The saving flattens early; the wait and the size of a batch keep growing.*

| Merge every | Runs on `main` a day | Saved a day | Of all CI | Mean wait added | Pull requests in a batch, median (90th percentile) |
|---:|---:|---:|---:|---:|---:|
| today | 18.3 | | | | |
| 1 h | 12.2 | 2.7 h | 3.3% | 0.5 h | 5 (10) |
| **2 h** | **7.7** | **4.7 h** | **5.7%** | **1.0 h** | **7 (17)** |
| 3 h | 5.9 | 5.5 h | 6.7% | 1.5 h | 7 (23) |
| 4 h | 4.9 | 6.0 h | 7.3% | 2.1 h | 10 (29) |
| 6 h | 3.4 | 6.6 h | 8.1% | 3.0 h | 12 (38) |
| 8 h | 2.7 | 6.9 h | 8.5% | 4.2 h | 18 (47) |
| 12 h | 1.9 | 7.3 h | 8.9% | 6.2 h | 28 (72) |
| 24 h | 1.0 | 7.7 h | 9.4% | 12.1 h | 53 (129) |

**Is there an ideal interval?** Our working hypothesis was two hours. The data support it only for a team that values short waits:

| Weight of saving : waiting | Best interval |
|---|---:|
| 10 : 90 | 1 h |
| 20 : 80 to 30 : 70 | **2 h** |
| 40 : 60 | 3 h |
| 50 : 50 | 5 h |
| 60 : 40 | 6 h |

The point of the curve farthest from the straight line between its ends is at 6 hours. Neither rule counts the size of a batch. When `main` breaks, every pull request in the batch is a suspect: about 7 at two hours, 12 at six, 53 at a day.

So **two to three hours is a sound choice, not a proven optimum.** It takes 60% to 70% of what batches can save, for an hour or so of waiting. Beyond six hours there is almost nothing left to gain.

**Two cautions:**

- **Batches work against the proposal.** Only a run on `main` renews the rolling entry. Fewer runs mean an older entry and more to compile in each pull request. We did not measure how much.
- **Spacing the runs instead of the merges is not free.** The gate's `main-ci-interval-minutes` keeps runs on `main` apart, but the waiting happens in a job that occupies a runner. With a long interval, that job could hold a runner longer than the saved runs would have.

## 13. Discussion: the 10 GB

### 13.1 The proposal makes the scarcest thing scarcer (RQ3)

GitHub includes 10 GB of cache per repository [[4]](#references). WordCraft is at the limit already.

![Stacked bars of cache entries in six situations against the limit of 10 GB](figures/11-cache-budget.png)

*Figure 11. The repository's cache entries. "Printing gates" are the macOS and Windows entries of the Printing workflow.*

| Situation | Entries |
|---|---:|
| 25 December, as listed (the Windows entry had been lost) | 8.7 GB |
| With the Windows entry back | **10.8 GB** |
| With the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)), which drops the Printing lint entries | 8.5 GB |
| The proposal **without** that fix ([#12050](https://github.com/storytold/wordcraft/pull/12050)) | **12.2 GB** |
| The proposal with that fix ([#12050](https://github.com/storytold/wordcraft/pull/12050)) | 9.9 GB |
| ... and without the Windows ARM64 nightly's entry | **7.9 GB** |

On its own, the proposal does not fit. With the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)) it fits by 0.1 GB, which is no margin at all. The ARM64 nightly saves 2.0 GB every night and found no cache in any of the last eight nights, so its entry serves nobody today.

There is also a short peak: each run on `main` saves the new entry before it deletes the old one, which takes another 3.1 GB for a moment. Even in the best row that is 11.0 GB. GitHub evicts the entries that have been unused for longest first, which would be those of the nightly builds, not those of pull requests. That is an expectation, not a measurement.

> **Note of 26 December.** The table shows 25 December. Since then the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)) was merged and the Windows entry came back, both as expected. At 03:39 UTC the FreeBSD nightly saved an entry of 1.0 GB, which was not in the list of the day before. The entries now hold 9.5 GB, and the proposal would need **10.9 GB**: it no longer fits before the ARM64 entry goes, and fits with 8.9 GB after. Without the FreeBSD entry as well, it would be 7.9 GB, the last row of the table. Neither entry helps anyone today: of the last runs with a log, the ARM64 build found no cache in 13 of 14, and the FreeBSD builds in 26 of 26.

### 13.2 How much cache loss it can bear

A run without a cache takes 27.4 minutes longer. More such runs would eat the saving:

![Minutes saved per run against additional runs without a cache](figures/08-break-even.png)

*Figure 12. The break-even point.*

Today 2.6% of the runs have no cache. The saving is gone when that share rises by **15 percentage points**. The margin is wide, about six times today's rate, but 21 December alone had 56%. After the change, this is the number to watch.

### 13.3 In what order

1. Merge the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)).
2. Stop saving the ARM64 nightly's entry (in craft-common-actions), or make it useful.
3. Merge this proposal.
4. Watch the share of runs without a cache for a week. Above 10%, revert: it is one commit.

### 13.4 For a contributor

- A change in the interface: 15 minutes instead of 25.
- An error in the audit: we expect about 10 to 17 minutes instead of 28 to 47. The lab had no failing pull requests, so this is an estimate.
- **About half of the pull requests also start Printing**, on Windows and macOS, whose last leg ends after a median of 44 minutes. For those, "everything green" does not come sooner.

## 14. Threats to validity

**Internal**

- *The sample size was chosen after a first look*, at five runs of B. It was fixed before any run of A had finished. The corrected p-value of `geom` (0.0135) is the only one for which this could matter.
- *B is a bundle.* The cache, the stripped binaries and the audit were tested together. The audit's part can be read from the steps; the cache and the stripping cannot be separated.
- *One run was left out.* Section 9 gives the reasons and the numbers with it.
- *The host factor comes from the same runs it adjusts.* It uses tests that both arms ran, but B runs the audit beside them, which may make its tests look slightly slower.

**External**

- *The lab's cache is at its best*: the entry matches the base commit. Sections 10 and 11 use a model of its age, and the model itself was not tested.
- *A comment is not a feature.* The change makes Cargo compile the same crates, but real pull requests change several files and more than one crate.
- *One day.* All lab runs were made on 25 December, a holiday.
- *The lab was 2 minutes faster* than production in the same days (section 8).

**Construct**

- *Job duration is not waiting time.* It leaves out the queue and the other workflows.
- *Runner hours are not money*, and a freed hour helps only when somebody was waiting for it.

**Conclusion**

- *Evictions are inferred* from keys, times and sizes.
- *Ten runs a cell* show large effects well. The interval for `geom` is wide: 6% to 28%, or 12% to 19% at equal host speed.

## 15. Conclusions

- **RQ1.** Half of the gate compiles crates that did not change. One test that runs alone takes a tenth.
- **RQ2.** Keeping the compiled crates and running that test beside the others saves 18% to 53% of the gate in the lab, with every test still running and at no cost. It helps even when almost everything has to be compiled.
- **RQ3.** At the scale of the repository, the model gives 4.9 minutes a run, 12% of the workflow's runner hours, or about 300 hours a month. The threat is the 10 GB cache limit, which already took the cache away five times in 21 days.

The gate can be faster without testing less. But the cache is now part of the product's infrastructure, and it needs a budget as much as it needs a key.

## 16. Future work

**The main direction is the Printing workflow.** About half of the pull requests start it, and for them it, and not the gate, decides how long the wait is. This study points to where to begin:

1. **The second build on Windows.** Printing compiles the engine again, for 5 to 13.5 minutes, to run 17 tests that take less than a second.
2. **Its cache.** The Windows entry was evicted, which led to runs of 90 minutes that were cancelled at their limit. An open pull request deals with that ([#12050](https://github.com/storytold/wordcraft/pull/12050)).
3. **The same rolling entry.** It compiles its workspace crates in every run as well. The budget of section 13 has no room for two more large entries, so this needs a design of its own.
4. **macOS.** It is the runner with the fewest parallel jobs: 5 on GitHub's Free and Team plans [[2]](#references).

**For the gate itself:**

- **Split the interface audit**, for example by tab, so that it uses all CPUs. It is the longest test of the suite.
- **Pin the Rust version** and update it by pull request. That would have avoided the episode of 24 December.
- **Save the cache even when a test fails on `main`**, with the gate's `warm-command`, so that a red `main` does not leave everybody without one.
- **Flag slow hosts** with the cut-off of [section 9.1](#91-a-proposal-a-cut-off-for-slow-hosts), first as a warning.
- **Measure the interval of merges** together with the rolling entry.
- **Test selection**, if maintainers accept its trade.

## References

1. GitHub Docs, [GitHub-hosted runners reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners): "Use of the standard GitHub-hosted runners is free and unlimited on public repositories." Read on 25 December 2026, as were the pages below.
2. GitHub Docs, [Actions limits](https://docs.github.com/en/actions/reference/limits).
3. GitHub Docs, [Actions runner pricing](https://docs.github.com/en/billing/reference/actions-runner-pricing).
4. GitHub Docs, [GitHub Actions billing](https://docs.github.com/en/billing/concepts/product-billing/github-actions).
5. The shared gate: [storytold/craft-common-actions](https://github.com/storytold/craft-common-actions), `gate.yml` and its README.

---

## Appendix A. Reproducing the study

| File | Content |
|---|---|
| [`data/production_runs.csv`](data/production_runs.csv) | 4,320 runs of the CI workflow, 5 to 25 December: result, wait, duration, cache, seconds of each step |
| [`data/lab_runs.csv`](data/lab_runs.csv) | the 80 lab runs, with links by run ID and the host factor |
| [`data/pull_requests.csv`](data/pull_requests.csv) | 1,498 pull requests: the crates each changes and reaches |
| [`analysis.py`](analysis.py) | every number and figure |
| [`collect.py`](collect.py) | reads such data from GitHub again, while the logs exist (90 days) |

```sh
python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
venv/bin/python analysis.py
```

It takes under a minute. The seed is fixed. The study used Python 3.14, NumPy 2.5.5, SciPy 1.18.1 and Matplotlib 3.11.2.

To repeat the experiment: fork the repository, keep only the `CI` workflow active, push one branch with today's `ci.yml` and one with the proposal, each with `cache-save-on-dispatch: true`, run `CI` by hand once on each, and open the same change against both.

Some numbers come from work outside these files: the six cache episodes (keys read from the logs), the sizes of the cache entries (GitHub's cache list on 25 December, and the fix of the Printing cache ([#12050](https://github.com/storytold/wordcraft/pull/12050)) for the Windows entry), the simulation and the backtest of test selection, and the times of Printing (12 runs).

## Appendix B. All 80 runs

Minutes of the gate job. The link opens the run in the lab.

| Scenario | Arm | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | Mean |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `validate` | A | [38.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836505433) | [29.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836547970) | [27.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836587115) | [32.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839211684) | [25.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839264663) | [23.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839326876) | [31.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839384837) | [30.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839441829) | [25.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839500989) | [20.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839558017) | **28.5** |
| `validate` | B | [11.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836513101) | [11.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836553330) | [14.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836594774) | [11.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839217626) | [12.5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839273052) | [12.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839332446) | [15.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839391848) | [15.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839448887) | [13.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839508489) | [15.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839566457) | **13.5** |
| `ui-egui` | A | [27.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836473020) | [31.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836519719) | [22.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836560660) | [22.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839180937) | [23.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839237928) | [26.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839296309) | [20.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839353666) | [23.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839413275) | [23.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839470340) | [26.5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839530712) | **24.7** |
| `ui-egui` | B | [17.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836482011) | [13.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836527185) | [13.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836566489) | [17.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839189385) | [12.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839245591) | [13.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839303721) | [13.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839363289) | [12.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839420004) | [18.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839477469) | [14.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839538315) | **14.9** |
| `engine` | A | [23.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836488995) | [25.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836532774) | [25.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836572797) | [21.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839196262) | [21.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839252003) | [27.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839310212) | [25.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839370571) | [22.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839427391) | [22.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839486222) | [32.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839545149) | **24.7** |
| `engine` | B | [18.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836497342) | [22.0](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836539350) | [18.5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51836579884) | [16.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839203884) | [15.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839258933) | [18.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839318770) | [23.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839377894) | [18.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839434573) | [16.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839491541) | [16.5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839552558) | **18.4** |
| `geom` | A | [31.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839137866) | [144.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839154041)\* | [26.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839166894) | [32.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839224752) | [22.7](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839281224) | [20.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839339544) | [28.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839397363) | [22.5](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839456647) | [21.1](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839513252) | [23.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839573877) | **25.5** |
| `geom` | B | [26.9](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839146083) | [21.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839159695) | [17.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839174277) | [20.8](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839232669) | [21.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839288977) | [19.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839347323) | [23.6](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839405993) | [21.3](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839463759) | [19.4](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839522888) | [18.2](https://github.com/Area-Basal/wordcraft-ci-lab/actions/runs/51839578278) | **21.0** |

\* The slow host of section 9, not in the means.

## Appendix C. Terms

| Term | Meaning |
|---|---|
| Gate | the CI job that decides whether a pull request passes; it runs `cargo xtask ci` |
| Rolling entry | a cache entry that each run on `main` replaces with a new one |
| Exact, partial entry | the cache key matches in full, or only its beginning does (another `Cargo.lock`) |
| Eviction | GitHub deletes cache entries of a repository that holds more than its limit |
| Reach | the crates that must be compiled again after a change: the changed one and those that depend on it |
| Host factor | how slow a run's machine was: 1 is typical, 2 takes twice as long |
| 95% interval | the range of values that fit the data; a method that gives such ranges covers the true value 95 times in 100 |
| p-value | how often chance alone would give a difference at least this large |
