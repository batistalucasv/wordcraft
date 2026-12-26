#!/usr/bin/env python3
"""Every number and figure of README.md, from the CSV files in data/.

    python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
    venv/bin/python analysis.py            # prints the numbers, writes figures/*.png

The random seed is fixed, so a second run prints the same numbers.
"""
import bisect
import collections
import csv
import datetime
import statistics as st
from pathlib import Path

import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
import numpy as np
from scipy import stats

HERE = Path(__file__).resolve().parent
RNG = np.random.default_rng(20261225)
SCENARIOS = ('validate', 'ui', 'engine', 'geom')
NAMES = {'validate': 'validate (2 crates)', 'ui': 'ui-egui (3 crates)', 'engine': 'engine (7 crates)', 'geom': 'geom (15 crates)'}
STEPS = ('setup_s', 'fmt_s', 'clippy_s', 'test_build_s', 'test_run_s', 'audit_step_s', 'language_s', 'doctest_s', 'layers_s', 'wasm_s')
FROM, DAYS = datetime.datetime(2026, 12, 5, tzinfo=datetime.timezone.utc), 20.8
# Merged pull requests 5-24 December (GitHub search) over main's pushes in the same days.
MERGED, MERGED_DAYS = 1309, 20

INK, MUTED, GRID = '#191919', '#666666', '#e4e4e4'
BLUE, ORANGE, AQUA, YELLOW, MAGENTA, GREEN = '#257de0', '#f47230', '#00b894', '#f2a600', '#ee7fac', '#008a17'
ARM = {'A': ORANGE, 'B': BLUE}
plt.rcParams.update({
    'figure.dpi': 100, 'savefig.dpi': 160, 'font.size': 10, 'text.color': INK, 'axes.labelcolor': MUTED, 'axes.edgecolor': GRID,
    'xtick.color': MUTED, 'ytick.color': MUTED, 'axes.spines.top': False, 'axes.spines.right': False, 'axes.grid': True, 'grid.color': GRID,
    'grid.linewidth': .8, 'axes.axisbelow': True, 'axes.titlelocation': 'left', 'axes.titlesize': 11, 'axes.titleweight': 'bold',
    'legend.frameon': False, 'xtick.major.size': 0, 'ytick.major.size': 0})


def read(name):
    with open(HERE / 'data' / name, newline='', encoding='utf-8') as f:
        return list(csv.DictReader(f))


def when(s):
    return datetime.datetime.fromisoformat(s.replace('Z', '+00:00'))


def num(row, key):
    return float(row[key]) if row[key] != '' else 0.0


def save(fig, name):
    fig.tight_layout()
    fig.savefig(HERE / 'figures' / name, facecolor='white')
    plt.close(fig)


def head(text):
    print(f'\n== {text}')


def boot(f, *samples, n=10000):
    draws = [f(*(RNG.choice(s, len(s)) for s in samples)) for _ in range(n)]
    return np.percentile(draws, [2.5, 97.5])


def fmt_ci(ci, digits=1, scale=1):
    return f'[{ci[0] * scale:.{digits}f}, {ci[1] * scale:.{digits}f}]'


LAB = read('lab_runs.csv')
PROD = read('production_runs.csv')
PRS = read('pull_requests.csv')
SLOW = next(r for r in LAB if r['arm'] == 'A' and r['scenario'] == 'geom' and r['rep'] == '2')
RUNS = [r for r in LAB if r is not SLOW]
JOBS = [r for r in PROD if r['job_s']]
PASSED = [r for r in JOBS if r['event'] == 'pull_request' and r['job_conclusion'] == 'success']
WARM = [r for r in PASSED if r['cache'] == 'full']


def lab(arm, scenario, key='job_s', runs=RUNS):
    return np.array([num(r, key) / 60 for r in runs if r['arm'] == arm and r['scenario'] == scenario])


