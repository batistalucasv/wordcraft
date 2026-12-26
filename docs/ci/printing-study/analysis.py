#!/usr/bin/env python3
"""Every number and figure of this study, from the CSV files in data/ and the first study's data.

    python3 -m venv venv && venv/bin/pip install numpy scipy matplotlib
    venv/bin/python analysis.py        # prints the numbers, writes figures/en and figures/pt-BR

The random seed is fixed, so a second run prints the same numbers.
"""
import bisect
import collections
import csv
import importlib.util
from pathlib import Path

import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
import numpy as np

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('gate_study', HERE.parent / 'pr-gate-study' / 'analysis.py')
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)          # the first study: the lab's CI runs, 1,498 pull requests and what they change
RNG = np.random.default_rng(20261226)
DRAWS, DAYS = 2000, 12                 # 14 to 25 December
TODAY, S_, R_, GREY, INK, MUTED = '#f47230', '#00b894', '#257de0', '#c9c9c9', '#191919', '#666666'


def read(name):
    with open(HERE / 'data' / name, newline='', encoding='utf-8') as f:
        return list(csv.DictReader(f))


PUSHES, WINDOWS, REPLAY = read('pull_request_pushes.csv'), read('windows_experiment.csv'), read('replay_runs.csv')
num = lambda rows, key: np.array([float(r[key]) for r in rows]) / 60
passed = lambda r: r['ci_result'] == 'success' and (not r['printing_run'] or r['win_result'] == r['mac_result'] == 'success')
DEC = [r for r in PUSHES if r['created_at'] < '2026-12-26']
LAST = [r for r in PUSHES if r['created_at'] >= '2026-12-26']
ci95 = lambda v: (np.mean(v), *np.percentile(v, [2.5, 97.5]))


# ------------------------------------------------------------ what a pull request changes
def pools(size=20000):
    """For pull requests with and without Printing: the class of the CI job with an aged cache entry, and the Windows classes."""
    prs = [(r['changes_lockfile'] == '1', set(r['crates_changed'].split()), frozenset(r['crates_reached'].split())) for r in gate.PRS]
    push = sorted(gate.when(r['created_at']) for r in gate.PROD if r['event'] == 'push')
    saved = sorted((gate.when(r['updated_at']), gate.when(r['started_at'])) for r in gate.JOBS if r['event'] == 'push' and r['job_conclusion'] == 'success')
    ends, lag = [e for e, _ in saved], []
    per_push = gate.MERGED / len([p for p in push if p < gate.FROM + gate.datetime.timedelta(days=gate.MERGED_DAYS)])
    for r in gate.WARM:
        t = gate.when(r['started_at'])
        i = bisect.bisect_right(ends, t) - 1
        if i >= 0:
            lag.append((bisect.bisect_right(push, t) - bisect.bisect_right(push, saved[i][1])) * per_push)
    win = lambda lock, reach: 'lock' if lock else 'layout' if 'layout' in reach else 'engine' if 'engine' in reach else 'ui'
    starts = [p for p in prs if p[0] or p[1] & {'ui-egui', 'wordcraft', 'web'}]
    others = [p for p in prs if not (p[0] or p[1] & {'ui-egui', 'wordcraft', 'web'})]
    out = {}
    for name, group in (('printing', starts), ('none', others)):
        rows = []
        for i in RNG.integers(len(group), size=size):
            lock, _, reach = group[i]
            k = RNG.choice(lag)
            missed = [prs[j] for j in RNG.integers(len(prs), size=int(k) + (RNG.random() < k % 1))]
            aged_lock, aged = lock or any(m[0] for m in missed), reach.union(*(m[2] for m in missed))
            own = win(lock, reach)
            rows.append((gate.reach_class(None if aged_lock else aged), own, own if aged_lock else win(False, aged), aged_lock))
        out[name] = rows
    print(f"pull requests that start Printing: {len(starts)} of {len(prs)} ({len(starts) / len(prs):.0%}) by files; "
          f"Windows classes {dict((k, f'{v / size:.0%}') for k, v in collections.Counter(r[1] for r in out['printing']).most_common())}")
    for name in out:
        print(f'  CI classes, aged entry, {name}:', {k: f'{v / size:.0%}' for k, v in collections.Counter(r[0] for r in out[name]).most_common()})
    return out


