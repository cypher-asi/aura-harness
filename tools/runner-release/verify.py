"""Check a local recovery pair for review only. Never authorize release."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

ROLES = ('api', 'controller')
TOKEN = r'[A-Za-z0-9][A-Za-z0-9_.-]{0,127}'
REPO = TOKEN + '/' + TOKEN
COMMIT = r'[0-9a-f]{40}'
DIGEST = r'[0-9a-f]{64}'


class Denied(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise Denied(reason)


def regular(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, 'expected single-link regular file')
    stream = open(
        path, 'rb', opener=lambda name, flags: os.open(name, flags | os.O_NOFOLLOW | os.O_NONBLOCK)
    )
    if not os.path.samestat(info, os.fstat(stream.fileno())):
        stream.close()
        raise Denied('input changed')
    return stream


def read_small(path, limit=65536):
    with regular(path) as stream:
        data = stream.read(limit + 1)
    require(len(data) <= limit, 'oversized metadata')
    return data


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), 'duplicate field')
    return obj


def parse(raw):
    return json.loads(raw.decode('utf-8'), object_pairs_hook=unique)


def fields(obj, *names):
    require(isinstance(obj, dict) and obj.keys() == set(names), 'unexpected or missing fields')


def match(value, pattern, label):
    require(isinstance(value, str) and re.fullmatch(pattern, value), 'invalid ' + label)


def validate_manifest(m):
    fields(m, 'release_id', 'workflow_commit', 'action_commits', 'tool_sha256',
           'build_run', 'attempt', 'roles')
    match(m['release_id'], TOKEN, 'release ID')
    match(m['workflow_commit'], COMMIT, 'workflow commit')
    for name in ('build_run', 'attempt'):
        match(m[name], r'[1-9][0-9]{0,19}', name)
    for name, key, pin in [('action_commits', REPO, COMMIT), ('tool_sha256', TOKEN, DIGEST)]:
        inventory = m[name]
        require(isinstance(inventory, dict) and inventory, 'missing ' + name)
        require(len(set(k.lower() for k in inventory)) == len(inventory), 'ambiguous inventory')
        for item, value in inventory.items():
            match(item, key, name)
            match(value, pin, name)
    roles = m['roles']
    fields(roles, *ROLES)
    for role in ROLES:
        entry = roles[role]
        fields(entry, 'repository', 'commit', 'artifact_id', 'sha256')
        match(entry['repository'], REPO, 'repository')
        match(entry['commit'], COMMIT, 'source commit')
        match(entry['artifact_id'], TOKEN, 'artifact ID')
        match(entry['sha256'], DIGEST, 'artifact digest')
    require(roles['api']['artifact_id'] != roles['controller']['artifact_id'], 'shared artifact ID')


def check_policy(policy):
    fields(policy, 'manifest_sha256', 'expected', 'signers')
    match(policy['manifest_sha256'], DIGEST, 'manifest digest')
    validate_manifest(policy['expected'])
    signers = policy['signers']
    fields(signers, *ROLES)
    for signer in signers.values():
        fields(signer, 'identity', 'public_key')
        match(signer['identity'], TOKEN, 'signer identity')
        match(signer['public_key'], DIGEST, 'Ed25519 key')
    for name in ('identity', 'public_key'):
        require(signers['api'][name].lower() != signers['controller'][name].lower(),
                'shared signer ' + name)


def check_role(bundle, policy, role):
    manifest = policy['expected']
    entry = manifest['roles'][role]
    with regular(bundle / (role + '.bin')) as artifact:
        actual = hashlib.file_digest(artifact, 'sha256').hexdigest()
    require(actual == entry['sha256'], role + ' digest mismatch')

    signed = dict(entry, role=role, release_id=manifest['release_id'],
                  manifest_sha256=policy['manifest_sha256'])
    # RFC 8785 for these fixed ASCII keys and validated ASCII string values only.
    message = json.dumps(signed, sort_keys=True, separators=(',', ':')).encode('ascii')
    signature = read_small(bundle / (role + '.sig'), 64)
    require(len(signature) == 64, role + ' signature length')
    key = bytes.fromhex(policy['signers'][role]['public_key'])
    try:
        Ed25519PublicKey.from_public_bytes(key).verify(signature, message)
    except InvalidSignature as error:
        raise Denied(role + ' signature mismatch') from error


def verify(bundle, trust):
    require(stat.S_ISDIR(bundle.lstat().st_mode), 'expected bundle directory')
    bundle = bundle.resolve(strict=True)
    require(not trust.resolve(strict=True).is_relative_to(bundle), 'policy inside bundle')
    names = {'manifest.json'} | {r + ext for r in ROLES for ext in ('.bin', '.sig')}
    for path in bundle.iterdir():
        require(path.name in names, 'unexpected bundle member')
    policy = parse(read_small(trust))
    check_policy(policy)
    raw = read_small(bundle / 'manifest.json')
    digest = hashlib.sha256(raw).hexdigest()
    require(digest == policy['manifest_sha256'], 'manifest digest mismatch')
    require(parse(raw) == policy['expected'], 'manifest differs from policy')
    for role in ROLES:
        check_role(bundle, policy, role)
    return digest


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('bundle', type=Path)
    parser.add_argument('policy', type=Path)
    args = parser.parse_args()
    try:
        digest = verify(args.bundle, args.policy)
    except Denied as error:
        print(f'integrity=deny live_release=deny: {error}', file=sys.stderr)
        return 1
    except (OSError, ValueError, RecursionError, RuntimeError) as error:
        print(f'integrity=deny live_release=deny: input error ({type(error).__name__})', file=sys.stderr)
        return 1
    print(f'integrity=verified live_release=deny manifest_sha256={digest}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
