#!/usr/bin/env python3
"""Deliberate breaks, one at a time.

  breaks.py check <list.json> [tree]          is every place found exactly once?
  breaks.py run   <list.json> <part> <parts>  break, test, put back (in a checkout)

list.json: [{"name": "...", "file": "crates/…", "old": "…", "new": "…",
             "test": "cargo test -p … --test … -- name"}]
or, for more than one place, "edits": [["file", "old", "new"], …].
"test" runs in bash at the root of the checkout.

A break is *caught* when a test fails. A break that does not compile proves
nothing and is reported as such, and so is a test that fails without a break.
"""
import json, os, re, subprocess, sys, time

def edits(item):
    return [tuple(e) for e in item["edits"]] if "edits" in item else [(item["file"], item["old"], item["new"])]

def problems(items, tree):
    out, names = [], set()
    for item in items:
        name = item.get("name") or "(no name)"
        if name in names: out.append(f"{name}: the name is there twice")
        names.add(name)
        if not item.get("test"): out.append(f"{name}: no \"test\"")
        text = {}
        for file, old, new in edits(item):
            path = os.path.join(tree, file)
            if file not in text:
                if not os.path.isfile(path): out.append(f"{name}: no file {file}"); continue
                text[file] = open(path, encoding="utf-8", newline="").read()
            count = text[file].count(old)
            if old == new: out.append(f"{name}: changes nothing in {file}")
            if count != 1: out.append(f"{name}: the text to replace is found {count} times in {file}")
            else: text[file] = text[file].replace(old, new)
    return out

COMPILE = re.compile(r"^error(\[E\d+\])?: (?!test failed|\d+ target)|error TS\d+|could not compile|SyntaxError|Transform failed", re.M)
FAILED = [re.compile(r"^test (\S+)(?: - should panic)? \.\.\. FAILED", re.M),          # cargo
          re.compile(r"^\s*(?:FAIL|×)\s+(.{3,160})$", re.M),                             # vitest
          re.compile(r"^\s+\d+\) \[[^\]]*\] › (.{3,160})$", re.M)]                       # Playwright

def test(command, minutes):
    began = time.time()
    try:
        done = subprocess.run(["bash", "-c", command], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=minutes * 60)
        text, code = done.stdout.decode("utf-8", "replace"), done.returncode
    except subprocess.TimeoutExpired as late:
        text, code = (late.stdout or b"").decode("utf-8", "replace") + f"\n(no end after {minutes} minutes)", 124
    text = re.sub(r"\x1b\[[0-9;]*m", "", text)
    failed = []
    for pattern in FAILED:
        for name in pattern.findall(text):
            if name.strip() not in failed: failed.append(name.strip())
    ran = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed", text, re.M)
    return code, text, failed, sum(int(p) + int(f) for p, f in ran) if ran else None, time.time() - began

def say(kind, name, words):
    print(f"BREAK\t{kind}\t{name}\t{words}", flush=True)

def fold(title, text, lines=120):
    print(f"::group::{title}"); print("\n".join(text.splitlines()[-lines:])); print("::endgroup::", flush=True)

def run(path, part, parts):
    items = json.load(open(path))
    wrong = problems(items, ".")
    if wrong:
        for line in wrong: say("not run", line.split(":")[0], line)
        return 2
    # Breaks with one test command and one file stay together: least to compile.
    items.sort(key=lambda i: (i["test"], edits(i)[0][0]))
    size, rest = divmod(len(items), parts)
    begin = (part - 1) * size + min(part - 1, rest)
    mine = items[begin:begin + size + (1 if part <= rest else 0)]
    sound, skips, bad = {}, {}, 0
    for item in mine:
        command, name = item["test"], item["name"]
        minutes = float(item.get("minutes", 20))
        if command not in sound:
            code, text, failed, ran, took = test(command, 45)
            sound[command] = code == 0 and ran != 0
            words = "passes" if code == 0 else f"exit {code}: " + (", ".join(failed[:4]) or "see the log")
            if ran is not None: words += f", {ran} tests"
            if ran == 0: words += " (the name matches no test)"
            skipped = re.findall(r"^.*\bSKIPPED\b:? ?(.{0,160})$", text, re.M)
            skips[command] = bool(skipped)
            if skipped: words += f"; {len(skipped)} SKIPPED HERE: {skipped[0].strip()}"
            say("without a break" if sound[command] else "UNSOUND", command[:150], f"{words}, {took:.0f} s")
            if not sound[command]: fold(f"without a break: {command}", text, 400)
        if not sound[command]:
            say("not run", name, "its test does not pass without a break"); bad += 1; continue
        before = {}
        for file, old, new in edits(item):
            text = open(file, encoding="utf-8", newline="").read()
            before.setdefault(file, text)
            open(file, "w", encoding="utf-8", newline="").write(text.replace(old, new))
        code, text, failed, ran, took = test(command, minutes)
        for file, whole in before.items(): open(file, "w", encoding="utf-8", newline="").write(whole)
        if code == 0:
            why = " (some of its tests were skipped: see its line \"without a break\"; --interop runs them)" if skips[command] else ""
            say("NOT CAUGHT", name, f"every test passes with it{why}, {took:.0f} s"); bad += 1
        elif failed: say("caught", name, f"{len(failed)} by " + "; ".join(failed[:3]) + f", {took:.0f} s")
        elif COMPILE.search(text): say("DOES NOT COMPILE", name, f"proves nothing, {took:.0f} s"); bad += 1
        elif code == 124: say("caught", name, f"the test never ends ({minutes:.0f} min): is that what you wanted to see?")
        else: say("caught", name, f"exit {code}, no test named: read the log, {took:.0f} s")
        fold(f"{name} (exit {code})", text)
    print(f"{len(mine)} breaks, {bad} of them not caught or not run")
    return 1 if bad else 0

if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "check":
        found = problems(json.load(open(sys.argv[2])), sys.argv[3] if len(sys.argv) > 3 else ".")
        print("\n".join(found) or "every place is found exactly once"); sys.exit(1 if found else 0)
    if len(sys.argv) == 5 and sys.argv[1] == "run":
        sys.exit(run(sys.argv[2], int(sys.argv[3]), int(sys.argv[4])))
    print(__doc__); sys.exit(2)
