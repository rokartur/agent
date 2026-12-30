#!/usr/bin/env python3
"""A module.

With a longer text.
"""
from __future__ import annotations
import re, os.path as path
from typing import Iterable

LIMIT: int = 0x1F + 1_000
PATTERN = re.compile(r"(?P<name>\w+)\s*=\s*[^#]+", re.IGNORECASE)


@decorator.wraps(name="x")
class Reader(Base, metaclass=Meta):
    """Reads."""

    def __init__(self, lines: Iterable[str], *args, limit=None, **kwargs) -> None:
        super().__init__(*args, **kwargs)
        self._lines = [line.strip() for line in lines if line and not line.startswith('#')]
        self.limit = limit or LIMIT  # the default

    async def read(self):
        async with open("a.txt", 'rb') as file:
            data = await file.read()
        try:
            yield f"{data!r:>10} {len(data):,} of {self.limit}\n"
        except (ValueError, OSError) as error:
            raise RuntimeError("failed: %s" % error) from error
        finally:
            del data

    @property
    def size(self): return lambda x: x ** 2 if x is not None else -1


if __name__ == "__main__":
    print(Reader(["a"]).size(3.14), True, None, sep="")
    match value:
        case {"a": [first, *rest]}: pass
        case _: ...