# ------------------------------------------------------------ the model
def simulate():
    group = {'printing': [r for r in DEC if passed(r) and r['printing_run']], 'none': [r for r in DEC if passed(r) and not r['printing_run']]}
    pool = pools()
    cells = {s: (np.array(gate.lab('A', s)), np.array(gate.lab('B', s))) for s in gate.SCENARIOS}
    print('CI saving by class:', {s: f'{1 - b.mean() / a.mean():.0%}' for s, (a, b) in cells.items()})
    exp = {a: {s: num([r for r in WINDOWS if r['arm'] == a and r['scenario'] == s], 'job_s') for s in ('ui', 'engine', 'layout')} for a in 'ASR'}
    keep = collections.defaultdict(list)
    for g, rows in group.items():
        ci, cic = num(rows, 'ci_s'), np.array([r['ci_cache'] == 'none' for r in rows])
        P = g == 'printing'
        win, winc = (num(rows, 'win_s'), np.array([r['win_cache'] == 'none' for r in rows])) if P else (np.zeros(len(rows)), np.zeros(len(rows), bool))
        mac, macc = (num(rows, 'mac_s'), np.array([r['mac_cache'] == 'none' for r in rows])) if P else (np.zeros(len(rows)), np.zeros(len(rows), bool))
        cls = np.array(pool[g], dtype=object)
        for d in range(DRAWS):
            i = RNG.integers(len(rows), size=len(rows)) if d else np.arange(len(rows))
            c = cls[RNG.integers(len(cls), size=len(rows))]
            frac = {s: RNG.choice(b, len(b)).mean() / RNG.choice(a, len(a)).mean() for s, (a, b) in cells.items()} | {'lock': 1.0}
            block = {s: RNG.integers(15, size=15) for s in exp['A']}
            ratio = {a: {s: exp[a][s][block[s]].mean() / exp['A'][s][block[s]].mean() for s in block} | {'lock': 1.0} for a in 'SR'}
            f_ci = np.array([frac[x] for x in c[:, 0]])
            f_s = np.array([ratio['S'][x] for x in c[:, 1]])
            f_r = np.array([ratio['S'][own] if late and own != 'lock' else ratio['R'][aged] if own != 'lock' else 1.0 for _, own, aged, late in c])
            C, W, M, cc, wc, mc = ci[i], win[i], mac[i], cic[i], winc[i], macc[i]
            warm = lambda v, cold: np.where(cold, RNG.choice(v[~cold], len(v)), v) if cold.any() else v
            cw, ww, mw = warm(C, cc), warm(W, wc), warm(M, mc)
            sit = {                                            # a run without a cache gets no other saving
                'real': (C, W, M), 'space': (cw, ww, mw),
                'ci': (np.where(cc, C, C * f_ci), W, M),
                's': (np.where(cc, C, C * f_ci), np.where(wc, W, W * f_s), M), 'r': (np.where(cc, C, C * f_ci), np.where(wc, W, W * f_r), M),
                'space+ci': (cw * f_ci, ww, mw), 'space+s': (cw * f_ci, ww * f_s, mw), 'space+r': (cw * f_ci, ww * f_r, mw)}
            for name, (x, y, z) in sit.items():
                w = np.maximum(np.maximum(x, y), z)
                keep[g, name, 'wait'].append(w.mean())
                keep[g, name, 'median'].append(np.median(w))
                keep[g, name, 'machine'].append((x + y + z).mean())
                keep[g, name, 'ci'].append(x.mean()); keep[g, name, 'win'].append(y.mean()); keep[g, name, 'mac'].append(z.mean())
                if P:
                    keep[g, name, 'macdecides'].append(np.mean((z >= y) & (z >= x)))
                    keep[g, name, 'windecides'].append(np.mean((y > z) & (y >= x)))
                    keep[g, name, 'cidecides'].append(np.mean((x > z) & (x > y)))
                    if d < 60:
                        keep[g, name, 'dist'].append(w)
    return group, {k: np.array(v) if k[2] != 'dist' else np.concatenate(v) for k, v in keep.items()}


