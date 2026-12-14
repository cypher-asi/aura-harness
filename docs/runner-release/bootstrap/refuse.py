"""Offline diagnostic only. There is no authority or success path here."""

import json
from pathlib import Path
import sys

TEMPLATE = Path(__file__).with_name('workflow.template.json')
LIMIT = 65536


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError('duplicate field')
    return obj


def diagnose(stream):
    raw = stream.read(LIMIT + 1)
    if len(raw) > LIMIT:
        raise ValueError('oversized input')
    model = json.loads(raw.decode('utf-8'), object_pairs_hook=unique)
    if not isinstance(model, dict) or not isinstance(model.get('controls'), dict):
        raise ValueError('invalid controls')
    if model.get('enabled') is not False or model.get('decision') != 'deny':
        return 'activation forbidden'
    controls = model['controls']
    if not controls:
        return 'missing controls'
    # Report counts only; never echo untrusted names or supposed evidence.
    missing = sum(value is None for value in controls.values())
    return f'missing={missing} untrusted={len(controls) - missing}'


def main():
    try:
        if sys.argv[1:] == ['-']:
            reason = diagnose(sys.stdin.buffer)
        elif not sys.argv[1:]:
            with TEMPLATE.open('rb') as stream:
                reason = diagnose(stream)
        else:
            reason = 'expected no arguments or - for stdin'
    except (OSError, ValueError, RecursionError):
        reason = 'invalid or unreadable input'
    print(f'live_release=deny verified_controls=0 {reason}', file=sys.stderr)
    return 1


if __name__ == '__main__':
    sys.exit(main())