# ---------------------------------------------------------------- production
def production():
    head('Production, 5-25 December')
    print('CI runs that ran:', len(PROD), '| with a gate job:', len(JOBS), '| pull requests that passed:', len(PASSED))
    total = sum(num(r, 'job_s') for r in JOBS) / 3600
    for ev in ('pull_request', 'push'):
        for c in ('success', 'failure', 'cancelled'):
            v = [num(r, 'job_s') / 60 for r in JOBS if r['event'] == ev and r['job_conclusion'] == c]
            if v:
                print(f'  {ev} {c}: n={len(v)} median {np.median(v):.1f} p90 {np.percentile(v, 90):.1f} hours {sum(v) / 60:.0f} ({sum(v) / 60 / total:.1%})')
    print(f'  runner hours in all: {total:.0f}, {total / DAYS:.0f} a day')
    for c in ('full', 'partial', 'none'):
        v = [num(r, 'job_s') / 60 for r in PASSED if r['cache'] == c]
        print(f'  cache {c}: n={len(v)} ({len(v) / len(PASSED):.1%}) median {np.median(v):.1f} p90 {np.percentile(v, 90):.1f}')
        print('     steps (median min):', ' '.join(f"{k[:-2]}={np.median([num(r, k) for r in PASSED if r['cache'] == c]) / 60:.2f}" for k in STEPS))
    days = sorted({r['created_at'][:10] for r in PASSED})
    by = {d: [r for r in PASSED if r['created_at'][:10] == d] for d in days}
    med = [np.median([num(r, 'job_s') for r in by[d]]) / 60 for d in days]
    p90 = [np.percentile([num(r, 'job_s') for r in by[d]], 90) / 60 for d in days]
    cold = [100 * np.mean([r['cache'] == 'none' for r in by[d]]) for d in days]
    queue = [np.median([num(r, 'queue_s') for r in by[d]]) / 60 for d in days]
    tests = [np.median([num(r, 'tests') for r in by[d]]) for d in days]
    print('  tests per run: first day', tests[0], 'last day', tests[-1], f'({tests[-1] / tests[0] - 1:+.0%})')
    print('  queue median by day:', ' '.join(f'{d[8:]}: {q:.1f}' for d, q in zip(days, queue)))
    x = range(len(days))
    fig, ax = plt.subplots(4, 1, figsize=(8.6, 9.2), sharex=True, height_ratios=[2.2, 1, 1, 1])
    ax[0].plot(x, p90, color=ORANGE, lw=2, marker='o', ms=5)
    ax[0].plot(x, med, color=BLUE, lw=2, marker='o', ms=5)
    ax[0].text(x[-1] + .25, p90[-1], 'slowest 10%\nfrom here', va='center', color=INK, fontsize=9)
    ax[0].text(x[-1] + .25, med[-1] - 1, 'median', va='center', color=INK, fontsize=9)
    ax[0].set_ylim(0, 72)
    ax[0].set_title('Gate job of pull requests that passed, minutes')
    for d, label in (('2026-12-12', 'cache gone'), ('2026-12-21', 'cache gone'), ('2026-12-23', 'cache gone')):
        i = days.index(d)
        ax[0].annotate(label, (i, p90[i]), (i, p90[i] + 5), ha='center', color=INK, fontsize=9)
    ax[1].bar(x, cold, color=BLUE, width=.6)
    ax[1].set_title('Runs that found no cache, %')
    ax[2].bar(x, queue, color=BLUE, width=.6)
    ax[2].set_title('Median wait for a runner, minutes')
    ax[3].plot(x, tests, color=BLUE, lw=2, marker='o', ms=5)
    ax[3].set_ylim(0, 9500)
    ax[3].yaxis.set_major_formatter(lambda v, _: f'{v:,.0f}')
    ax[3].set_title('Tests per run')
    ax[3].set_xticks(list(x), [str(int(d[8:])) for d in days])
    ax[3].set_xlabel('December 2026 (UTC)')
    ax[3].set_xlim(-.6, len(days) + 1.6)
    save(fig, '01-production-by-day.png')

    fig, ax = plt.subplots(3, 1, figsize=(8.6, 6), sharex=True)
    for a, (c, label) in zip(ax, (('full', 'Exact cache entry'), ('partial', 'Entry of another lockfile'), ('none', 'No cache'))):
        v = [num(r, 'job_s') / 60 for r in PASSED if r['cache'] == c]
        a.hist(v, bins=np.arange(14, 78, 1.5), color=BLUE, rwidth=.88)
        a.axvline(np.median(v), color=MUTED, lw=1.5, ls=(0, (6, 4)))
        a.text(np.median(v) + .6, a.get_ylim()[1] * .88, f'median {np.median(v):.1f} min', color=INK, fontsize=9, bbox={'facecolor': 'white', 'edgecolor': 'none', 'pad': 1.5})
        a.set_title(f'{label}: {len(v):,} runs')
        a.set_ylabel('runs')
    ax[2].set_xlabel('Gate job, minutes')
    save(fig, '02-production-by-cache.png')
    return total