GROUP, K = simulate()
N = {g: len(v) / DAYS for g, v in GROUP.items()}
SITS = ('real', 'space', 'ci', 's', 'r', 'space+ci', 'space+s', 'space+r')
print('\npushes that passed everything, a day:', {g: f'{v:.1f}' for g, v in N.items()}, {g: len(v) for g, v in GROUP.items()})
for g in ('printing', 'none'):
    print(f'\n{g}: mean wait, median, less wait (95%), CI / Windows / macOS mean, machine minutes')
    for s in SITS:
        if g == 'none' and s in ('s', 'r', 'space+s', 'space+r'):
            continue
        w, less = K[g, s, 'wait'], K[g, 'real', 'wait'] - K[g, s, 'wait']
        print(f"  {s:9} {w.mean():5.1f} med {K[g, s, 'median'].mean():5.1f} | less {ci95(less)[0]:4.1f} ({ci95(less)[1]:.1f} to {ci95(less)[2]:.1f}) {less.mean() / K[g, 'real', 'wait'].mean():.0%} | "
              f"{K[g, s, 'ci'].mean():.1f} / {K[g, s, 'win'].mean():.1f} / {K[g, s, 'mac'].mean():.1f} | machine {K[g, s, 'machine'].mean():.1f}" + (f" | macOS last {K[g, s, 'macdecides'].mean():.0%}" if g == 'printing' else ''))
print('\nhours a day over all pull requests: wait saved, machine time saved')
DAY = {}
for s in ('space', 'ci', 's', 'r', 'space+ci', 'space+s', 'space+r'):
    for kind in ('wait', 'machine'):
        other = 'space' if s == 'space' else 'space+ci' if s.startswith('space') else 'ci'
        DAY[s, kind] = (N['printing'] * (K['printing', 'real', kind] - K['printing', s, kind]) + N['none'] * (K['none', 'real', kind] - K['none', other, kind])) / 60
    print(f"  {s:9} wait {ci95(DAY[s, 'wait'])[0]:5.1f} ({ci95(DAY[s, 'wait'])[1]:.1f} to {ci95(DAY[s, 'wait'])[2]:.1f})   machine {ci95(DAY[s, 'machine'])[0]:5.1f} ({ci95(DAY[s, 'machine'])[1]:.1f} to {ci95(DAY[s, 'machine'])[2]:.1f})")

