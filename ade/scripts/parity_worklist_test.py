import unittest

import parity
from parity_worklist import mentions, worklist


class Worklist(unittest.TestCase):
    def test_title_boundaries(self):
        self.assertEqual(list(mentions("WIN-58/59, BAR-45,46 CHAT-46..48 xSES-01 SES-01x")),
                         ["WIN-58", "WIN-59", "BAR-45", "BAR-46", "CHAT-46", "CHAT-47", "CHAT-48"])

    def test_nested_specs_do_not_change_acceptance(self):
        def row(name, state):
            return parity.Row(7, name, "`cmd:clear`, `ade/web/e2e/test.e2e.ts`", "check", "app", state, "")

        rows = [row("CMD-01", parity.VERIFIED), row("CMD-02", parity.BLOCKED),
                row("CMD-03", parity.EXCLUDED), row("CMD-04", "do sprawdzenia")]
        report = {"suites": [{"suites": [{"specs": [
            {"file": "test.e2e.ts", "line": 1, "title": "CMD-02: /clear and /clear"},
            {"file": "test.e2e.ts", "line": 2, "title": "CMD-020 /clear-more or file/clear"},
        ]}]}]}
        records = list(worklist(rows, report))
        self.assertEqual([record[0] for record in records], ["CMD-02", "CMD-04"])
        self.assertEqual(records[0][5:], ["test.e2e.ts:1", "test.e2e.ts:1", "test.e2e.ts"])
        self.assertEqual(records[1][5:], ["", "test.e2e.ts:1", "test.e2e.ts"])
        self.assertEqual(rows[1].state, parity.BLOCKED)
        self.assertEqual(rows[3].state, "do sprawdzenia")

    def test_empty_report(self):
        with self.assertRaises(ValueError):
            list(worklist([], {"suites": []}))
