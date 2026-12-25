"""Runs cargo and notes how it went: python cargo.py test"""
import json, re, shutil, subprocess, sys, time
from pathlib import Path

here = Path(__file__).resolve().parent
log = here / "log.jsonl"
start = time.time()
r = subprocess.run(["cargo", *sys.argv[1:]], cwd=here, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
out = r.stdout.decode("utf8", "replace")
sys.stdout.buffer.write(out.encode("utf8"))
errors = [l for l in out.splitlines() if re.match(r"error(\[E\d+\])?: ", l)
          and not re.match(r"error: (could not compile|test failed|aborting|\d+ target)", l)]
n = len(log.read_text("utf8").splitlines()) if log.exists() else 0
with log.open("a", encoding="utf8") as f:
    f.write(json.dumps({"n": n + 1, "args": sys.argv[1:], "seconds": round(time.time() - start, 1), "exit": r.returncode,
                        "errors": len(errors), "codes": re.findall(r"^error\[(E\d+)\]", out, re.M), "messages": errors[:20]}) + "\n")
shutil.copytree(here / "src", here / "history" / f"{n + 1:03}", dirs_exist_ok=True)
sys.exit(r.returncode)