P = GROUP['printing']
W, M, C = num(P, 'win_s'), num(P, 'mac_s'), num(P, 'ci_s')
hot = np.array(['none' not in (r['win_cache'], r['mac_cache']) for r in P])
wait = np.maximum(np.maximum(W, M), C)
print(f"\nlast to end: Windows {np.mean(wait == W):.0%} macOS {np.mean((wait == M) & (wait != W)):.0%} CI {np.mean((wait == C) & (wait != W) & (wait != M)):.0%}; no cache on Windows {np.mean([r['win_cache'] == 'none' for r in P]):.0%}, macOS {np.mean([r['mac_cache'] == 'none' for r in P]):.0%}, either {np.mean(~hot):.0%}: wait {wait[~hot].mean():.1f} against {wait[hot].mean():.1f}")
timeouts = [r for r in DEC if r['printing_run'] and r['win_result'] == 'cancelled' and float(r['win_s'] or 0) > 89 * 60]
print(f'Windows jobs cancelled at the 90-minute limit, not counted above: {len(timeouts)}')
warm_rule = [r for r in P if r['win_cache'] == r['mac_cache'] == 'restored']
new = [r for r in LAST if passed(r) and r['printing_run']]
off = [r for r in LAST if passed(r) and not r['printing_run']]
nw = np.maximum(np.maximum(num(new, 'win_s'), num(new, 'mac_s')), num(new, 'ci_s'))
print(f"26 December: with Printing n={len(new)} CI {num(new, 'ci_s').mean():.1f} Windows {num(new, 'win_s').mean():.1f} macOS {num(new, 'mac_s').mean():.1f} wait {nw.mean():.1f}; no cache: Windows {sum(r['win_cache'] == 'none' for r in new)}, macOS {sum(r['mac_cache'] == 'none' for r in new)}; without Printing n={len(off)} CI {num(off, 'ci_s').mean():.1f}")
print('\nreplay, all rounds so far (mean min, n):')
for a in 'SR':
    print(' ', a, {f'{w} {e}': (round(float(np.mean(v)), 1), len(v)) for w in ('CI', 'Printing') for e in ('pull_request', 'push') for v in [num([r for r in REPLAY if r['arm'] == a and r['workflow'] == w and r['event'] == e and r['cache'] == 'restored'], 'job_s')]})
print('experiment:', {a: (round(float(num([r for r in WINDOWS if r['arm'] == a], 'job_s').mean()), 1), {k: round(float(np.median([float(r[k]) for r in WINDOWS if r['arm'] == a])) / (60 if k.endswith('_s') else 1), 1) for k in ('build1_s', 'build2_s', 'test_run_s', 'crates_compiled')}) for a in 'ASR'})

# ------------------------------------------------------------ the rule fixed before the experiment
MIX = {'ui': 40 / 83, 'engine': 23 / 83, 'layout': 20 / 83}          # real pull requests that start Printing, without Cargo.lock ones
CELL = {a: {s: num([r for r in WINDOWS if r['arm'] == a and r['scenario'] == s], 'job_s') for s in MIX} for a in 'ASR'}
mixed = lambda a, block: sum(w * CELL[a][s][block[s]].mean() for s, w in MIX.items())
every = {s: np.arange(15) for s in MIX}
print('\nWindows experiment, weighted by real pull requests:', {a: round(float(mixed(a, every)), 1) for a in 'ASR'})
for name, rows in (('both caches, exact entry (as the rule was fixed)', warm_rule), ('both caches, an older entry too', [r for r in P if 'none' not in (r['win_cache'], r['mac_cache'])])):
    RW, RM = num(rows, 'win_s'), num(rows, 'mac_s')
    gain = lambda a, block, i: (np.maximum(RW, RM) - np.maximum(RW * mixed(a, block) / mixed('A', block), RM))[i].mean()
    print(f'  {name}: {len(rows)} pull requests')
    for a in 'SR':
        v = [gain(a, {s: RNG.integers(15, size=15) for s in MIX}, RNG.integers(len(RW), size=len(RW))) for _ in range(DRAWS)]
        print(f'    {a}: {gain(a, every, slice(None)):.1f} min less wait for Printing ({np.percentile(v, 2.5):.1f} to {np.percentile(v, 97.5):.1f})')

SONAR = [r for r in read('sonar_26_december.csv') if r['full'] == '1']
with_, without = (num([r for r in SONAR if r['build_cache'] == c], 'build_s') for c in ('restored', 'none'))
print(f"\nSonarCloud, 21 hours of 26 December: {len(SONAR)} full runs; build {with_.mean():.1f} min with its cache (n={len(with_)}), {without.mean():.1f} without (n={len(without)}): "
      f"{len(SONAR) * 24 / 21:.0f} runs a day x {without.mean() - with_.mean():.1f} min = {len(SONAR) * 24 / 21 * (without.mean() - with_.mean()) / 60:.0f} machine hours a day")

