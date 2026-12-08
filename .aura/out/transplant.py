#!/usr/bin/env python3
"""Reapply the feature to an origin/main-based checkout without touching its index."""
import os
import stat
import subprocess
import tempfile
from pathlib import Path

COMMIT = '5a3f75ae55dd'
PARENT = COMMIT + '^'
os.environ['GIT_OPTIONAL_LOCKS'] = '0'


def git(*args):
    return subprocess.check_output(['git', *args])


def main():
    os.chdir(os.fsdecode(git('rev-parse', '--show-toplevel').rstrip(b'\n')))
    if git('rev-parse', 'HEAD') != git('rev-parse', 'origin/main'):
        raise SystemExit('Expected HEAD at origin/main')
    rows = git('diff', '--no-renames', '--name-status', '-z', PARENT, COMMIT).split(b'\0')[:-1]
    result = []
    with tempfile.TemporaryDirectory() as tmp:
        files = [Path(tmp) / s for s in ('upstream', 'base', 'feature')]
        for status, raw in zip(rows[::2], rows[1::2]):
            path = Path(os.fsdecode(raw))
            if status not in (b'A', b'M') or path.is_symlink() or path.resolve() != Path.cwd() / path:
                raise SystemExit(f'Unexpected path/status: {path}')
            tree = git('ls-tree', 'HEAD', '--', str(path))
            if tree and not tree.startswith(b'100644 blob '):
                raise SystemExit(f'Unexpected mode: {path}')
            upstream = git('show', f'HEAD:{path}') if tree else b''
            if path.exists() != bool(tree) or (tree and (not path.is_file() or path.read_bytes() != upstream or path.stat().st_mode & stat.S_IXUSR)):
                raise SystemExit(f'Refusing to overwrite local changes: {path}')
            base = git('show', f'{PARENT}:{path}') if status == b'M' else b''
            feature = git('show', f'{COMMIT}:{path}')
            for f, data in zip(files, (upstream, base, feature)):
                f.write_bytes(data)
            merge = subprocess.run(['git', 'merge-file', '-p', '-L', 'upstream', '-L', 'base', '-L', 'feature', *files], stdout=subprocess.PIPE)
            if not 0 <= merge.returncode <= 127:
                raise SystemExit(f'Merge failed for {path}')
            result.append((path, merge.stdout, merge.returncode))
    for path, data, conflicts in result:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        if conflicts:
            print(f'{conflicts} conflict(s): {path}')
    print(f'Transplanted {len(result)} paths')
    return int(any(c for _, _, c in result))


if __name__ == '__main__':
    raise SystemExit(main())
