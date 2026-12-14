"""CLI tests: fresh synthetic bytes and in-memory keys for every test."""

from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


class PairTest(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.bundle = Path(temp.name) / 'bundle'
        self.bundle.mkdir()
        self.trust = self.bundle.parent / 'policy.json'
        self.manifest = self.bundle / 'manifest.json'
        self.expected = dict(release_id='fixture', workflow_commit='1'*40,
                             action_commits={'sample/action': '2'*40},
                             tool_sha256={'builder': '3'*64}, build_run='42', attempt='1', roles={})
        self.signers = {}
        self.keys = {}
        for role in ('api', 'controller'):
            data = role.encode() + bytes(range(256))*2048
            (self.bundle / (role + '.bin')).write_bytes(data)
            self.expected['roles'][role] = dict(repository='sample/' + role, commit=role[0]*40,
                                                artifact_id=role, sha256=sha256(data).hexdigest())
            key = self.keys[role] = Ed25519PrivateKey.generate()
            self.signers[role] = dict(identity='test-' + role,
                                      public_key=key.public_key().public_bytes_raw().hex())
        self.manifest.write_text(json.dumps(self.expected, indent=2))
        self.policy = dict(expected=self.expected, signers=self.signers,
                           manifest_sha256=sha256(self.manifest.read_bytes()).hexdigest())
        self.save()
        for role, key in self.keys.items():
            entry = self.expected['roles'][role]
            # Independent literal wire format, not the verifier's serializer.
            message = ('{"artifact_id":"%s","commit":"%s","manifest_sha256":"%s",'
                       '"release_id":"fixture","repository":"sample/%s","role":"%s",'
                       '"sha256":"%s"}' % (role, entry['commit'], self.policy['manifest_sha256'],
                                           role, role, entry['sha256']))
            (self.bundle / (role + '.sig')).write_bytes(key.sign(message.encode()))

    def save(self):
        self.trust.write_text(json.dumps(self.policy))

    def invoke(self, reason=None):
        result = subprocess.run([sys.executable, '-IB', Path(__file__).with_name('verify.py'),
                                 self.bundle, self.trust], capture_output=True, text=True, timeout=10)
        if reason is None:
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(result.stdout.strip(), 'integrity=verified live_release=deny manifest_sha256='
                             + self.policy['manifest_sha256'])
        else:
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertEqual(result.stdout, '')
            self.assertIn('integrity=deny live_release=deny: ' + reason, result.stderr)

    def test_pair_is_only_integrity_evidence(self):
        self.invoke()

    def test_actual_bytes(self):
        for name in ('api.bin', 'controller.bin', 'manifest.json'):
            with self.subTest(name=name):
                path = self.bundle / name
                raw = path.read_bytes()
                path.write_bytes(raw + b' ')
                self.invoke(path.stem + ' digest mismatch')
                path.write_bytes(raw)

    def test_cross_role_and_missing_signature(self):
        path = self.bundle / 'controller.sig'
        path.write_bytes((self.bundle / 'api.sig').read_bytes())
        self.invoke('controller signature mismatch')
        path.write_bytes(b'')
        self.invoke('controller signature length')
        path.unlink()
        self.invoke('input error')

    def test_stale_signature(self):
        self.expected['attempt'] = '2'
        self.manifest.write_text(json.dumps(self.expected))
        self.policy['manifest_sha256'] = sha256(self.manifest.read_bytes()).hexdigest()
        self.save()
        self.invoke('api signature mismatch')

    def test_signer_separation(self):
        for field in ('identity', 'public_key'):
            old = self.signers['api'][field]
            self.signers['api'][field] = self.signers['controller'][field]
            self.save()
            self.invoke('shared signer ' + field)
            self.signers['api'][field] = old
        self.signers['api']['public_key'] = Ed25519PrivateKey.generate().public_key().public_bytes_raw().hex()
        self.save()
        self.invoke('api signature mismatch')

    def test_external_policy(self):
        inside = self.bundle / 'trust.json'
        self.trust.rename(inside)
        self.trust = inside
        self.invoke('policy inside bundle')
        inside.unlink()
        self.invoke('input error')

    def test_pins_and_schema(self):
        for field, value, reason in [('workflow_commit', 'main', 'invalid workflow'),
                                     ('action_commits', {}, 'missing action'),
                                     ('tool_sha256', {'tool': 'abc'}, 'invalid tool'),
                                     ('attempt', 1, 'invalid attempt'),
                                     ('release_id', 'other', 'manifest differs'),
                                     ('build_run', '43', 'manifest differs')]:
            with self.subTest(field=field):
                old = self.expected[field]
                self.expected[field] = value
                self.save()
                self.invoke(reason)
                self.expected[field] = old
        self.expected['roles']['api']['artifact_id'] = 'controller'
        self.save()
        self.invoke('shared artifact ID')
        del self.expected['roles']['controller']
        self.save()
        self.invoke('unexpected or missing fields')

    def test_duplicate_manifest_field_even_if_pinned(self):
        self.manifest.write_text('{"attempt":"1",' + self.manifest.read_text()[1:])
        self.policy['manifest_sha256'] = sha256(self.manifest.read_bytes()).hexdigest()
        self.save()
        self.invoke('duplicate field')

    def test_link_and_extra_file(self):
        path = self.bundle / 'api.bin'
        outside = self.bundle.parent / 'outside'
        path.rename(outside)
        path.symlink_to(outside)
        self.invoke('expected single-link')
        (self.bundle / 'policy.json').write_bytes(self.trust.read_bytes())
        self.invoke('unexpected bundle member')