# ---------------------------------------------------------------- A against B
def experiment():
    head('A x B (gate job, minutes), the slow host left out')
    pvals, rows = [], []
    for s in SCENARIOS:
        a, b = lab('A', s), lab('B', s)
        d = boot(lambda x, y: x.mean() - y.mean(), a, b)
        rel = boot(lambda x, y: 1 - y.mean() / x.mean(), a, b)
        perm = stats.permutation_test((a, b), lambda x, y: np.mean(x) - np.mean(y), n_resamples=20000, rng=np.random.default_rng(1)).pvalue
        welch, mw = stats.ttest_ind(a, b, equal_var=False).pvalue, stats.mannwhitneyu(a, b).pvalue
        cliff = np.sign(a[:, None] - b[None, :]).mean()
        g = (a.mean() - b.mean()) / np.sqrt((a.var(ddof=1) + b.var(ddof=1)) / 2) * (1 - 3 / (4 * (len(a) + len(b)) - 9))
        pvals.append(perm)
        rows.append((s, a, b, d, rel))
        print(f'  {s}: n={len(a)}/{len(b)} A {a.mean():.1f} sd {a.std(ddof=1):.1f} | B {b.mean():.1f} sd {b.std(ddof=1):.1f} | saves {a.mean() - b.mean():.1f} {fmt_ci(d)} = '
              f'{1 - b.mean() / a.mean():.0%} {fmt_ci(rel, 0, 100)} | permutation p={perm:.5f} Welch p={welch:.2g} Mann-Whitney p={mw:.2g} | Cliff {cliff:.2f} Hedges g {g:.2f}')
    order = np.argsort(pvals)
    holm, worst = {}, 0
    for k, i in enumerate(order):
        worst = max(worst, min(1, pvals[i] * (len(pvals) - k)))
        holm[SCENARIOS[i]] = float(worst)
    print('  Holm-corrected p:', ', '.join(f'{k} {v:.4f}' for k, v in holm.items()))
    with_slow = lab('A', 'geom', runs=LAB)
    print(f"  geom with the slow host in: A {with_slow.mean():.1f} (sd {with_slow.std(ddof=1):.1f}), median {np.median(with_slow):.1f}; B median {np.median(lab('B', 'geom')):.1f}; Mann-Whitney p={stats.mannwhitneyu(with_slow, lab('B', 'geom')).pvalue:.2g}")

    # log(job) = scenario + arm within scenario + log(host speed)
    y = np.log([num(r, 'job_s') for r in RUNS])
    host = np.log([num(r, 'host_factor') for r in RUNS])
    X = np.column_stack([[r['scenario'] == s for r in RUNS] for s in SCENARIOS] + [[r['scenario'] == s and r['arm'] == 'B' for r in RUNS] for s in SCENARIOS] + [host]).astype(float)
    beta, *_ = np.linalg.lstsq(X, y, rcond=None)
    res = y - X @ beta
    df = len(y) - X.shape[1]
    se = np.sqrt(np.diag(np.linalg.inv(X.T @ X)) * (res @ res) / df)
    t = stats.t.ppf(.975, df)
    print(f'  regression with host speed: R2={1 - res.var() / y.var():.3f}, residual {np.exp(np.sqrt(res @ res / df)) - 1:.1%}, exponent of host speed {beta[-1]:.2f} +- {t * se[-1]:.2f}')
    adj = {}
    for i, s in enumerate(SCENARIOS):
        k = i + len(SCENARIOS)
        adj[s] = (1 - np.exp(beta[k]), 1 - np.exp(beta[k] + t * se[k]), 1 - np.exp(beta[k] - t * se[k]))
        print(f'    {s}: saves {adj[s][0]:.1%} [{adj[s][1]:.1%}, {adj[s][2]:.1%}] at equal host speed, t={beta[k] / se[k]:.1f}, p={2 * stats.t.sf(abs(beta[k] / se[k]), df):.1g}')
    X0 = np.delete(X, -1, 1)
    r0 = y - X0 @ np.linalg.lstsq(X0, y, rcond=None)[0]
    print(f'    host speed explains {1 - (res @ res) / (r0 @ r0):.0%} of the variance that scenario and arm leave')
    print('  host factor: A mean', round(np.mean([num(r, 'host_factor') for r in RUNS if r['arm'] == 'A']), 3), 'B mean', round(np.mean([num(r, 'host_factor') for r in RUNS if r['arm'] == 'B']), 3))

    print('  steps, mean minutes:')
    for arm in 'AB':
        for s in SCENARIOS:
            print(f'    {arm} {s}:', ' '.join(f'{k[:-2]}={lab(arm, s, k).mean():.2f}' for k in STEPS), 'crates', np.median([num(r, 'crates_compiled_for_tests') for r in RUNS if r['arm'] == arm and r['scenario'] == s]))
    alone = np.array([num(r, 'test_run_s') + num(r, 'audit_step_s') for r in RUNS if r['arm'] == 'A']) / 60
    folded = np.array([num(r, 'test_run_s') for r in RUNS if r['arm'] == 'B']) / 60
    print(f'  tests and audit: A {alone.mean():.1f}, B {folded.mean():.1f}, saves {alone.mean() - folded.mean():.1f} {fmt_ci(boot(lambda x, y: x.mean() - y.mean(), alone, folded))}')

    fig, ax = plt.subplots(figsize=(8.6, 4.4))
    for i, s in enumerate(SCENARIOS):
        for arm, dy in (('A', .17), ('B', -.17)):
            v = lab(arm, s)
            yy = len(SCENARIOS) - 1 - i + dy
            ax.scatter(v, np.full(len(v), yy) + RNG.uniform(-.06, .06, len(v)), s=34, color=ARM[arm], alpha=.55, lw=0)
            lo, hi = boot(lambda x: x.mean(), v)
            ax.plot([lo, hi], [yy, yy], color=INK, lw=2.4, solid_capstyle='round')
            ax.scatter([v.mean()], [yy], s=70, color=ARM[arm], edgecolor='white', lw=2, zorder=5)
            ax.text(41.5, yy, f'{v.mean():.1f}', va='center', ha='right', color=INK, fontsize=10)
    ax.set_yticks(range(len(SCENARIOS)), [NAMES[s] for s in reversed(SCENARIOS)], color=INK)
    ax.set_xlim(8, 42)
    ax.text(41.5, 3.55, 'mean', ha='right', color=MUTED, fontsize=9)
    ax.set_xlabel('Gate job, minutes. Small dots: runs. Large dot and bar: mean and its 95% interval')
    ax.set_ylim(-.5, 3.75)
    ax.grid(axis='y', visible=False)
    ax.legend(handles=[plt.Line2D([], [], marker='o', ls='', ms=8, color=ARM[a], label=l) for a, l in (('A', "A: today's CI"), ('B', 'B: the proposal'))], loc='lower center', bbox_to_anchor=(.42, 1.0), ncols=2)
    save(fig, '03-lab-runs.png')

    fig, ax = plt.subplots(figsize=(8.6, 3))
    for i, (s, a, b, d, rel) in enumerate(rows):
        yy = len(rows) - 1 - i
        ax.plot([100 * rel[0], 100 * rel[1]], [yy + .13] * 2, color=BLUE, lw=2)
        ax.scatter([100 * (1 - b.mean() / a.mean())], [yy + .13], s=64, color=BLUE, edgecolor='white', lw=2, zorder=4)
        ax.plot([100 * adj[s][1], 100 * adj[s][2]], [yy - .13] * 2, color=AQUA, lw=2)
        ax.scatter([100 * adj[s][0]], [yy - .13], s=64, color=AQUA, edgecolor='white', lw=2, zorder=4)
    ax.axvline(0, color=MUTED, lw=1)
    ax.set_yticks(range(len(rows)), [NAMES[s] for s in reversed(SCENARIOS)], color=INK)
    ax.set_xlim(-3, 65)
    ax.grid(axis='y', visible=False)
    ax.set_xlabel('Gate time saved by B, % with 95% interval')
    ax.legend(handles=[plt.Line2D([], [], marker='o', ms=8, color=c, label=l) for c, l in ((BLUE, 'as measured'), (AQUA, 'at equal host speed (regression)'))], loc='lower center', bbox_to_anchor=(.45, 1.0), ncols=2)
    save(fig, '04-effect.png')

    parts = (('Setup', ('setup_s',), BLUE), ('fmt, clippy, wasm, others', ('fmt_s', 'clippy_s', 'wasm_s', 'language_s', 'doctest_s', 'layers_s'), ORANGE),
             ('Compile the tests', ('test_build_s',), AQUA), ('Run the tests', ('test_run_s',), YELLOW), ('Interface audit alone', ('audit_step_s',), MAGENTA))
    bars = [('Production, exact cache', [r for r in WARM if r['created_at'] >= '2026-12-22'])] + [('A, all scenarios', [r for r in RUNS if r['arm'] == 'A'])] + [
        (f'B, {NAMES[s]}', [r for r in RUNS if r['arm'] == 'B' and r['scenario'] == s]) for s in SCENARIOS]
    fig, ax = plt.subplots(figsize=(8.6, 4))
    for i, (_, rr) in enumerate(bars):
        left = 0
        for label, keys, color in parts:
            v = np.mean([sum(num(r, k) for k in keys) for r in rr]) / 60
            ax.barh(len(bars) - 1 - i, v, left=left, height=.5, color=color, edgecolor='white', lw=1.6, label=label if i == 0 else None)
            if v > 1.9:
                ax.text(left + v / 2, len(bars) - 1 - i, f'{v:.1f}', ha='center', va='center', color='#191919', fontsize=9)
            left += v
    ax.set_yticks(range(len(bars)), [b[0] for b in reversed(bars)], color=INK)
    ax.set_xlabel('Mean minutes')
    ax.grid(axis='y', visible=False)
    ax.legend(loc='lower center', bbox_to_anchor=(.36, 1.0), ncols=3, fontsize=9)
    save(fig, '05-steps.png')


