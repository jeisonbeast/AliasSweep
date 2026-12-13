#!/usr/bin/env python3
"""Fails if the desktop shell registers a command it doesn't define, or the
interface calls one the shell doesn't register. Cheap to run; catches slips
that otherwise only show up when the full app is built."""
import re
import sys

shell = open("src-tauri/src/main.rs").read()
start = shell.index("generate_handler![")
registered = re.findall(r"^\s+([a-z_]+),?$", shell[start:shell.index("])", start)], re.M)
defined = set(re.findall(r"async fn ([a-z_]+)\(", shell))
called = set(re.findall(r'call<[^;]*?>\(\s*"([a-z_]+)"', open("src/lib/api.ts").read(), re.S))

problems = [f"registered but not defined: {n}" for n in registered if n not in defined]
problems += [f"called by the interface but not registered: {n}" for n in sorted(called - set(registered))]
print(f"{len(registered)} commands registered, {len(called)} called by the interface")
for p in problems:
    print("PROBLEM:", p)
sys.exit(1 if problems else 0)
