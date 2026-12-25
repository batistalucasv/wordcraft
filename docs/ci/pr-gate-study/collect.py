#!/usr/bin/env python3
"""Reads the times of `cargo xtask ci`'s steps from the logs of finished gate jobs, as JSON lines.

    python3 collect.py OWNER/REPO --since 2026-12-05 --until 2026-12-25 [--branch PREFIX] [--limit N] > runs.jsonl

Needs the GitHub CLI, signed in. It only reads. Two API calls a run, one every `--pace` seconds: the limit is
5,000 calls an hour, and the `rate_limit` endpoint did not show the real count during the study, so the
script reads the headers of a response instead. Logs are kept by GitHub for 90 days.
"""
import argparse
import datetime
import json
import re
import subprocess
import sys
import time


def seconds(stamp):
    return datetime.datetime.fromisoformat(stamp[:19] + '+00:00').timestamp()


def phases(log):
    """Seconds of each step (`=== ci: name ===` opens one), the tests, and what the cache restore found."""
    out, step, start = {}, None, 0
    for raw in log.splitlines():
        line = re.sub(r'\x1b\[[0-9;]*m', '', raw.lstrip('\ufeff'))
        if not re.match(r'\d{4}-\d\d-\d\dT', line):
            continue
        now, text = seconds(line), line.partition(' ')[2]
        opened = re.match(r'=== ci: (\S+) ===', text)
        if opened or 'CI summary:' in text:
            if step:
                out[step] = out.get(step, 0) + now - start
            step, start = opened[1] if opened else None, now
        ran = re.search(r'Summary \[\s*([\d.]+)s\]\s+(\d+)(?:/\d+)? tests? run: \d+ passed', text)
        if ran and step == 'test':
            out['test_run'], out['tests'] = float(ran[1]), int(ran[2])
        if step and re.match(r'\s*(Compiling|Checking) ', text):
            out['crates_' + step] = out.get('crates_' + step, 0) + 1
        if 'No cache found' in text:
            out['cache'] = 'none'
        elif 'Restored from cache key' in text:
            out['cache'] = 'full' if 'full match: true' in text else 'partial'
    if 'test' in out and 'test_run' in out:
        out['test_build'] = out['test'] - out['test_run']
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('repo')
    parser.add_argument('--since', required=True)
    parser.add_argument('--until', required=True)
    parser.add_argument('--branch', default='', help='only runs whose branch starts with this')
    parser.add_argument('--limit', type=int, default=0)
    parser.add_argument('--pace', type=float, default=3.0, help='seconds between two calls')
    parser.add_argument('--reserve', type=int, default=700, help='calls an hour left for other uses')
    args = parser.parse_args()
    calls = 0

    def gh(*path):
        return subprocess.run(['gh', 'api', *path], capture_output=True, text=True, encoding='utf-8', errors='replace')

    def api(path):
        nonlocal calls
        if calls % 40 == 0:
            head = dict(l.lower().split(': ', 1) for l in gh('-i', 'user').stdout.splitlines() if ': ' in l)
            if int(head.get('x-ratelimit-remaining', '5000')) <= args.reserve:
                time.sleep(max(0, int(head['x-ratelimit-reset']) - time.time()) + 20)
        calls += 1
        time.sleep(args.pace)
        answer = gh('--allow-escape-sequences', f'repos/{args.repo}/{path}')
        return answer.stdout if answer.returncode == 0 else None

    day, last, done = datetime.date.fromisoformat(args.since), datetime.date.fromisoformat(args.until), 0
    while day <= last:
        page = 1
        while True:
            found = json.loads(api(f'actions/workflows/ci.yml/runs?per_page=100&page={page}&created={day}') or '{}').get('workflow_runs', [])
            for run in found:
                if run['status'] != 'completed' or run['conclusion'] == 'action_required' or not (run['head_branch'] or '').startswith(args.branch):
                    continue
                row = {k: run[k] for k in ('id', 'event', 'conclusion', 'created_at', 'run_started_at', 'updated_at')}
                jobs = json.loads(api(f"actions/runs/{run['id']}/jobs?per_page=100") or '{}').get('jobs', [])
                gate = [j for j in jobs if 'gate (ubuntu' in j['name'] and j['conclusion'] not in (None, 'skipped') and j['completed_at']]
                if gate:
                    job = gate[-1]
                    row |= {'job_id': job['id'], 'job_conclusion': job['conclusion'], 'queue': seconds(job['started_at']) - seconds(job['created_at']),
                            'job': seconds(job['completed_at']) - seconds(job['started_at'])}
                    row |= phases(api(f"actions/jobs/{job['id']}/logs") or '')
                print(json.dumps(row), flush=True)
                done += 1
                if args.limit and done >= args.limit:
                    return
            if len(found) < 100:
                break
            page += 1
        day += datetime.timedelta(days=1)


if __name__ == '__main__':
    sys.exit(main())
