"""Regression: normalization must never leave the final checksum ledger stale."""
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
from publish_notation import publish


class PublicationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.reading = [
            'parsed/book-reconciled.md', 'parsed/EQUATIONS.md',
            'parsed/reconciled-pages/0001.md', 'parsed/chapters/01.md',
        ]
        for rel in [*self.reading, 'parsed/pages/0001.md']:
            p = self.root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(r'Prose \mathcal{F}; $\mathcal{F}=ma$; $\mathcal{G}=g$.' + '\n')
        (self.root / 'reconciliation').mkdir()
        (self.root / 'parsed/equations.json').write_text(json.dumps([
            dict(id='test:1', latex=r'\mathcal{F}=ma', marker=r'\mathcal{F}=ma', nougat=r'\mathcal{I}=ma')]))
        (self.root / 'parsed/tables').mkdir()
        (self.root / 'parsed/tables/one-selected.csv').write_text('mass,1.00\n')
        (self.root / 'reconciliation/published-hashes.json').write_text('{"parsed/book-reconciled.md":"stale"}\n')

    def snapshot(self):
        return {str(p.relative_to(self.root)): p.read_bytes() for p in self.root.rglob('*') if p.is_file()}

    def assert_hashes(self):
        ledger = json.loads((self.root / 'reconciliation/published-hashes.json').read_text())
        self.assertIn('parsed/tables/one-selected.csv', ledger)
        for rel, digest in ledger.items():
            self.assertEqual(hashlib.sha256((self.root / rel).read_bytes()).hexdigest(), digest)
        return ledger

    def test_final_views_history_raw_preservation_and_idempotence(self):
        raw = (self.root / 'parsed/pages/0001.md').read_bytes()
        result = publish(self.root, 'test', 'hillpeterson')
        self.assertEqual(result['changed_files'], 5)
        for rel in self.reading:
            s = (self.root / rel).read_text()
            self.assertIn(r'Prose \mathcal{F}', s)
            self.assertIn(r'$\mathcal{T}=ma$', s)
            self.assertIn(r'$\mathcal{G}=g$', s)
        eq = json.loads((self.root / 'parsed/equations.json').read_text())[0]
        self.assertEqual(eq['latex'], r'\mathcal{T}=ma')
        self.assertEqual(eq['marker'], r'\mathcal{F}=ma')
        self.assertEqual(eq['nougat'], r'\mathcal{I}=ma')
        self.assertEqual(raw, (self.root / 'parsed/pages/0001.md').read_bytes())
        self.assert_hashes()
        history = json.loads((self.root / 'reconciliation/notation-publication-history.json').read_text())
        self.assertEqual(len(history['runs'][0]['changes']), 5)
        first = self.snapshot()
        self.assertEqual(publish(self.root, 'test', 'hillpeterson')['changed_files'], 0)
        self.assertEqual(first, self.snapshot())

    def test_no_rules_still_hashes_final_catalogues_without_editing_text(self):
        before = {rel: (self.root / rel).read_bytes() for rel in self.reading}
        self.assertEqual(publish(self.root, 'test')['changed_files'], 0)
        for rel, data in before.items():
            self.assertEqual(data, (self.root / rel).read_bytes())
        self.assertIn('parsed/equations.json', self.assert_hashes())
        self.assertFalse((self.root / 'reconciliation/notation-publication-history.json').exists())

    def test_unknown_rule_is_rejected_before_any_write(self):
        before = self.snapshot()
        with self.assertRaises(ValueError):
            publish(self.root, 'test', 'typo')
        self.assertEqual(before, self.snapshot())

    def test_incomplete_publication_is_rejected_before_any_write(self):
        (self.root / 'parsed/EQUATIONS.md').unlink()
        before = self.snapshot()
        with self.assertRaises(FileNotFoundError):
            publish(self.root, 'test', 'hillpeterson')
        self.assertEqual(before, self.snapshot())


if __name__ == '__main__':
    unittest.main()