# ------------------------------------------------------------ figures, in both languages
ENTRIES = {   # GB: production on 26 December, the lab's entries, and PR #12089's
    'gate': (1.71, 3.14, 3.14, 3.14), 'win': (2.08, 1.84, 2.50, 2.50), 'mac': (1.22, 1.22, 1.22, 1.22), 'sonar': (1.35, 1.35, 1.35, 0), 'arm': (2.00, 0, 0, 0), 'bsd': (1.00, 0, 0, 0), 'apt': (.12, .12, .12, .12)}
L10N = {
 'en': dict(dir='en', real='Today (what happened)', s='S', r='R', min='minutes', h='hours a day',
   f1='How long a pull request waits, on average', f1a='Without Printing: only the Linux CI', f1b='With Printing: the slowest of three', rows1=('Today', 'New CI, same cache losses', 'New CI, no cache losses'), rows2=('Today', 'New CI only', 'S, same cache losses', 'R, same cache losses', 'S, no cache losses', 'R, no cache losses'),
   f2='A lost cache is what makes a day slow', f2a='Mean wait of pull requests with Printing, minutes', f2b='Of them, without a cache on Windows or macOS', dec='December 2026', last='26: after the Windows cache came back',
   f3='Where the hours come from: waiting saved a day, all pull requests', steps=('Caches no\nlonger lost', 'New CI', 'S: Windows\nbuilds once', 'R: Windows keeps\nour crates', 'Total'), partial='S package',
   f4='Printing pull requests that are ready after…', f4x='minutes', f4y='share of pull requests',
   f5='The three jobs, and what the pull request waits for', jobs=('CI (Linux)', 'Printing Windows', 'Printing macOS'), waitl='wait', cols=('Today', 'S, no losses', 'R, no losses'), f6='Which job ends last',
   f7='Windows experiment: 135 runs, same change for all three', sc=('interface only', 'interface + engine', 'interface + layout'), arms=('Today', 'S', 'R'),
   f8='Cache space at rest, and while the CI entry is replaced', ent=('CI (Linux)', 'Printing Windows', 'Printing macOS', 'SonarCloud', 'Windows ARM64', 'FreeBSD', 'Linux packages'), sets=('Today', 'S', 'R', 'R without the\nSonar entry'), lim="GitHub's limit: 10 GB", peak='for about a minute: '),
 'pt': dict(dir='pt-BR', real='Hoje (o que aconteceu)', s='S', r='R', min='minutos', h='horas por dia',
   f1='Quanto uma PR espera, em média', f1a='Sem Printing: só o CI no Linux', f1b='Com Printing: o mais lento dos três', rows1=('Hoje', 'CI novo, com as mesmas perdas de cache', 'CI novo, sem perder cache'), rows2=('Hoje', 'Só o CI novo', 'S, com as mesmas perdas de cache', 'R, com as mesmas perdas de cache', 'S, sem perder cache', 'R, sem perder cache'),
   f2='O que deixa um dia lento é perder o cache', f2a='Espera média das PRs com Printing, em minutos', f2b='Quantas delas ficaram sem cache no Windows ou no Mac', dec='dezembro de 2026', last='26: depois que o cache do Windows voltou',
   f3='De onde vêm as horas: espera economizada por dia, todas as PRs', steps=('Parar de\nperder cache', 'CI novo', 'S: Windows\ncompila uma vez', 'R: Windows guarda\nos nossos crates', 'Total'), partial='pacote S',
   f4='PRs com Printing que ficam prontas em até…', f4x='minutos', f4y='parte das PRs',
   f5='Os três testes, e quanto a PR espera', jobs=('CI (Linux)', 'Printing Windows', 'Printing Mac'), waitl='espera', cols=('Hoje', 'S, sem perdas', 'R, sem perdas'), f6='Qual teste termina por último',
   f7='Experimento no Windows: 135 rodadas, a mesma mudança nas três', sc=('só interface', 'interface + engine', 'interface + layout'), arms=('Hoje', 'S', 'R'),
   f8='Espaço de cache parado, e durante a troca do cache do CI', ent=('CI (Linux)', 'Printing Windows', 'Printing Mac', 'SonarCloud', 'Windows ARM64', 'FreeBSD', 'Pacotes do Linux'), sets=('Hoje', 'S', 'R', 'R sem o cache\ndo Sonar'), lim='Limite do GitHub: 10 GB', peak='por cerca de 1 min: ')}
