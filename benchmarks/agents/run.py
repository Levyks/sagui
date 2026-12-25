"""Prepares runs of the agent benchmark and scores them. See README.md.

  python run.py prepare <work> [--sagui REV]   freeze sagui, one project for each task
  python run.py again <work> <name>            keep this round as <name>, start a new one
  python run.py score <work> [task ...]        hidden tests, pictures and build log
  python run.py check <work> [task ...]        the same for the reference solutions
"""
import concurrent.futures as cf, json, os, re, shutil, subprocess, sys, zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
TASKS = sorted(p.name for p in (HERE / "tasks").iterdir() if p.is_dir())
FEATURES = '["pixels", "locale-en", "icons", "derive"]'
MANIFEST = """[package]
name = "task"
version = "0.0.0"
edition = "2024"

[workspace]

[dependencies]
sagui = {{ path = "{sagui}", default-features = false, features = {features} }}

[profile.dev]
debug = 0
"""


def sh(args, **kw):
    return subprocess.run(args, check=True, text=True, encoding="utf8", errors="replace", **kw)


def project(folder, work, task):
    (folder / "src").mkdir(parents=True)
    sagui = (work / "sagui/crates/sagui").as_posix()
    (folder / "Cargo.toml").write_text(MANIFEST.format(sagui=sagui, features=FEATURES), "utf8")
    for f in (HERE / "tasks" / task).iterdir():
        shutil.copy(f, folder / ("TASK.md" if f.name == "TASK.md" else f"src/{f.name}"))


def prepare(work, rev):
    work.mkdir(parents=True)
    root = sh(["git", "-C", str(HERE), "rev-parse", "--show-toplevel"], capture_output=True).stdout.strip()
    sagui = work / "sagui"
    sagui.mkdir()
    sh(["git", "-C", root, "archive", "-o", str(work / "sagui.tar"), rev])
    sh(["tar", "-xf", "sagui.tar", "-C", "sagui"], cwd=work)
    (work / "sagui.tar").unlink()
    # What is about this benchmark or not yet built must not be read by the agents.
    for p in ("benchmarks", "ROADMAP.md", "ROADMAP-0.5.md", "INSPECTOR-PLAN.md"):
        p = sagui / p
        shutil.rmtree(p) if p.is_dir() else p.unlink(missing_ok=True)
    (work / "rev").write_text(sh(["git", "-C", root, "rev-parse", rev], capture_output=True).stdout)
    # Built once, so that a run times its own code and not sagui.
    warm = work / "warm"
    project(warm, work, TASKS[0])
    (warm / "tests").mkdir()
    (warm / "tests/t.rs").write_text("#[test] fn t() { let _ = task::view(); }")
    sh(["cargo", "test", "-q", "--no-run"], cwd=warm)
    for task in TASKS:
        run = work / "runs" / task
        project(run, work, task)
        shutil.copy(warm / "Cargo.lock", run)
        shutil.copy(HERE / "cargo.py", run / "cargo.py")
        shutil.copytree(warm / "target", run / "target")
    print("ready:", work / "runs")


def again(work, name):
    """The next round uses the same folders, so that its brief is the same to the letter."""
    old = work / "rounds" / name
    old.mkdir(parents=True)
    for p in ("runs", "score", "score.json"):
        if (work / p).exists():
            shutil.move(work / p, old / p)
    for task in TASKS:
        run = work / "runs" / task
        project(run, work, task)
        shutil.copy(work / "warm/Cargo.lock", run)
        shutil.copy(HERE / "cargo.py", run / "cargo.py")
        # Holds nothing but sagui once the code of the last round is gone.
        shutil.move(old / "runs" / task / "target", run / "target")
        for p in (run / "target/debug").rglob("*"):
            if p.exists() and re.match(r"(lib)?task\b|task-", p.name):
                shutil.rmtree(p) if p.is_dir() else p.unlink()


