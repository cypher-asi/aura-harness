#!/usr/bin/env python3
"""Desktop-off acceptance (POSIX). Run from aura-harness with a warm Cargo cache.

Default: replay the contract, then exercise independent Aura fixtures with mock
providers and loopback nodes. --simulate-only needs only Python 3.9+. Neither
mode proves live provisioning, authentication or an actual desktop power loss.
"""

import argparse
import os
from pathlib import Path
import signal
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MODE = 'event_loop::tests::cloud_hub_mode::'
RESTART = 'cloud::hub_e2e_tests::restart::'
CHECKS = {
    'it': [
        'hub_serve::a_hub_with_no_ui_drains_what_a_ui_would_get_and_stops_cleanly',
        'hub_serve::a_desktop_attaches_is_replayed_the_opening_drives_and_another_takes_over',
    ],
    'lib': [
        MODE + 'a_new_channels_coordinator_waits_for_a_machine_before_its_first_turn',
        MODE + 'every_member_of_a_cloud_hub_runs_on_a_machine_leads_included',
        MODE + 'a_cloud_hub_claims_an_agent_for_a_machine_once',
        MODE + 'work_given_an_agent_on_a_cloud_hub_never_runs_here',
        'cloud::hub_e2e_tests::skills::a_turn_with_skills_runs_to_its_end',
        RESTART + 'a_turn_left_running_is_followed_to_its_end_by_the_next_hub',
        RESTART + 'a_turn_whose_stream_dropped_is_followed_once_and_ends_once_across_reopens',
        'event_loop::tests::startup_cloud::reconnection_after_startup_starts_waiting_work',
    ],
}


def simulate(home):
    # Model durable request IDs separately from the execution log: a second
    # start must be observable even if it would overwrite the same result.
    log = home / 'executions'
    log.touch()

    def deliver(owner, request):
        if (home / request).exists():
            return
        with log.open('a') as out:
            print(owner, request, file=out)
        (home / request).touch()

    deliver('desktop', 'before')
    for request in ('before', 'continued', 'fresh-member-first-turn'):
        deliver('hub', request)
    offline = ['desktop before', 'hub continued', 'hub fresh-member-first-turn']
    if log.read_text().splitlines() != offline:
        raise SystemExit('FAIL: missing or duplicate work before reconnect')
    for owner in ('hub', 'desktop'):
        for request in ('before', 'continued', 'fresh-member-first-turn'):
            deliver(owner, request)
    deliver('desktop', 'after-return')
    if log.read_text().splitlines() != offline + ['desktop after-return']:
        raise SystemExit('FAIL: reconnect or return repeated or lost work')
    print('PASS simulation: offline work, fresh first turn, replay and local return', flush=True)


def run(command, env, seconds):
    child = subprocess.Popen(command, cwd=ROOT, env=env, start_new_session=True,
                             stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, text=True)
    try:
        output, _ = child.communicate(timeout=seconds)
    finally:
        # Include descendants holding the pipe open after their parent exits.
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait(timeout=5)
        child.stdout.close()
    print(output, end='')
    if child.returncode:
        raise SystemExit(f'FAIL: {command[0]} exited {child.returncode}')
    return output.splitlines()


def fixtures(home):
    env = {k: os.environ[k] for k in ('PATH', 'CARGO_TARGET_DIR', 'RUSTUP_TOOLCHAIN')
           if k in os.environ}
    for key, folder in [('CARGO_HOME', '.cargo'), ('RUSTUP_HOME', '.rustup')]:
        env[key] = os.environ.get(key, str(Path.home() / folder))
    env.update(HOME=str(home), TMPDIR=str(home), AURA_HOME=str(home / '.aura'),
               AURA_STATE_KEY_FILE=str(home / 'key'), GIT_CONFIG_NOSYSTEM='1',
               GIT_TERMINAL_PROMPT='0', CARGO_NET_OFFLINE='true')
    cargo = ['cargo', 'test', '--frozen', '-p', 'aura-app']
    print('Building offline fixtures (20 minute limit)', flush=True)
    run(cargo + ['--lib', '--test', 'it', '--no-run'], env, 1200)
    for target, names in CHECKS.items():
        selector = ['--lib'] if target == 'lib' else ['--test', target]
        lines = run(cargo + selector + ['--', '--exact', '--test-threads=1',
                                        '--color=never', *names], env, 180)
        for name in names:
            if lines.count(f'test {name} ... ok') != 1:
                raise SystemExit(f'FAIL: expected one passing fixture: {name}')
    print('PASS Aura fixtures (independent checks, not a live handoff)')


def interrupted(signum, _frame):
    raise SystemExit(128 + signum)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--simulate-only', action='store_true', help='skip Aura fixtures')
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, interrupted)
    print('LOCAL ONLY: no live cloud proof', flush=True)
    try:
        with tempfile.TemporaryDirectory(prefix='handoff-') as tmp:
            simulate(Path(tmp))
            if not args.simulate_only:
                fixtures(Path(tmp))
    except (OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f'FAIL: {error}') from error
