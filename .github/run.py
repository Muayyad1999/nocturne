#!/usr/bin/env python3
"""The commands of remote-cargo, one after the other, on GitHub's machine.

run.json: {"commands": ["…"], "server": "free"|"isp"|null, "tests": ["-p x --test y"], "keep": ["path", …]}
Each command runs in bash at the root of the checkout, whatever became of the
one before it. What goes back is put into out/.
"""
import json, os, re, shutil, subprocess, sys, time

def run(command, echo=True):
    began = time.time()
    done = subprocess.run(["bash", "-c", command], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    text = re.sub(r"\x1b\[[0-9;]*m", "", done.stdout.decode("utf-8", "replace"))
    # What a build prints about crates that are fine helps nobody.
    lines = [l for l in text.splitlines() if not re.match(r"^\s*(Compiling|Checking|Downloading|Downloaded|Fresh|Locking|Updating) ", l)]
    print(f"::group::$ {command} (exit {done.returncode})")
    if echo: print("\n".join(lines))
    print("::endgroup::", flush=True)
    results = re.findall(r"^test result: \w+\. (\d+) passed; (\d+) failed", text, re.M)
    words = f"{sum(int(p) for p, _ in results)} passed, {sum(int(f) for _, f in results)} failed, " if results else ""
    skipped = len(re.findall(r"\bSKIPPED\b", text))
    if skipped: words += f"{skipped} skipped here, "
    print(f"RUN\t{done.returncode}\t{words}{time.time() - began:.0f} s\t{command}", flush=True)
    return done.returncode, text

def take(path, name):
    os.makedirs("out", exist_ok=True)
    target = os.path.join("out", name)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    shutil.copy2(path, target)
    subprocess.run(["strip", "--strip-debug", target])

def main(path):
    ask, bad, target = json.load(open(path)), 0, os.environ.get("CARGO_TARGET_DIR", "target")
    for command in ask.get("commands", []):
        code, _ = run(command); bad += code != 0
    if ask.get("server"):
        isp = ask["server"] == "isp"
        code, _ = run("cargo build -p nocturne-server" + (" --features isp" if isp else "")); bad += code != 0
        if code == 0: take(f"{target}/debug/nocturne-server", "nocturne-server-isp" if isp else "nocturne-server")
    for wanted in ask.get("tests", []):
        code, text = run(f"cargo test --no-run --message-format=json-diagnostic-short {wanted}", echo=False); bad += code != 0
        for line in text.splitlines():
            if not line.startswith("{"):
                if code: print(line)
                continue
            try: item = json.loads(line)
            except ValueError: continue
            if code and item.get("reason") == "compiler-message": print((item.get("message") or {}).get("rendered", "").rstrip())
            if item.get("executable") and item.get("profile", {}).get("test"):
                crate = os.path.basename(os.path.dirname(item["manifest_path"])); name = item["target"]["name"]
                take(item["executable"], f"tests/{crate}/{'lib' if 'lib' in item['target']['kind'] else name}")
    for path in ask.get("keep", []):
        if os.path.isdir(path): shutil.copytree(path, os.path.join("out", path), dirs_exist_ok=True)
        elif os.path.exists(path): os.makedirs(os.path.dirname(os.path.join("out", path)) or "out", exist_ok=True); shutil.copy2(path, os.path.join("out", path))
        else: print(f"RUN\t1\tnothing there\t--keep {path}"); bad += 1
    return 1 if bad else 0

if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "run": sys.exit(main(sys.argv[2]))
    print(__doc__); sys.exit(2)
