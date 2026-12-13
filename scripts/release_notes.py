#!/usr/bin/env python3
"""Reads CHANGELOG.md.

  release_notes.py 0.7.0-beta.3   print that version's notes (fails if there are none)
  release_notes.py --list         print every version that has notes
"""
import re
import sys

text = open("CHANGELOG.md", encoding="utf-8").read()
sections = {}
for match in re.finditer(r"^## (\S+)\n(.*?)(?=^## |\Z)", text, re.M | re.S):
    sections[match.group(1)] = match.group(2).strip()

if len(sys.argv) != 2:
    sys.exit(__doc__)
if sys.argv[1] == "--list":
    print("\n".join(sections))
elif sys.argv[1] in sections and sections[sys.argv[1]]:
    print(sections[sys.argv[1]])
else:
    sys.exit(f"CHANGELOG.md has no notes for version {sys.argv[1]}. Add a '## {sys.argv[1]}' section.")
