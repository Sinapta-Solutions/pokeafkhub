from pathlib import Path
import runpy
import unittest


runner = runpy.run_path(str(Path(__file__).resolve().parents[1] / 'scripts/test-hub'))
verify = runner['verify']


class HubRunnerTests(unittest.TestCase):
    def test_required_results_pass(self):
        self.assertTrue(runner['catalog']())
        self.assertEqual(verify('tela', 'test a ... ok\ntest result: ok. 1 passed; 0 failed;', ['a']), 1)
        self.assertEqual(verify('node', '✔ a (1ms)\nℹ pass 1\nℹ skipped 0', ['a']), 1)

    def test_missing_or_skipped_results_fail(self):
        for group, log in [
            ('rust', 'test b ... ok\ntest result: ok. 1 passed; 0 failed;'),
            ('tela', 'test a ... ignored\ntest result: ok. 0 passed; 0 failed;'),
            ('node', '✔ a (1ms)\nℹ pass 1\nℹ skipped 1'),
            ('node', '✔ a (1ms)\nℹ pass 1\nℹ cancelled 1'),
            ('python', 'OK'),
            ('gaveta', '✔ a (1ms)\nℹ pass 1'),
        ]:
            with self.subTest(group=group, log=log), self.assertRaises(ValueError):
                verify(group, log, ['a'])
