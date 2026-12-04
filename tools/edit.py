#!/usr/bin/env python3
"""All-or-nothing source edits for quick refactors.

Usage from a heredoc script:
    from edit import Edits
    e = Edits()
    e.replace("src/x.rs", "old", "new")
    e.use_item("src/x.rs", "super::widgets", "star_button")  # add to a `use path::{..}`
    e.apply()   # verifies every edit first; writes nothing if any fails
"""
import re, sys

class Edits:
    def __init__(self):
        self.files, self.errors = {}, []

    def _get(self, path):
        if path not in self.files:
            self.files[path] = open(path).read()
        return self.files[path]

    def replace(self, path, old, new, count=1):
        s = self._get(path)
        n = s.count(old)
        if n != count:
            self.errors.append(f"{path}: expected {count} match(es), found {n}: {old[:60]!r}")
            return
        self.files[path] = s.replace(old, new)

    def use_item(self, path, module, item):
        s = self._get(path)
        m = re.search(r"use " + re.escape(module) + r"::\{([^}]*)\};", s)
        if not m:
            self.errors.append(f"{path}: no `use {module}::{{..}}`")
            return
        items = [i.strip() for i in m.group(1).split(",") if i.strip()]
        if item not in items:
            items.append(item)
        self.files[path] = s[: m.start()] + f"use {module}::{{{', '.join(items)}}};" + s[m.end():]

    def apply(self):
        if self.errors:
            print("NOT APPLIED:\n  " + "\n  ".join(self.errors), file=sys.stderr)
            sys.exit(1)
        for path, s in self.files.items():
            open(path, "w").write(s)
        print(f"applied to {len(self.files)} file(s)")
