# Today, S or R: where WordCraft saves time in CI and Printing

*Comparative study, 26 December 2026. [Versão em português](README.pt-BR.md). Data and figures are in this folder, and
[`analysis.py`](analysis.py) recomputes every number of the model.*

## In short

| | Today | With S | With R |
|---|---:|---:|---:|
| Pull request **without** Printing (about half) | 27.8 min | **21.8 min** | **21.8 min** |
| Pull request **with** Printing | 40.5 min | **30.8 min** | **28.8 min** |
| Waiting saved a day, all pull requests | | **13.5 h** | **15.1 h** |
| Cache space in use | 9.5 GB | 7.7 GB | 8.3 GB |

*Means. Today is what happened from 14 to 25 December. S and R are estimates of the complete package: the new CI, the new Printing on Windows, and
no pull request without a cache. If caches go on being lost as today, the savings fall to 6.8 h (S) and 8.1 h (R) a day.*

- **Which saves most? R**, but not by much: 1.6 h a day more than S.
- **Neither S nor R is the largest saving.** That is what they share: no longer losing caches (6.0 h a day) and the new CI (5.6 h).
- **Which is fastest? R**: about 2 minutes less waiting than S for a pull request with Printing.
- **macOS is the next limit.** With R, it becomes the job that most often ends last.

## 1. What is compared

Every WordCraft pull request runs **CI** on Linux. One that touches the interface also runs **Printing**, on Windows and macOS. The pull request is
ready when the **slowest** of them ends. We call that time the **wait**.

| Situation | CI (Linux) | Printing on Windows | Printing on macOS |
|---|---|---|---|
| **Today** | compiles all our crates again | builds twice | as it is |
| **S** | new CI: compiles only what changed | builds **once** | as it is |
| **R** | new CI, the same as in S | builds once and **keeps our crates** in the cache | as it is |