def validity():
    head('Is the lab like production?')
    a = np.array([num(r, 'job_s') / 60 for r in RUNS if r['arm'] == 'A'])
    for label, since in (('5-25 December', '2026-12-05'), ('22-25 December', '2026-12-22')):
        p = np.array([num(r, 'job_s') / 60 for r in WARM if r['created_at'] >= since])
        diff = a.mean() - p.mean()
        se = np.sqrt(a.var(ddof=1) / len(a) + p.var(ddof=1) / len(p))
        df = se ** 4 / ((a.var(ddof=1) / len(a)) ** 2 / (len(a) - 1) + (p.var(ddof=1) / len(p)) ** 2 / (len(p) - 1))
        ci90 = diff + np.array([-1, 1]) * stats.t.ppf(.95, df) * se
        print(f'  A n={len(a)} mean {a.mean():.1f} median {np.median(a):.1f} | production {label} n={len(p)} mean {p.mean():.1f} median {np.median(p):.1f} | difference {diff:.1f}, 90% interval {fmt_ci(ci90)}: equivalent within 3 min: {abs(ci90).max() < 3}')


# ---------------------------------------------------------------- hosts
def hosts():
    head('Runner speed')
    day = collections.defaultdict(list)
    P = [r for r in JOBS if r['job_conclusion'] == 'success' and num(r, 'tests') > 5000]
    speed = lambda r: num(r, 'test_run_s') / num(r, 'tests')
    for r in P:
        day[r['created_at'][:10]].append(speed(r))
    f = np.array([speed(r) / np.median(day[r['created_at'][:10]]) for r in P])
    print(f'  production n={len(f)}: p5 {np.percentile(f, 5):.2f} p95 {np.percentile(f, 95):.2f}, ratio {np.percentile(f, 95) / np.percentile(f, 5):.1f}; over 1.25x {np.mean(f > 1.25):.0%}, over 1.5x {np.sum(f > 1.5)}, over 2x {np.sum(f > 2)}; longest job {max(num(r, "job_s") for r in JOBS) / 60:.0f} min')
    others = [r for r in RUNS if r['arm'] == 'A']
    ratio = {k: num(SLOW, k) / np.median([num(r, k) for r in others]) for k in ('setup_s', 'fmt_s', 'clippy_s', 'test_build_s', 'test_run_s', 'audit_step_s', 'doctest_s', 'wasm_s', 'job_s')}
    print(f"  slow host: job {num(SLOW, 'job_s') / 60:.1f} min, host factor {SLOW['host_factor']}; steps:", ' '.join(f'{k[:-2]}={v:.1f}' for k, v in ratio.items()))
    print(f'  95% upper bound on the share of such hosts, 0 in {len(JOBS):,}: {1 - .05 ** (1 / len(JOBS)):.2%}; 1 in 80 in the lab, exact interval', ' to '.join(f'{v:.2%}' for v in stats.binomtest(1, 80).proportion_ci()))
    fig, ax = plt.subplots(1, 2, figsize=(8.6, 3.5), width_ratios=[1.25, 1])
    ax[0].hist(f, bins=np.arange(.5, 1.7, .04), color=BLUE, rwidth=.88)
    ax[0].set_title('Production: speed against the day\'s median')
    ax[0].set_xlabel('Test time per test (1 = the day\'s median; right is slower)')
    ax[0].set_ylabel('jobs')
    ks = [('setup_s', 'Setup'), ('clippy_s', 'clippy'), ('test_build_s', 'Compile tests'), ('test_run_s', 'Run tests'), ('audit_step_s', 'Audit'), ('wasm_s', 'wasm')]
    for i, (k, n) in enumerate(reversed(ks)):
        ax[1].barh(i, ratio[k], height=.5, color=ORANGE)
        ax[1].text(ratio[k] + .12, i, f'{ratio[k]:.1f}', va='center', color=INK, fontsize=9)
    ax[1].set_yticks(range(len(ks)), [n for _, n in reversed(ks)], color=INK)
    ax[1].axvline(1, color=MUTED, lw=1.5, ls=(0, (6, 4)))
    ax[1].set_xlim(0, 7.4)
    ax[1].grid(axis='y', visible=False)
    ax[1].set_title('The slow host: times the normal')
    save(fig, '06-hosts.png')