CI_C, WIN_C, MAC_C = '#7a5cc9', '#c98500', '#d6568c'


def figures(t):
    comma = (lambda v, d=1: f'{v:.{d}f}'.replace('.', ',')) if t['dir'] == 'pt-BR' else (lambda v, d=1: f'{v:.{d}f}')

    def save(fig, name):
        fig.savefig(HERE / 'figures' / t['dir'] / name, facecolor='white', bbox_inches='tight', pad_inches=.15)
        plt.close(fig)

    def title(fig, text):
        fig.suptitle(text, x=.01, y=1.0, ha='left', fontsize=13, fontweight='bold', color=INK)
    # 1
    fig, (a, b) = plt.subplots(2, 1, figsize=(8.6, 5.3), gridspec_kw={'height_ratios': [3, 6], 'hspace': .42}, sharex=True)
    for ax, g, names, sits, cols, sub in ((a, 'none', t['rows1'], ('real', 'ci', 'space+ci'), (TODAY, CI_C, CI_C), t['f1a']), (b, 'printing', t['rows2'], ('real', 'ci', 's', 'r', 'space+s', 'space+r'), (TODAY, GREY, S_, R_, S_, R_), t['f1b'])):
        for y, (n, s, c) in enumerate(zip(names, sits, cols)):
            m, lo, hi = ci95(K[g, s, 'wait'])
            ax.barh(y, m, .62, color=c)
            ax.plot([lo, hi], [y, y], color=INK, lw=1.4)
            ax.text(max(hi, m) + .6, y, comma(m), va='center', fontweight='bold', color=INK)
        ax.set_yticks(range(len(names)), names, color=INK); ax.invert_yaxis(); ax.grid(axis='y', visible=False); ax.set_xlim(0, 47); ax.set_title(sub, fontsize=10.5)
    b.set_xlabel(t['min']); title(fig, t['f1']); save(fig, '1-wait.png')
    # 2
    days = sorted({r['created_at'][:10] for r in PUSHES})
    per = {d: [r for r in PUSHES if r['created_at'][:10] == d and passed(r) and r['printing_run']] for d in days}
    fig, (a, b) = plt.subplots(2, 1, figsize=(8.6, 4.6), sharex=True, gridspec_kw={'hspace': .38})
    x = np.arange(len(days))
    w = [np.maximum(np.maximum(num(v, 'win_s'), num(v, 'mac_s')), num(v, 'ci_s')).mean() for v in per.values()]
    q = [100 * np.mean([r['win_cache'] == 'none' or r['mac_cache'] == 'none' for r in v]) for v in per.values()]
    for ax, v, c, sub in ((a, w, TODAY, t['f2a']), (b, q, WIN_C, t['f2b'])):
        ax.bar(x, v, .66, color=c); ax.set_title(sub, fontsize=10.5); ax.grid(axis='x', visible=False)
        for i, z in enumerate(v):
            ax.text(i, z + max(v) * .02, f'{z:.0f}' + ('%' if ax is b else ''), ha='center', fontsize=9, color=INK)
        ax.set_ylim(0, max(v) * 1.16)
    b.set_xticks(x, [str(int(d[8:])) for d in days]); b.set_xlabel(f"{t['dec']}. {t['last']}"); title(fig, t['f2']); save(fig, '2-days.png')
    # 3
    parts = [DAY['space', 'wait'].mean(), (DAY['space+ci', 'wait'] - DAY['space', 'wait']).mean(), (DAY['space+s', 'wait'] - DAY['space+ci', 'wait']).mean(), (DAY['space+r', 'wait'] - DAY['space+s', 'wait']).mean()]
    fig, ax = plt.subplots(figsize=(8.6, 3.9)); at = 0
    for i, (v, c) in enumerate(zip(parts, (WIN_C, CI_C, S_, R_))):
        ax.bar(i, v, .62, bottom=at, color=c); ax.text(i, at + v + .25, '+' + comma(v), ha='center', fontweight='bold', color=INK)
        ax.plot([i + .31, i + .69], [at + v] * 2, color=MUTED, lw=1); at += v
    ax.bar(4, at, .62, color=MUTED); ax.text(4, at + .25, comma(at), ha='center', fontweight='bold', color=INK)
    ax.set_xticks(range(5), t['steps'], color=INK); ax.set_ylabel(t['h']); ax.set_ylim(0, at * 1.15); ax.grid(axis='x', visible=False); title(fig, t['f3']); save(fig, '3-hours.png')
    # 4
    fig, ax = plt.subplots(figsize=(8.6, 3.9)); grid = np.linspace(12, 90, 400)
    for s, c, n, yy in (('real', TODAY, t['real'], .50), ('space+s', S_, t['cols'][1], .62), ('space+r', R_, t['cols'][2], .80)):
        v = np.sort(K['printing', s, 'dist']); y = np.searchsorted(v, grid, side='right') / len(v) * 100
        ax.plot(grid, y, color=c, lw=2.2, label=n)
    ax.axhline(50, color=MUTED, lw=.8, ls=(0, (3, 3))); ax.legend(loc='lower right'); ax.set_xlabel(t['f4x']); ax.set_ylabel(t['f4y']); ax.yaxis.set_major_formatter(lambda v, _: f'{v:.0f}%'); ax.set_ylim(0, 101); ax.set_xlim(12, 90)
    title(fig, t['f4']); save(fig, '4-ready.png')
    # 5
    fig, (a, b) = plt.subplots(1, 2, figsize=(9.6, 3.9), gridspec_kw={'width_ratios': [1.35, 1], 'wspace': .28}); three = ('real', 'space+s', 'space+r')
    for i, s in enumerate(three):
        for k, (key, c) in enumerate((('ci', CI_C), ('win', WIN_C), ('mac', MAC_C))):
            v = K['printing', s, key].mean(); a.bar(i + (k - 1) * .25, v, .23, color=c, label=t['jobs'][k] if i == 0 else None); a.text(i + (k - 1) * .25, v - 1.8, f'{v:.0f}', ha='center', fontsize=9, color='white', fontweight='bold')
        w = K['printing', s, 'wait'].mean(); a.plot([i - .4, i + .4], [w, w], color=INK, lw=2); a.text(i, w + .8, f"{t['waitl']} {comma(w)}", ha='center', fontweight='bold', color=INK)
        left = 0
        for key, c in (('cidecides', CI_C), ('windecides', WIN_C), ('macdecides', MAC_C)):
            v = 100 * K['printing', s, key].mean(); b.bar(i, v, .6, bottom=left, color=c, edgecolor='white', lw=2); b.text(i, left + v / 2, f'{v:.0f}%', ha='center', va='center', color='white', fontweight='bold', fontsize=9); left += v
    a.set_xticks(range(3), t['cols'], color=INK); b.set_xticks(range(3), t['cols'], color=INK, fontsize=9); a.set_ylabel(t['min']); a.set_ylim(0, 54); a.legend(ncols=3, loc='upper left', fontsize=8.5, columnspacing=1); b.set_yticks([]); b.set_ylim(0, 100); b.set_title(t['f6'])
    for ax in (a, b):
        ax.grid(axis='x', visible=False)
    title(fig, t['f5']); save(fig, '5-jobs.png')
    # 6
    fig, ax = plt.subplots(figsize=(8.6, 3.9)); jit = np.random.default_rng(3)
    for i, sc in enumerate(('ui', 'engine', 'layout')):
        for k, (arm, c) in enumerate(zip('ASR', (TODAY, S_, R_))):
            v = num([r for r in WINDOWS if r['arm'] == arm and r['scenario'] == sc], 'job_s'); x0 = i + (k - 1) * .27
            ax.scatter(x0 + jit.uniform(-.07, .07, len(v)), v, s=20, color=c, alpha=.5, lw=0, label=t['arms'][k] if i == 0 else None)
            ax.plot([x0 - .1, x0 + .1], [v.mean()] * 2, color=INK, lw=2.4); ax.text(x0 + .115, v.mean(), comma(v.mean()), va='center', fontsize=8.5, color=INK, bbox=dict(facecolor='white', edgecolor='none', alpha=.8, pad=.8))
    ax.set_xticks(range(3), t['sc'], color=INK); ax.set_ylabel(t['min']); ax.set_ylim(10, 41); ax.legend(ncols=3, loc='upper right'); ax.grid(axis='x', visible=False); title(fig, t['f7']); save(fig, '6-windows.png')
    # 7
    fig, ax = plt.subplots(figsize=(8.6, 3.7)); cols = (CI_C, WIN_C, MAC_C, '#4a90a4', '#a0522d', '#8a9a5b', '#9a9a9a')
    for i in range(4):
        left = 0
        for (key, v), c, n in zip(ENTRIES.items(), cols, t['ent']):
            if v[i]:
                ax.barh(i, v[i], .58, left=left, color=c, edgecolor='white', lw=1.5, label=n if i == 0 else None)
                if v[i] > .9:
                    ax.text(left + v[i] / 2, i, comma(v[i], 2), ha='center', va='center', color='white', fontsize=8.5)
                left += v[i]
        ax.text(left - .02 if i == 0 else left + .08, i - (.42 if i == 0 else .14), comma(left), va='center', ha='right' if i == 0 else 'left', fontweight='bold', color=INK)
        if i:
            ax.plot([left, left + ENTRIES['gate'][i]], [i + .2] * 2, color=INK, lw=1.2, ls=(0, (2, 2))); ax.scatter([left + ENTRIES['gate'][i]], [i + .2], s=22, color=INK, zorder=5); ax.text(left + ENTRIES['gate'][i] + .12, i + .2, t['peak'] + comma(left + ENTRIES['gate'][i]), va='center', fontsize=8.5, color=INK)
    ax.axvline(10, color='#c0392b', lw=1.6); ax.text(10.08, -.52, t['lim'], color='#c0392b', fontsize=9, va='center')
    ax.set_yticks(range(4), t['sets'], color=INK); ax.set_ylim(3.6, -.75); ax.set_xlim(0, 14.6); ax.set_xlabel('GB'); ax.grid(axis='y', visible=False); ax.legend(ncols=4, loc='upper center', bbox_to_anchor=(.48, -.17), fontsize=8.5); title(fig, t['f8']); save(fig, '7-cache.png')
    return parts


for lang in ('en', 'pt'):
    parts = figures(L10N[lang])
print('hours a day by step: caches, CI, S, R:', [round(float(v), 1) for v in parts])
for s in ('real', 'space+s', 'space+r'):
    print(s, 'last to end: CI {:.0%} Windows {:.0%} macOS {:.0%}'.format(*(K['printing', s, k].mean() for k in ('cidecides', 'windecides', 'macdecides'))), '; ready within 30 min', f"{np.mean(K['printing', s, 'dist'] <= 30):.0%}")
print('GB at rest:', [round(sum(v[i] for v in ENTRIES.values()), 2) for i in range(4)])