- A **crate** is one of the parts the program is divided into.
- The **cache** is what is kept compiled, so that it is not built again. GitHub gives a repository 10 GB.
- The **new CI** is PR ([#12089](https://github.com/storytold/wordcraft/pull/12089)). It is the same in S and R.
- **No test was removed**: on Windows, all three versions pass the same 1,689.

## 2. Where the numbers come from

| Data | Amount | Used for |
|---|---:|---|
| WordCraft pull request pushes in which everything passed, 14 to 25 December | 1,255 (584 with Printing) | what really happened |
| The same for 26 December | 264 | a check on the latest day |
| Windows experiment: today, S and R with the same change | 135 runs | what S and R save |
| CI experiment of the [first study](../pr-gate-study/README.md) | 80 runs | what the new CI saves |
| Replay of real merges in test repositories | 85 runs until 22:00 UTC | a check on the cache and the times |

"Today" was **measured**. "S" and "R" were **calculated**: each real pull request gets the saving measured in the experiments. The numbers are each job's time
on its machine and leave out the time in the queue.

## 3. Half of the pull requests do not use Printing

Of 1,569 pull request pushes in 12 days, 795 (51%) ran Printing and 774 (49%) did not. They are two different worlds:

![Mean wait by situation](figures/en/1-wait.png)

**Without Printing**, a pull request waits for CI only. S and R give the same result, and all of the saving comes from the new CI: from 27.8 to 22.7 minutes, or
21.8 if the cache is never lost.

**With Printing**, the new CI alone hardly helps (from 40.5 to 39.9 minutes), because the pull request still waits for Windows or macOS.

| Pull request with Printing | Mean wait | Half are ready within | Ready in 30 min |
|---|---:|---:|---:|
| Today | 40.5 min | 33.5 min | 24% |
| S, same cache losses | 38.1 min | 30.4 min | |
| R, same cache losses | 36.5 min | 28.0 min | |
| S, no cache losses | 30.8 min | 28.9 min | 59% |
| **R, no cache losses** | **28.8 min** | **26.5 min** | **73%** |

![Share of pull requests that are ready, over time](figures/en/4-ready.png)

## 4. A lost cache costs the most

In 21% of the pull requests with Printing, the Windows or the macOS cache was missing. They waited **65 minutes**, the others **34**.

![Wait and lost caches by day](figures/en/2-days.png)

The slow days are the days without a cache: on 21 December, 71% of the pull requests with Printing had none, and the mean wait was 62 minutes. Another
28 Windows jobs were cancelled at the 90-minute limit. They are not counted, so reality was somewhat worse than shown here.

**The most likely cause is a lack of space.** The repository uses 9.5 of its 10 GB, and GitHub deletes caches when there is no room. PR
([#12050](https://github.com/storytold/wordcraft/pull/12050)) has helped: on 26 December, none of the 111 pull requests with Printing missed the Windows
cache. But 7 missed the macOS one.

## 5. How the saving happens

![Where the saved hours come from](figures/en/3-hours.png)

| Step | Hours a day | Who gains |
|---|---:|---|
| 1. Caches are no longer lost | **6.0** | mostly pull requests with Printing |
| 2. New CI | **5.6** | mostly pull requests without Printing |
| 3. S: Windows builds once | 1.8 | only pull requests with Printing |
| 4. R: Windows keeps our crates | 1.6 | only pull requests with Printing |
| **Total with S** (steps 1 to 3) | **13.5** (11.4 to 15.6) | |
| **Total with R** (steps 1 to 4) | **15.1** (13.2 to 17.0) | |

The steps are added in this order; another order would divide the total somewhat differently. Step 1 is an **upper bound**: it assumes that no
pull request misses its cache. If only half of the losses end, the total is about 10 h with S and 12 h with R.

These are hours summed over all pull requests. The author of one pull request saves minutes.

## 6. Why time saved on Windows is not all saved in the wait

On Windows, R saves far more than S. In the wait, the difference between them shrinks to about 2 minutes:

![The three jobs and the wait](figures/en/5-jobs.png)

- **The pull request waits for the slowest of the three.** With R all three take nearly the same (23, 25 and 24 minutes), and one of them on a slow machine is
  enough to hold the pull request. That is why the mean wait is 28.8 minutes and not 25.
- **The bottleneck moves.** Today Windows ends last in 59% of the pull requests. With R, macOS ends last in 39%, Windows in 35% and CI in 26%.

From there on, improving Windows alone brings less and less. **The next saving has to come from macOS.**

## 7. S against R on Windows

![The experiment's 135 runs](figures/en/6-windows.png)

| Change in | Today | S | R |
|---|---:|---:|---:|
| the interface only | 30.9 min | 28.0 min | **20.2 min** |
| interface + `engine` | 31.7 min | 27.8 min | **24.9 min** |
| interface + `layout` | 31.6 min | 25.9 min | **22.5 min** |
| **Mean, weighted by real pull requests** | 31.3 min | 27.4 min | **22.1 min** |

- **Today**, Windows builds everything and then builds a part again, for about 6 minutes, to run 17 tests that take under a second.
- **S** lets both commands share one build. The second one is halved.
- **R** also keeps our crates and compiles only what the pull request reaches: about 5 instead of 28.

**On pushes to `main`, S and R are level** (25.1 and 25.9 minutes in the replay, against 29.5 today), because R spends about 3 minutes at the end saving
the new copy.

**Our own rule.** Before measuring, we decided that S had to cut 3 minutes from the wait for Printing. Over pull requests that found their exact
caches, as in the analyses that fixed the rule, it cut **2.9 minutes** (1.4 to 4.2): **it misses the mark by very little**. With those that found an older cache as well it
would be 3.2, so S sits on the line. R had to cut 8 minutes more than S. With Windows alone the difference is about 3 minutes, so it misses too;
macOS is still to be measured. The savings are real, but smaller than we asked for. Adopting either is a choice, not an approval by the rule.

## 8. Cache space

![Cache space by situation](figures/en/7-cache.png)

The three new situations assume that the FreeBSD and Windows ARM64 entries go. They take 3 GB and are hardly ever used: those workflows built from source
in 26 of 26 nights and in 13 of 14.

**The delicate moment is the replacement.** The new copy is saved before the old one is deleted, so the total is above 10 GB for about a minute. The
replay tested exactly that:

| Until 22:00 UTC on 26 December | S | R |
|---|---:|---:|
| Replacements | 8 | 16 |
| Largest total recorded | 12.6 GB | 11.4 GB |
| Wanted caches deleted by GitHub | none | **1, that of macOS** |

**The cause of R's loss is known.** An old copy was left behind and kept the total above the limit for more than 20 minutes. We corrected the cleaning,
which now also runs after Printing. Since then there were 6 replacements, among them the situation that caused the problem, and no loss. Three more
repetitions are running to confirm it.

### And SonarCloud?

Dropping its cache frees another 1.35 GB and leaves R at 7.0 GB. It does not delay ordinary pull requests, but it is expensive in machine time: without the
cache its build takes 49 minutes instead of 20. At the pace of 26 December that is **up to 39 machine hours more a day, above the 25 that package R saves**. It costs
no money, but it may lengthen the queue for Linux machines. **We recommend it as a reserve**, only if R loses caches again.

## 9. Which to choose

| | S | R |
|---|---|---|
| Waiting saved a day | 13.5 h | **15.1 h** |
| Pull request with Printing | 30.8 min | **28.8 min** |
| Room left to 10 GB | **2.3 GB** | 1.7 GB |
| Replaces its Windows cache | **only when the libraries change** | in every Printing run on `main` |
| Needs the corrected cleaning | **no** | yes |
| Lost a wanted cache in the replay | **no** | once, before the correction |

**Our recommendation:**

1. **First, what serves both:** drop the FreeBSD and Windows ARM64 caches, then merge the new CI. That brings 11.6 of the 15.1 hours.
2. **Use R on Windows if the repetitions end without a lost cache.** It saves more and prepares the ground for macOS.
3. **If a cache is lost, stay with S.** It costs only 1.6 h a day and is simpler.

## 10. How far to trust this

- **S and R are estimates.** Only a week of use in WordCraft confirms them.
- **"No cache losses" is the best case.** A new Rust version, for example, always means building everything once.
- **16% of the pull requests with Printing change the libraries** (`Cargo.lock`). That case was not tested and counts as no saving.
- **A run without a cache also counts as no saving** from the new CI, S and R.
- **Each real pull request got the saving of a similar one, drawn at random**, because the data do not say which files each run changed.
- **The intervals** (95%) cover the chance in the runs, not errors in the model.
- **In the replay, macOS and SonarCloud are files of the same size**, not the real jobs.
- **Pull request runs that failed or were cancelled** are left out.

## 11. The next study: macOS

This study leaves macOS as it is. The next one varies it as well:

- **Known:** keeping our crates on macOS would take 1.71 GB instead of 1.22 GB. With Windows that is 4.21 GB, below the limit of 4.89 GB we set beforehand.
- **Not known:** how much time it saves. The experiment depends on free macOS machines at GitHub, which are scarce.
- **Why it matters:** with R on Windows, macOS is the job that most often holds the pull request.

## Reproducing it

```sh
python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
venv/bin/python analysis.py
```

| File in `data/` | Contents |
|---|---|
| `pull_request_pushes.csv` | every pull request push, with the time and cache of the three jobs |
| `windows_experiment.csv` | the 135 runs of the Windows experiment |
| `replay_runs.csv`, `cache_log.csv` | the replay, and what entered and left the cache |
| `sonar_26_december.csv` | the SonarCloud runs of 26 December |

The runs are in public repositories: the [experiment](https://github.com/Area-Basal/wordcraft-ci-lab) and the replay with
[R](https://github.com/Area-Basal/wordcraft-ci-full-r) and [S](https://github.com/Area-Basal/wordcraft-ci-full-s).
