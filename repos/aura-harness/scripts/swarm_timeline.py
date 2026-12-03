#!/usr/bin/env python3
"""Summarise the swarm journal, `AURA_HOME/logs/swarm.jsonl*` (read only).

Prints, for the records in the window: the app's starts and stalls, each
agent's turns (how many, what started them, how they ended, how long they
ran), the notices and inbox messages delivered, what the merge queues took
in, landed and failed and how long entries waited, the changes made to them
by hand, the runners' state changes and errors, and the heartbeat's trend
(members working, entries waiting, the loop's load) once per `--every`.
`docs/swarm-journal.md` describes the records.

    scripts/swarm_timeline.py --since 8h
    scripts/swarm_timeline.py --since 2026-12-03T00:00 --until 2026-12-03T09:00
    scripts/swarm_timeline.py --logs /tmp/logs --json > summary.json
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from collections import Counter, defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import Path


def parse_when(text: str | None) -> datetime | None:
    """`8h`, `90m`, `2d` ago, or an ISO time (UTC when it names no zone)."""
    if not text:
        return None
    match = re.fullmatch(r"(\d+)([smhd])", text)
    if match:
        unit = {"s": "seconds", "m": "minutes", "h": "hours", "d": "days"}[match[2]]
        return datetime.now(timezone.utc) - timedelta(**{unit: int(match[1])})
    when = datetime.fromisoformat(text.replace("Z", "+00:00"))
    return when if when.tzinfo else when.replace(tzinfo=timezone.utc)


def at(record: dict) -> datetime:
    return datetime.fromisoformat(record["at"].replace("Z", "+00:00"))


def read(logs: Path, since: datetime | None, until: datetime | None) -> list[dict]:
    """The journal's records in the window, oldest first."""
    files = sorted(logs.glob("swarm.jsonl*"), key=lambda p: -int(p.suffix[1:]) if p.suffix[1:].isdigit() else 0)
    out = []
    for path in files:
        with path.open(encoding="utf-8", errors="replace") as lines:
            for line in lines:
                try:
                    record = json.loads(line)
                    when = at(record)
                except (ValueError, KeyError):
                    continue
                if (since and when < since) or (until and when > until):
                    continue
                out.append(record)
    out.sort(key=at)
    return out


def pct(values: list[float], q: float) -> float | None:
    if not values:
        return None
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * q))]


def stalled(queue: dict) -> bool:
    """Entries wait, none runs, and nothing finished for half an hour: a
    runner that answers its polls but lands nothing looks like this."""
    last = queue.get("last_finished") or {}
    quiet = last.get("ago_s") is None or last["ago_s"] >= 1800
    return bool(queue.get("queued")) and not queue.get("running") and quiet


