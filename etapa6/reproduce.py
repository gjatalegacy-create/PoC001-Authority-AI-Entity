#!/usr/bin/env python3
"""Verify the extracted E6 review package and reproduce its local native results."""
import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = "E6-SHA256SUMS.txt"
BASE = ROOT / "etapa5"
TOTALS = re.compile(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; "
                    r"(\d+) ignored; (\d+) measured; (\d+) filtered out;")
UNPORTABLE = re.compile(r'[<>:"\\|?*\x00-\x1f]')
DEVICE = re.compile(r"^(?:CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)", re.I)


def sha256(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def safe_parts(name):
    parts = name.split("/")
    for part in parts:
        if (part in ("", ".", "..") or part.endswith((" ", ".")) or
                UNPORTABLE.search(part) or DEVICE.match(part)):
            raise ValueError("unsafe package path: " + repr(name))
    return parts


def file_kind(path):
    st = path.lstat()
    if (stat.S_ISLNK(st.st_mode) or
            getattr(st, "st_file_attributes", 0) & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 1024)):
        raise ValueError("linked package member: " + str(path))
    if stat.S_ISREG(st.st_mode):
        return "file"
    if stat.S_ISDIR(st.st_mode):
        return "dir"
    raise ValueError("special package member: " + str(path))


def inventory():
    actual = set()
    dirs = [ROOT]
    seen = set()
    while dirs:
        current = dirs.pop()
        for path in current.iterdir():
            rel = path.relative_to(ROOT).as_posix()
            safe_parts(rel)
            k = rel.casefold()
            if k in seen:
                raise ValueError("case-insensitive name collision: " + rel)
            seen.add(k)
            if file_kind(path) == "dir":
                dirs.append(path)
            else:
                actual.add(rel)
    return actual


def verify_package():
    actual = inventory()
    if MANIFEST not in actual:
        raise ValueError("missing " + MANIFEST)
    manifest = ROOT / MANIFEST
    entries = {}
    for line in manifest.read_text(encoding="utf-8-sig").splitlines():
        m = re.fullmatch(r"([a-f0-9]{64})  (.+)", line)
        if not m:
            raise ValueError("malformed manifest entry: " + repr(line))
        digest, name = m.groups()
        safe_parts(name)
        if name == MANIFEST or name in entries:
            raise ValueError("duplicate or self-referential entry: " + name)
        entries[name] = digest
    required = {"Cargo.toml", "Cargo.lock", ".cargo/config.toml", "etapa6/reproduce.py",
                "etapa5/gjurmet-release.json", "etapa5/rezultate.json"}
    if not required.issubset(entries):
        raise ValueError("missing required manifest entries: " + str(sorted(required - entries.keys())))
    expected = set(entries) | {MANIFEST}
    if expected != actual:
        raise ValueError("missing files: %s; extra files: %s" %
                         (sorted(expected - actual), sorted(actual - expected)))
    for name, digest in entries.items():
        if sha256(ROOT / name) != digest:
            raise ValueError("SHA-256 mismatch: " + name)
    return {"manifest_sha256": sha256(manifest), "verified_files": len(entries)}


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def save(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def normalise(report):
    # Keep all substantive fields, including call counts, terminal issues and receipts.
    d = copy.deepcopy(report)
    for key in ("owner_sha256", "arch", "platform", "profile"):
        del d[key]
    for branches in d["cases"].values():
        for result in branches.values():
            for key in ("elapsed_ns", "controller_ns"):
                del result["observation"][key]
    for result in d["summary"].values():
        for key in ("elapsed_ns_total", "elapsed_ns_p50", "elapsed_ns_p95", "controller_ns_total"):
            del result["costs"][key]
    return d


def compare(expected, actual, path, mismatches):
    # Retain exact field, case and arm in each difference (JSON pointers).
    if isinstance(expected, dict) and isinstance(actual, dict):
        for key in sorted(expected.keys() | actual.keys()):
            child = path + "/" + key.replace("~", "~0").replace("/", "~1")
            if key not in expected:
                mismatches.append({"path": child, "extra": actual[key]})
            elif key not in actual:
                mismatches.append({"path": child, "missing": expected[key]})
            else:
                compare(expected[key], actual[key], child, mismatches)
    elif type(expected) != type(actual) or expected != actual:
        mismatches.append({"path": path, "expected": expected, "observed": actual})


def test_observations(log):
    counts = {name: [0] * 5 for name in ("historical", "challenge")}
    suite = None
    challenge_binaries = 0
    witnesses = []
    for line in log.splitlines():
        line = line.strip()
        if line.startswith("Running "):
            match = re.match(r"^Running tests[/\\]e6_challenge\.rs(?:\s|$)", line)
            suite = "challenge" if match else "historical"
            if match:
                challenge_binaries += 1
        summary = TOTALS.match(line)
        if summary:
            if suite is None:
                raise ValueError("Cargo test summary without a suite")
            counts[suite] = [n + int(value) for n, value in zip(counts[suite], summary.groups())]
        witness = re.search(r"(?:^| \.\.\. )E5_WITNESS (\{.*\})$", line)
        if witness:
            witnesses.append(json.loads(witness.group(1)))
    return {"counts": counts, "challenge_binaries": challenge_binaries, "witnesses": witnesses}


def witness_order(items):
    return sorted(items, key=lambda row: (row["arm"], row["forward_refusal"]))


def check_parent_configs():
    # Cargo also searches parents of its working directory for local configuration.
    for parent in ROOT.parents:
        for filename in ("config", "config.toml"):
            path = parent / ".cargo" / filename
            if path.exists():
                raise ValueError("parent Cargo configuration detected; extract elsewhere: " + str(path))


def cargo_env(output):
    excluded = {"RUSTFLAGS", "RUSTDOCFLAGS", "RUSTC", "RUSTDOC", "RUSTC_WRAPPER",
                "RUSTC_WORKSPACE_WRAPPER", "RUST_TEST_THREADS"}
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("CARGO_", "POC001_")) and k.upper() not in excluded}
    home, target = output / "cargo-home", output / "target"
    home.mkdir()
    target.mkdir()
    env.update(CARGO_HOME=str(home), CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE="true",
               CARGO_TERM_COLOR="never")
    return env