def cutoff():
    head('A cut-off for slow hosts, from the time of the fmt step')
    v = np.array([num(r, 'fmt_s') for r in JOBS])
    v = v[v > 0]
    m, slow = np.median(v), num(SLOW, 'fmt_s')
    ok = [r for r in JOBS if r['job_conclusion'] == 'success' and num(r, 'tests') > 5000 and num(r, 'fmt_s')]
    rho = stats.spearmanr([num(r, 'fmt_s') for r in ok], [num(r, 'test_run_s') / num(r, 'tests') for r in ok])[0]
    print(f'  fmt in {len(v):,} production jobs: median {m:.0f} s, p99 {np.percentile(v, 99):.0f}, longest {v.max():.0f}; slow host {slow:.0f} s; Spearman with test time per test {rho:.2f} (n={len(ok):,})')
    for c in (1.5, 2, 2.5, 3, 4, 5):
        print(f'    {c}x = {c * m:.0f} s: {np.sum(v > c * m)} normal jobs flagged, slow host found: {slow > c * m}')
    print(f'  no false alarm in {len(v):,}: at most {1 - .05 ** (1 / len(v)):.2%} with 95% confidence; one slow host found of one: at least {stats.binomtest(1, 1).proportion_ci(method="exact").low:.1%}')
    setup = np.array([num(r, 'setup_s') for r in JOBS])
    print(f"  setup is no signal: slow host {num(SLOW, 'setup_s'):.0f} s, longest normal {setup.max():.0f} s; the end of fmt comes {(num(SLOW, 'setup_s') + 20 + slow) / 60:.0f} min into the slow job")
    fig, ax = plt.subplots(figsize=(8.6, 3.2))
    x, n = np.unique(v, return_counts=True)
    ax.bar(x, n, width=.8, color=BLUE)
    ax.scatter([slow], [26], s=90, color=ORANGE, edgecolor='white', lw=2, zorder=5)
    ax.annotate('the slow host: 34 s', (slow, 26), (slow, 95), ha='center', color=INK, fontsize=9)
    ax.annotate('longest normal: 14 s', (14, 5), (14, 95), ha='center', color=INK, fontsize=9)
    ax.axvline(3 * m, color=MUTED, lw=1.5, ls=(0, (6, 4)))
    ax.text(3 * m + .4, ax.get_ylim()[1] * .9, f'cut-off: 3 times the median, {3 * m:.0f} s', color=INK, fontsize=9)
    ax.set_xlim(0, 38)
    ax.set_xlabel('Seconds of the fmt step')
    ax.set_ylabel('production jobs')
    save(fig, '12-slow-host-cutoff.png')