def summarise(records: list[dict], every: timedelta) -> dict:
    by = defaultdict(list)
    for record in records:
        by[record["event"]].append(record)

    agents: dict[str, dict] = {}
    for record in by["turn_start"] + by["turn_end"]:
        key = record.get("name") or record.get("agent")
        agent = agents.setdefault(key, {
            "coordinator": record.get("coordinator", False), "turns": 0, "causes": Counter(),
            "outcomes": Counter(), "ran_s": [], "whys": Counter(),
        })
        if record["event"] == "turn_start":
            agent["turns"] += 1
            agent["causes"][record.get("cause")] += 1
        else:
            agent["outcomes"][record.get("outcome")] += 1
            if record.get("ran_s") is not None:
                agent["ran_s"].append(record["ran_s"])
            if record.get("outcome") in ("failed", "held", "lost") and record.get("why"):
                agent["whys"][record["why"][:120]] += 1
    turns = sorted(
        ({
            "agent": key, "coordinator": a["coordinator"], "turns": a["turns"],
            "causes": dict(a["causes"]), "outcomes": dict(a["outcomes"]),
            "ran_total_min": round(sum(a["ran_s"]) / 60, 1), "ran_p50_s": pct(a["ran_s"], 0.5),
            "ran_max_s": max(a["ran_s"], default=None), "top_troubles": a["whys"].most_common(3),
        } for key, a in agents.items()),
        key=lambda a: (not a["coordinator"], -a["turns"]),
    )

    told = Counter()
    topics = Counter()
    for record in by["notice"] + by["inbox"]:
        kind = record.get("kind") or "notice"
        told[(record.get("name"), kind, record.get("starts_turn"))] += 1
        if record.get("topic"):
            topics[record["topic"]] += 1

    finished = by["queue_finished"]
    waits = [r["waited_s"] for r in finished if r.get("waited_s") is not None]
    runs = [r["ran_s"] for r in finished if r.get("ran_s") is not None]
    branches = Counter(r.get("branch") for r in by["queue_enqueued"])
    queue = {
        "opened": [{k: r.get(k) for k in ("at", "repo", "folder", "runner")} for r in by["queue_opened"]],
        "enqueued": dict(Counter(r.get("how") for r in by["queue_enqueued"])),
        "branches_queued_3_or_more_times": [(b, n) for b, n in branches.most_common() if n >= 3][:15],
        "not_queued": Counter(r.get("why", "")[:120] for r in by["queue_not_queued"]).most_common(5),
        "finished": dict(Counter(r.get("status") for r in finished)),
        "waited_s": {"p50": pct(waits, 0.5), "p90": pct(waits, 0.9), "max": max(waits, default=None)},
        "ran_s": {"p50": pct(runs, 0.5), "p90": pct(runs, 0.9), "max": max(runs, default=None)},
        "failures": Counter((r.get("detail") or "")[:120] for r in finished if r.get("status") == "failed").most_common(5),
        "held": Counter((r.get("kind"), (r.get("why") or "")[:100]) for r in by["queue_held"]).most_common(5),
        "actions": Counter(
            (r.get("by"), (r.get("action") or {}).get("action"), r.get("outcome", "")[:60]) for r in by["queue_action"]
        ).most_common(15),
    }

    runner = [
        {k: r.get(k) for k in ("at", "event", "repo", "machine", "state", "why")}
        for r in records if r["event"].startswith("queue_runner")
    ]
    starts = Counter(r.get("repo") for r in by["queue_runner_started"])

    trend = []
    last = None
    for beat in by["heartbeat"]:
        when = at(beat)
        if last and when - last < every:
            continue
        last = when
        loop = beat.get("loop") or {}
        trend.append({
            "at": beat["at"][:16],
            "states": beat.get("states"),
            "queues": [
                {"repo": q.get("repo"), "queued": q.get("queued"), "oldest_min": round((q.get("oldest_queued_s") or 0) / 60),
                 "running": len(q.get("running") or []), "runner": (q.get("runner") or "")[:60],
                 "stalled": stalled(q)}
                for q in beat.get("queues") or []
            ],
            "loop_busy_pct": round((loop.get("busy_ms") or 0) / 600, 1),
            "slowest": loop.get("slowest"),
            "stderr_dropped": (beat.get("process") or {}).get("stderr_dropped"),
        })
    gaps = []
    beats = by["heartbeat"]
    for before, after in zip(beats, beats[1:]):
        gap = (at(after) - at(before)).total_seconds()
        if gap > 180:
            gaps.append({"from": before["at"], "to": after["at"], "min": round(gap / 60)})

    return {
        "window": {"from": records[0]["at"] if records else None, "to": records[-1]["at"] if records else None,
                   "records": len(records), "by_event": dict(Counter(r["event"] for r in records))},
        "app_starts": [{k: r.get(k) for k in ("at", "pid", "version")} for r in by["app_start"]],
        "stalls": [{k: r.get(k) for k in ("at", "event", "what", "kind", "stuck_s", "lasted_s", "still", "stderr_dropped", "threads")}
                   for r in by["stall"] + by["stall_end"]],
        "heartbeat_gaps": gaps,
        "turns": turns,
        "told": [{"agent": a, "kind": k, "starts_turn": s, "n": n} for (a, k, s), n in told.most_common(20)],
        "busiest_topics": topics.most_common(10),
        "queue": queue,
        "runner_starts": dict(starts),
        "runner": runner[-40:],
        "trend": trend,
    }


