"""Run an A/B contact trace on an API 37 emulator with both bench APKs installed."""

import argparse
import csv
import subprocess
from pathlib import Path

PACKAGE = "com.pacelai.stonenote.bench"


def fixture(rows, mode):
    lines = []
    for r in rows:
        if r["mode"] != mode:
            continue
        if r["valid"] != "true" or r["stop"] != "COMPLETE":
            raise ValueError(f"{mode}: need a complete trial")
        if r["action"] not in ("0", "2"):
            continue
        down = int(r["down_ns"])
        lines.append("\t".join((r["history_index"], r["history_size"],
                               str(int(r["event_ns"]) - down), str(int(r["entry_ns"]) - down),
                               r["x_px"], r["y_px"], r["pressure"])))
    if not 1 <= len(lines) <= 32768:
        raise ValueError(f"{mode}: invalid number of points")
    return ("\n".join(lines) + "\n").encode("ascii")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", help="emulator-NNNN")
    parser.add_argument("csv", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--adb", default="adb")
    args = parser.parse_args()
    if args.output.exists():
        parser.error("choose a new output file")

    def adb(*cmd, data=None):
        return subprocess.run([args.adb, "-s", args.serial, *cmd], input=data,
                              stdout=subprocess.PIPE, check=True, timeout=100).stdout

    if not args.serial.startswith("emulator-") or adb("shell", "getprop", "ro.kernel.qemu").strip() != b"1":
        parser.error("select an Android emulator")
    with args.csv.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f))
    try:
        adb("shell", "run-as", PACKAGE, "mkdir", "-p", "files")
        for mode in "AB":
            adb("shell", "-T", f"run-as {PACKAGE} sh -c 'cat > files/replay-{mode}.tsv'",
                data=fixture(rows, mode))
        log = adb("shell", "am", "instrument", "-w", "-e", "replay", "true",
                  "-e", "class", f"{PACKAGE}.ReplayTest",
                  f"{PACKAGE}.test/androidx.test.runner.AndroidJUnitRunner")
        print(log.decode(errors="replace"))
        if b"OK (1 test)" not in log:
            raise RuntimeError("replay failed")
        result = adb("exec-out", "run-as", PACKAGE, "cat", "files/replay-results.csv")
        if not result.startswith(b"mode,stop,valid,"):
            raise ValueError("missing replay export")
        with args.output.open("xb") as f:
            f.write(result)
    finally:
        adb("shell", "run-as", PACKAGE, "rm", "-f", "files/replay-A.tsv", "files/replay-B.tsv",
            "files/replay-results.csv")


if __name__ == "__main__":
    main()