# ---------------------------------------------------------------- savings
def reach_class(crates):
    """The lab scenario whose reach is nearest: by the lowest layer that has to be compiled again."""
    if crates is None:
        return 'lock'
    return 'geom' if 'layout' in crates else 'engine' if 'engine' in crates else 'ui' if 'ui-egui' in crates else 'validate'


def model(total):
    head('Savings: the lab effect over production')
    reach = [None if r['changes_lockfile'] == '1' else frozenset(r['crates_reached'].split()) for r in PRS]
    mix = collections.Counter(map(reach_class, reach))
    print('  pull requests by class, fresh entry:', {k: f'{v / len(reach):.0%}' for k, v in mix.most_common()})
    push = sorted(when(r['created_at']) for r in PROD if r['event'] == 'push')
    saved = sorted((when(r['updated_at']), when(r['started_at'])) for r in JOBS if r['event'] == 'push' and r['job_conclusion'] == 'success')
    ends = [e for e, _ in saved]
    in_window = [p for p in push if p < FROM + datetime.timedelta(days=MERGED_DAYS)]
    per_push = MERGED / len(in_window)
    lag = []
    for r in WARM:
        t = when(r['started_at'])
        i = bisect.bisect_right(ends, t) - 1
        if i >= 0:
            lag.append((bisect.bisect_right(push, t) - bisect.bisect_right(push, saved[i][1])) * per_push)
    print(f'  merged pull requests the newest entry misses: median {np.median(lag):.1f} mean {np.mean(lag):.1f} p90 {np.percentile(lag, 90):.1f}; {per_push:.1f} merged per push to main')

    def stale(x):
        k = RNG.choice(lag)
        k = int(k) + (RNG.random() < k % 1)
        for j in RNG.integers(len(reach), size=k):
            if x is None or reach[j] is None:
                return None
            x = x | reach[j]
        return x
    cells = {s: (lab('A', s), lab('B', s)) for s in SCENARIOS}
    fresh, old, classes = [], [], collections.Counter()
    for _ in range(1500):
        gain = {s: RNG.choice(a, len(a)).mean() - RNG.choice(b, len(b)).mean() for s, (a, b) in cells.items()} | {'lock': 0.0}
        w = [reach[i] for i in RNG.integers(len(reach), size=400)]
        fresh.append(np.mean([gain[reach_class(x)] for x in w]))
        aged = [reach_class(stale(x)) for x in w]
        classes.update(aged)
        old.append(np.mean([gain[c] for c in aged]))
    print('  pull requests by class, aged entry:', {k: f'{v / sum(classes.values()):.0%}' for k, v in classes.most_common()})
    warm_mean = np.mean([num(r, 'job_s') for r in WARM]) / 60
    out = {}
    for name, v in (('fresh', np.array(fresh)), ('aged', np.array(old))):
        m, (lo, hi) = v.mean(), np.percentile(v, [2.5, 97.5])
        h = len(WARM) / 60
        out[name] = (m, lo, hi)
        print(f'  {name}: {m:.1f} min a run [{lo:.1f}, {hi:.1f}] = {m / warm_mean:.0%}; since 5 December {m * h:.0f} h [{lo * h:.0f}, {hi * h:.0f}] = {m * h / total:.0%} of {total:.0f} h; {m * h / DAYS:.1f} h a day')
    cold = np.median([num(r, 'job_s') for r in PASSED if r['cache'] == 'none']) / 60
    loss = cold - np.median([num(r, 'job_s') for r in WARM]) / 60
    print(f"  a run without a cache costs {loss:.1f} min more; the saving is gone when the share of such runs rises by {out['aged'][0] / (out['aged'][0] + loss):.0%} (aged) or {out['fresh'][0] / (out['fresh'][0] + loss):.0%} (fresh); today {np.mean([r['cache'] == 'none' for r in PASSED]):.1%}")

    days = sorted({r['created_at'][:10] for r in WARM})
    n = np.array([sum(r['created_at'][:10] == d for r in WARM) for d in days])
    cum = np.cumsum(n) / 60
    fig, ax = plt.subplots(figsize=(8.6, 3.9))
    x = np.arange(len(days))
    for name, color, label in (('fresh', AQUA, 'fresh entry (upper bound)'), ('aged', BLUE, 'aged entry (main estimate)')):
        m, lo, hi = out[name]
        ax.fill_between(x, cum * lo, cum * hi, color=color, alpha=.12, lw=0)
        ax.plot(x, cum * m, color=color, lw=2)
        ax.text(x[-1] + .3, cum[-1] * m, f'{cum[-1] * m:.0f} h\n{label}', va='center', color=INK, fontsize=9)
    ax.set_xticks(x, [str(int(d[8:])) for d in days])
    ax.set_xlim(0, len(days) + 5.2)
    ax.set_ylim(0)
    ax.set_xlabel('December 2026 (UTC). Bands: 95% interval')
    ax.set_title('Runner hours the proposal would have saved, cumulative')
    save(fig, '07-savings-since-5-december.png')

    q = np.linspace(0, 30, 61)
    fig, ax = plt.subplots(figsize=(8.6, 3.6))
    for name, color, label in (('fresh', AQUA, 'fresh entry'), ('aged', BLUE, 'aged entry')):
        y = out[name][0] * (1 - q / 100) - loss * q / 100
        ax.plot(q, y, color=color, lw=2)
        zero = 100 * out[name][0] / (out[name][0] + loss)
        ax.scatter([zero], [0], s=60, color=color, edgecolor='white', lw=2, zorder=5)
        ax.annotate(f'{label}: nothing saved at +{zero:.0f}', (zero, 0), (zero + .6, 1.1) if name == 'fresh' else (zero - .6, -1.6), ha='left' if name == 'fresh' else 'right', color=INK, fontsize=9)
    ax.axhline(0, color=MUTED, lw=1)
    ax.set_xlabel('More runs without a cache than today, percentage points')
    ax.set_ylabel('minutes saved per run')
    ax.set_title('How much cache loss the proposal can bear')
    save(fig, '08-break-even.png')
    return out, loss