def show(summary: dict) -> None:
    w = summary["window"]
    print(f"Window {w['from']} .. {w['to']}: {w['records']} records")
    print("  " + ", ".join(f"{k} {v}" for k, v in sorted(w["by_event"].items(), key=lambda kv: -kv[1])))
    for start in summary["app_starts"]:
        print(f"App start {start['at']} pid {start['pid']} v{start['version']}")
    if summary["stalls"]:
        print("\nStalls")
        for s in summary["stalls"]:
            threads = ", ".join(f"{t['comm']}:{t['state']}:{t['wchan']}x{t['n']}" for t in (s.get("threads") or [])[:6])
            print(f"  {s['at']} {s['event']} {s['what']} {s.get('kind') or ''} "
                  f"stuck {s.get('stuck_s') or s.get('lasted_s')}s dropped {s.get('stderr_dropped')} {threads}")
    for gap in summary["heartbeat_gaps"]:
        print(f"Heartbeat gap {gap['from']} .. {gap['to']} ({gap['min']} min): the process stopped or was stuck")
    print("\nTurns (coordinators first)")
    for t in summary["turns"]:
        role = "coord " if t["coordinator"] else ""
        print(f"  {role}{t['agent']}: {t['turns']} turns {t['causes']} -> {t['outcomes']}, "
              f"{t['ran_total_min']} min total, p50 {t['ran_p50_s']}s, max {t['ran_max_s']}s")
        for why, n in t["top_troubles"]:
            print(f"      {n}x {why}")
    print("\nNotices and inbox messages (most told)")
    for t in summary["told"]:
        print(f"  {t['agent']} {t['kind']}{' (started a turn)' if t['starts_turn'] else ''}: {t['n']}")
    for topic, n in summary["busiest_topics"]:
        print(f"  topic {topic}: {n}")
    q = summary["queue"]
    print("\nMerge queue")
    for opened in q["opened"]:
        print(f"  opened {opened['at']} {opened['repo']} runner={opened['runner']} ({opened['folder']})")
    print(f"  enqueued {q['enqueued']}  finished {q['finished']}")
    print(f"  waited {q['waited_s']}  ran {q['ran_s']}")
    for key in ("branches_queued_3_or_more_times", "not_queued", "failures", "held", "actions"):
        for item, n in q[key]:
            print(f"  {key}: {n}x {item}")
    if summary["runner_starts"]:
        print(f"  runner starts {summary['runner_starts']}")
    for r in summary["runner"]:
        print(f"  {r['at']} {r['event']} {r['repo']} {r['state']} {r['why'] or ''}")
    print("\nTrend")
    for t in summary["trend"]:
        queues = "; ".join(
            f"{x['repo']} {x['queued']} waiting (oldest {x['oldest_min']}m) {x['running']} running"
            + (" STALLED" if x["stalled"] else "")
            for x in t["queues"]
        )
        print(f"  {t['at']} {t['states']} | {queues} | loop {t['loop_busy_pct']}% slowest {t['slowest']} dropped {t['stderr_dropped']}")


def main() -> int:
    home = Path(os.environ.get("AURA_HOME", Path.home() / ".aura"))
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--logs", type=Path, default=home / "logs")
    parser.add_argument("--since", help="8h, 90m, 2d ago, or an ISO time")
    parser.add_argument("--until", help="an ISO time")
    parser.add_argument("--every", default="30m", help="the trend's step (default 30m)")
    parser.add_argument("--json", action="store_true", help="print the summary as JSON")
    args = parser.parse_args()
    records = read(args.logs, parse_when(args.since), parse_when(args.until))
    if not records:
        print(f"No swarm records in {args.logs} for that window", file=sys.stderr)
        return 1
    step = re.fullmatch(r"(\d+)([mh])", args.every)
    every = timedelta(minutes=int(step[1]) * (60 if step[2] == "h" else 1)) if step else timedelta(minutes=30)
    summary = summarise(records, every)
    if args.json:
        json.dump(summary, sys.stdout, indent=1, default=str)
        print()
    else:
        show(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