def command(output, env, args, logname):
    start = time.monotonic()
    print("+ " + " ".join(args), flush=True)
    with (output / logname).open("xb") as log:
        completed = subprocess.run(args, cwd=ROOT, env=env, stdin=subprocess.DEVNULL,
                                   stdout=log, stderr=subprocess.STDOUT)
    return {"args": args, "log": logname, "exit_code": completed.returncode,
            "elapsed_s": round(time.monotonic() - start, 3)}


def environment(env):
    result = {"python": sys.version, "platform": sys.platform,
              "initial_cargo_home_empty": True, "initial_target_empty": True}
    for name, opt in (("cargo", "-V"), ("rustc", "-vV")):
        proc = subprocess.run([name, opt], env=env, cwd=ROOT, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
        result[name] = proc.stdout.decode("utf-8", errors="replace").strip()
    return result


def replay(output, result):
    check_parent_configs()
    env = cargo_env(output)
    save(output / "environment.json", environment(env))
    baseline = read_json(BASE / "gjurmet-release.json")
    ref = normalise(baseline)
    historical = read_json(BASE / "rezultate.json")["runs"]
    expected_witness = witness_order(next(row["witness_control"] for row in historical if "witness_control" in row))
    if len(expected_witness) != 6:
        raise ValueError("invalid frozen witness controls")
    for profile in ("debug", "release"):
        release_flag = ["--release"] if profile == "release" else []
        phase = {"commands": [], "differences": []}
        result["profiles"][profile] = phase
        for verb in ("build", "test"):
            cmd_env = env.copy()
            args = ["cargo", verb, "--all-targets", "--locked", "--offline"] + release_flag
            logname = verb + "-" + profile + ".log"
            report_path = output / ("report-" + profile + ".json")
            if verb == "test":
                cmd_env["POC001_E5_REPORT"] = str(report_path)
                # Make the test section boundaries and the six witness lines unambiguous.
                args += ["--", "--nocapture", "--test-threads=1"]
            record = command(output, cmd_env, args, logname)
            phase["commands"].append(record)
            if record["exit_code"]:
                raise ValueError("Cargo failed; see " + str(output / logname))
        report = read_json(report_path)
        issues = phase["differences"]
        compare(profile, report["profile"], "/profile", issues)
        compare(ref, normalise(report), "", issues)
        observations = test_observations((output / logname).read_text(encoding="utf-8", errors="replace"))
        compare({"historical": [91, 0, 0, 0, 0], "challenge": [3, 0, 0, 0, 0]},
                observations["counts"], "/test_counts", issues)
        compare(1, observations["challenge_binaries"], "/challenge_binaries", issues)
        compare(expected_witness, witness_order(observations["witnesses"]), "/witnesses", issues)
        phase.update(observations)
        phase["owner_sha256"] = report["owner_sha256"]
        phase["case_count"] = len(report["cases"])
        phase["matched"] = not issues
        print("%s: %d historical tests, %d challenge tests, %d cases, %d differences" %
              (profile, observations["counts"]["historical"][0], observations["counts"]["challenge"][0],
               phase["case_count"], len(issues)), flush=True)
    if any(not phase["matched"] for phase in result["profiles"].values()):
        raise ValueError("observed results differ from baseline; see comparison.json")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--verify-only", action="store_true", help="verify every extracted file against the manifest")
    group.add_argument("--out", type=Path, help="new output directory outside the extraction")
    args = parser.parse_args()
    output = None
    result = {"schema": 1, "status": "failed", "profiles": {}}
    try:
        if args.out:
            output_path = args.out.resolve()
            if output_path == ROOT or ROOT in output_path.parents:
                raise ValueError("select a new output directory outside the package")
            output_path.mkdir(parents=True, exist_ok=False)
            output = output_path
        verified = verify_package()
        result["package_manifest_sha256"] = verified["manifest_sha256"]
        result["verified_files"] = verified["verified_files"]
        print("Verified %d package files. Manifest SHA-256 %s" %
              (verified["verified_files"], verified["manifest_sha256"]), flush=True)
        if output is not None:
            replay(output, result)
            if verify_package() != verified:
                raise ValueError("extracted package changed during replay")
        result["status"] = "ok"
        return 0
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        result["error"] = str(error)
        print("E6 verification failed: " + str(error), file=sys.stderr, flush=True)
        return 1
    finally:
        if output is not None:
            save(output / "comparison.json", result)


if __name__ == "__main__":
    sys.exit(main())

