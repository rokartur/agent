"""Index open parity rows against a Playwright --list --reporter=json file.

Only a navigation aid. Test titles can refer to an older register with the same
IDs. The index never infers a pass or writes to the acceptance table.
"""
from __future__ import annotations

import argparse
import collections
import csv
import json
import re
import sys
from pathlib import Path

import parity


def specs(suite):
    yield from suite.get("specs", [])
    for child in suite.get("suites", []):
        yield from specs(child)


def mentions(title):
    for match in re.finditer(r"(?<![\w-])([A-Z][A-Z0-9-]*?)-(\d{2,})(?![\w-])((?:[,/]\s*\d{2,}(?![\w-]))*)", title):
        prefix, first, more = match.groups()
        yield f"{prefix}-{first}"
        for number in re.findall(r"\d+", more):
            yield f"{prefix}-{number}"
        span = re.match(r"\.\.(\d{2,})\b", title[match.end():])
        if span and int(first) < int(span[1]) <= int(first) + 100:
            for number in range(int(first) + 1, int(span[1]) + 1):
                yield f"{prefix}-{number:0{len(first)}d}"


def worklist(rows, report):
    ids = collections.defaultdict(set)
    commands = collections.defaultdict(set)
    files = set()
    for spec in specs(report):
        files.add(spec["file"])
        location = f'{spec["file"]}:{spec["line"]}'
        for key in mentions(spec["title"]):
            ids[key].add(location)
        for command in re.findall(r"(?<![\w/])/(\w[\w-]*)(?![\w/-])", spec["title"]):
            commands[command].add(location)
    if not files:
        raise ValueError("No Playwright specs in report")
    for row in rows:
        if row.state in (parity.VERIFIED, parity.EXCLUDED):
            continue
        tokens = [key for token in parity.backticked(row.source) for key in parity.expand(token)]
        named = {key.removeprefix("ade/web/e2e/") for key in tokens if key.startswith("ade/web/e2e/")}
        matches = {loc for key in tokens if key.startswith("cmd:") for loc in commands[key[4:]]}
        yield [row.id, row.state, row.section, row.line, row.action, *(
            " ".join(sorted(group)) for group in (ids[row.id], matches, files & named)
        )]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    errors = []
    rows = parity.parse_table((parity.ROOT / parity.TABLE).read_text(encoding="utf-8"), errors)
    if errors:
        parser.error("\n".join(errors))
    records = list(worklist(rows, json.loads(args.report.read_text(encoding="utf-8"))))
    writer = csv.writer(sys.stdout)
    writer.writerow(["ID", "Stan", "Sekcja", "Linia", "Kryterium", "ID w tytule testu", "Komenda w tytule", "Plik z tabeli"])
    writer.writerows(records)


if __name__ == "__main__":
    main()
