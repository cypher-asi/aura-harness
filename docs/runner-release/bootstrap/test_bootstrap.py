"""Offline contract and refusal tests. No signing fixtures."""

import json
from pathlib import Path
import subprocess
import sys
import unittest

HERE = Path(__file__).resolve().parent


class Bootstrap(unittest.TestCase):
    def setUp(self):
        self.model = json.loads((HERE / 'workflow.template.json').read_bytes())

    def denied(self, reason, raw=None):
        cmd = [sys.executable, '-IB', HERE / 'refuse.py']
        if raw is not None:
            cmd.append('-')
        result = subprocess.run(cmd, input=raw, capture_output=True, timeout=5)
        self.assertEqual(result.returncode, 1)
        self.assertEqual(result.stdout, b'')
        self.assertEqual(result.stderr.decode(), f'live_release=deny verified_controls=0 {reason}\n')

    def test_disabled(self):
        self.assertIs(self.model['enabled'], False)
        self.assertEqual(self.model['decision'], 'deny')
        self.assertEqual(self.model['dispatch'], 'independent-manual-private')
        self.denied('missing=13 untrusted=0')

    def test_claims_never_count(self):
        controls = self.model['controls']
        controls.update(dict.fromkeys(controls, 'approved'))
        controls['pair_integrity'] = 'integrity=verified live_release=deny'
        self.denied('missing=0 untrusted=13', json.dumps(self.model).encode())

    def test_activation_forbidden(self):
        for change in ({'enabled': True}, {'enabled': 0}, {'decision': 'allow'}):
            self.denied('activation forbidden', json.dumps(self.model | change).encode())

    def test_bad_input(self):
        for raw in (b'{', b'{}', b'{"controls":[]}', b'{"controls":{},"controls":{}}',
                    b'\xff', b' ' * 65537):
            self.denied('invalid or unreadable input', raw)

    def test_independent_signers_and_pair_dependency(self):
        self.assertEqual(self.model['stages'], {
            'preflight': [], 'build': ['preflight'], 'authorize_manifest': ['build'],
            'sign_api': ['authorize_manifest'], 'sign_controller': ['authorize_manifest'],
            'verify_pair': ['sign_api', 'sign_controller'],
        })
        self.assertEqual(self.model['custody'], dict(authentication='OIDC', algorithm='Ed25519',
                                                    external=True, exportable=False))
        self.assertEqual(set(self.model['roles']), {'api', 'controller'})
        for role, spec in self.model['roles'].items():
            self.assertEqual(spec, dict(stage='sign_' + role, scope='recovery-' + role,
                                        approval=role + '_approval'))
            self.assertIsNone(self.model['controls'][spec['approval']])

    def test_verifier_contract(self):
        self.assertCountEqual(self.model['bundle'], ['manifest.json', 'api.bin', 'api.sig',
                                                     'controller.bin', 'controller.sig'])
        entry = dict.fromkeys(['repository', 'commit', 'artifact_id', 'sha256'])
        self.assertCountEqual(self.model['signed_fields'], ['release_id', 'manifest_sha256',
                                                           'role', *entry])
        manifest = dict.fromkeys(['release_id', 'workflow_commit', 'action_commits',
                                  'tool_sha256', 'build_run', 'attempt'])
        manifest['roles'] = dict(api=entry, controller=entry)
        signer = dict(identity=None, public_key=None)
        self.assertEqual(self.model['external_policy'], dict(
            manifest_sha256=None, expected=manifest, signers=dict(api=signer, controller=signer)))


if __name__ == '__main__':
    unittest.main()