# ---------------------------------------------------------------- the main branch
def main_branch(total):
    head('Merging into main every H hours')
    main = [r for r in JOBS if r['event'] == 'push']
    hours = np.mean([num(r, 'job_s') for r in main]) / 3600
    today = len(main) / DAYS
    print(f'  main today: {len(main)} jobs, {today:.1f} a day, mean {hours * 60:.1f} min, {sum(num(r, "job_s") for r in main) / 3600:.0f} h = {sum(num(r, "job_s") for r in main) / 3600 / total:.1%} of the CI')
    push = sorted((when(r['created_at']) - FROM).total_seconds() / 3600 for r in PROD if r['event'] == 'push')
    per_push = MERGED / sum(p < 24 * MERGED_DAYS for p in push)
    table = []
    for h in range(1, 25):
        w = collections.Counter(int(p // h) for p in push)
        size = np.array(list(w.values())) * per_push
        saved = (today - len(w) / DAYS) * hours
        wait = np.mean([(int(p // h) + 1) * h - p for p in push])
        table.append((h, len(w) / DAYS, saved, saved / (total / DAYS), wait, np.median(size), np.percentile(size, 90)))
    for r in table:
        if r[0] in (1, 2, 3, 4, 6, 8, 12, 24):
            print(f'  {r[0]:2} h: {r[1]:.1f} runs a day, saves {r[2]:.1f} h a day = {r[3]:.1%}, mean wait {r[4]:.1f} h, pull requests in a batch {r[5]:.0f} (p90 {r[6]:.0f})')
    t = np.array(table)
    sx, sy = (t[:, 4] - t[0, 4]) / (t[-1, 4] - t[0, 4]), (t[:, 3] - t[0, 3]) / (t[-1, 3] - t[0, 3])
    print('  knee of saving against wait (largest distance from the chord):', int(t[np.argmax(sy - sx), 0]), 'h')
    best = {}
    for weight in (.1, .2, .3, .4, .5, .6, .7, .8, .9):
        score = weight * t[:, 3] / t[:, 3].max() - (1 - weight) * t[:, 4] / t[:, 4].max()
        best[weight] = int(t[np.argmax(score), 0])
    print('  best interval by the weight given to saving (the rest to waiting):', best)
    fig, ax = plt.subplots(1, 2, figsize=(8.6, 3.7))
    ax[0].plot(t[:, 4], 100 * t[:, 3], color=BLUE, lw=2)
    for r in table:
        if r[0] in (1, 2, 3, 4, 6, 12, 24):
            ax[0].scatter([r[4]], [100 * r[3]], s=56, color=BLUE, edgecolor='white', lw=2, zorder=4)
            ax[0].annotate(f'{r[0]} h', (r[4], 100 * r[3]), (6, -11), textcoords='offset points', color=INK, fontsize=9)
    ax[0].set_ylim(0, 11)
    ax[0].set_xlim(0, 13.5)
    ax[0].set_title('CI time saved, % of all')
    ax[0].set_xlabel('Mean wait added to a merge, hours')
    ax[1].plot(t[:, 0], t[:, 6], color=ORANGE, lw=2)
    ax[1].plot(t[:, 0], t[:, 5], color=BLUE, lw=2)
    ax[1].text(24.4, t[-1, 6], 'largest 10%\nfrom here', va='center', fontsize=9)
    ax[1].text(24.4, t[-1, 5], 'median', va='center', fontsize=9)
    ax[1].set_xlim(0, 31)
    ax[1].set_xticks([1, 6, 12, 18, 24])
    ax[1].set_ylim(0)
    ax[1].set_title('Pull requests in one batch')
    ax[1].set_xlabel('Hours between merges into main')
    save(fig, '09-merge-interval.png')
    return next(r for r in table if r[0] == 2)[2]


def projection(total, out, two_hours):
    head('The next year, side by side (runner hours of the CI workflow)')
    a_day, warm_day = total / DAYS, len(WARM) / DAYS
    m, lo, hi = (v / 60 * warm_day for v in out['aged'])
    print(f'  today {a_day:.1f} h a day; B saves {m:.1f} [{lo:.1f}, {hi:.1f}] h a day; 2 h batches save {two_hours:.1f} h a day more')
    horizon = (30, 90, 365)
    cases = {'Steady volume': lambda d: d, 'Volume grows 10% a month': lambda d: 30 / np.log(1.1) * (1.1 ** (d / 30) - 1), 'Volume falls 10% a month': lambda d: 30 / np.log(.9) * (.9 ** (d / 30) - 1)}
    for name, days in cases.items():
        print(f'  {name}:', '; '.join(f'{d} days A {a_day * days(d):,.0f} B {(a_day - m) * days(d):,.0f} saves {m * days(d):,.0f} [{lo * days(d):,.0f}, {hi * days(d):,.0f}] h' for d in horizon))
    print('  Steady volume, B and main every 2 h:', '; '.join(f'{d} days {(a_day - m - two_hours) * d:,.0f} h, saves {(m + two_hours) * d:,.0f}' for d in horizon))
    print(f'  equivalent value at 0.012 USD a minute: today {a_day * 60 * .012:.0f} USD a day; B saves {m * 60 * .012:.1f} USD a day (nobody pays it)')
    fig, ax = plt.subplots(1, 3, figsize=(8.6, 3.5), sharey=True)
    d = np.linspace(0, 365, 100)
    for a, (name, days) in zip(ax, cases.items()):
        a.fill_between(d, (a_day - hi) * days(d) / 1000, (a_day - lo) * days(d) / 1000, color=BLUE, alpha=.12, lw=0)
        a.plot(d, a_day * days(d) / 1000, color=ORANGE, lw=2)
        a.plot(d, (a_day - m) * days(d) / 1000, color=BLUE, lw=2)
        a.set_title(name, fontsize=10)
        a.set_xticks([0, 90, 180, 270, 365])
        a.set_xlabel('days')
    ax[0].set_ylabel('thousand runner hours')
    fig.legend(handles=[plt.Line2D([], [], color=ARM[a], lw=2, label=l) for a, l in (('A', "A: today's CI"), ('B', 'B: the proposal, aged entry, 95% band'))], loc='upper center', ncols=2, bbox_to_anchor=(.5, 1.07))
    fig.tight_layout()
    fig.savefig(HERE / 'figures' / '10-projection.png', facecolor='white', bbox_inches='tight')
    plt.close(fig)


# ---------------------------------------------------------------- the 10 GB
def budget():
    head('Cache entries, GB')
    base = {'Windows ARM64 nightly': 1.997, 'Linux gate': 1.710, 'SonarCloud': 1.346, 'Printing gates': 1.219, 'Printing lint': 2.328, 'Others': .123}
    win = 2.08
    cases = [("25 December, as listed", base), ('With the Windows gate entry back', base | {'Printing gates': 1.219 + win}),
             ('Printing cache fix (#12050)', base | {'Printing gates': 1.219 + win, 'Printing lint': 0}),
             ('Proposal without the fix (#12050)', base | {'Printing gates': 1.219 + win, 'Linux gate': 3.137}),
             ('Proposal with the fix (#12050)', base | {'Printing gates': 1.219 + win, 'Printing lint': 0, 'Linux gate': 3.137}),
             ('... and no ARM64 entry', base | {'Printing gates': 1.219 + win, 'Printing lint': 0, 'Linux gate': 3.137, 'Windows ARM64 nightly': 0})]
    colors = dict(zip(('Linux gate', 'Printing gates', 'Printing lint', 'SonarCloud', 'Windows ARM64 nightly', 'Others'), (BLUE, ORANGE, AQUA, YELLOW, MAGENTA, GREEN)))
    fig, ax = plt.subplots(figsize=(8.6, 3.9))
    for i, (name, c) in enumerate(cases):
        y, left = len(cases) - 1 - i, 0
        for k, color in colors.items():
            ax.barh(y, c[k], left=left, height=.5, color=color, edgecolor='white', lw=1.6, label=k if i == 0 else None)
            left += c[k]
        ax.text(left + .12, y, f'{left:.1f}', va='center', color=INK, zorder=6, bbox={'facecolor': 'white', 'edgecolor': 'none', 'pad': 1.5})
        rolling = f'; while a run on main saves the next one: {left + c["Linux gate"]:.2f}' if 'roposal' in name or 'ARM64' in name else ''
        print(f'  {name}: {left:.2f}{rolling}')
    ax.axvline(10, color=MUTED, lw=1.5, ls=(0, (6, 4)))
    ax.text(10.12, len(cases) - .45, 'limit 10 GB', color=INK, fontsize=9)
    ax.set_yticks(range(len(cases)), [c[0] for c in reversed(cases)], color=INK)
    ax.set_xlim(0, 13.4)
    ax.set_ylim(-.5, len(cases) - .1)
    ax.grid(axis='y', visible=False)
    ax.set_xlabel('GB of cache entries')
    ax.legend(loc='lower center', bbox_to_anchor=(.33, 1.0), ncols=3, fontsize=9)
    save(fig, '11-cache-budget.png')


if __name__ == '__main__':
    (HERE / 'figures').mkdir(exist_ok=True)
    TOTAL = production()
    experiment()
    validity()
    hosts()
    cutoff()
    OUT, _ = model(TOTAL)
    projection(TOTAL, OUT, main_branch(TOTAL))
    budget()