def grade(work, task, reference):
    kind = "check" if reference else "score"
    src = work / "runs" / task
    # Of the round that is kept elsewhere: python run.py score <kept>, with WARM=<work>/warm.
    warm = Path(os.environ.get("WARM", work / "warm"))
    dst = work / kind / task
    if dst.exists():
        shutil.rmtree(dst)
    if reference:
        project(dst, work, task)
        shutil.copy(HERE / "hidden" / task / "solution.rs", dst / "src/lib.rs")
    else:
        dst.mkdir(parents=True)
        shutil.copytree(src / "src", dst / "src")
        shutil.copy(src / "Cargo.toml", dst)
        original = HERE / "tasks" / task / "data.rs"
        if original.exists():
            shutil.copy(original, dst / "src")
    # A name of its own: with the same one, tasks and rounds run each other's programs.
    own = f"{kind}-{task}-{zlib.crc32(str(dst).encode()):08x}"
    manifest = (dst / "Cargo.toml").read_text("utf8")
    manifest = re.sub(r'name = "task"', f'name = "{own}"', manifest, count=1) + '\n[lib]\nname = "task"\n'
    (dst / "Cargo.toml").write_text(manifest, "utf8")
    shutil.copy(warm / "Cargo.lock", dst)
    (dst / "tests").mkdir()
    shutil.copy(HERE / "hidden/common.rs", dst / "tests/common.rs")
    shutil.copy(HERE / "hidden" / task / "tests.rs", dst / "tests/hidden.rs")
    # Shared: only the code of the task is built again.
    env = dict(os.environ, SHOTS=str(dst / "shots"), CARGO_TARGET_DIR=str(warm / "target"))
    r = subprocess.run(["cargo", "test", "--test", "hidden", "--no-fail-fast"], cwd=dst, env=env, text=True,
                       encoding="utf8", errors="replace", capture_output=True)
    out = r.stdout + r.stderr
    (dst / "output.txt").write_text(out, "utf8")
    tests = re.findall(r"^test (\S+) \.\.\. (\w+)", out, re.M)
    row = {"task": task, "compiles": bool(tests), "passed": sum(s == "ok" for _, s in tests), "tests": len(tests),
           "failed": [t for t, s in tests if s != "ok"]}
    written = (dst / "tests/hidden.rs").read_text("utf8").count("#[test]")
    if tests and len(tests) != written:
        raise SystemExit(f"{task}: {len(tests)} tests ran, {written} are written")
    row["tests"] = written
    flaws = dst / "shots/flaws.txt"
    row["cut_off"] = sorted({re.sub(r"^[\w-]+: ", "", l) for l in flaws.read_text("utf8").splitlines()}) if flaws.exists() else []
    log = src / "log.jsonl"
    if not reference and log.exists():
        runs = [json.loads(l) for l in log.read_text("utf8").splitlines()]
        row["builds"] = len(runs)
        row["builds_failed"] = sum(r["errors"] > 0 for r in runs)
        row["compile_errors"] = sum(r["errors"] for r in runs)
        row["build_seconds"] = round(sum(r["seconds"] for r in runs))
        row["first_green"] = next((i + 1 for i, r in enumerate(runs) if r["errors"] == 0), None)
        row["error_codes"] = sorted({c for r in runs for c in r["codes"]})
    return row


def main():
    cmd, work = sys.argv[1], Path(sys.argv[2]).resolve()
    if cmd == "prepare":
        return prepare(work, sys.argv[4] if "--sagui" in sys.argv else "HEAD")
    if cmd == "again":
        return again(work, sys.argv[3])
    tasks = sys.argv[3:] or TASKS
    with cf.ThreadPoolExecutor(4) as pool:
        rows = list(pool.map(lambda t: grade(work, t, cmd == "check"), tasks))
    for r in rows:
        print(json.dumps(r))
    if len(tasks) == len(TASKS): (work / f"{cmd}.json").write_text(json.dumps(rows, indent=1), "utf8")


main()
