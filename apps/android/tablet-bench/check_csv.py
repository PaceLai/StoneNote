"""Check a Tablet Bench 0.0.2 export independently of the Android summary."""

import argparse
import csv
from itertools import groupby
from math import ceil
from pathlib import Path


def check(condition, message):
    if not condition:
        raise ValueError(message)


def hz(times):
    span = times[-1] - times[0]
    return (len(times) - 1) * 1e9 / span if span > 0 else 0


def timing(label, values):
    values = sorted(values)
    if values:
        ranks = (ceil(len(values) * p / 100) - 1 for p in (50, 95, 99, 100))
        print(f"  {label} ms P50/P95/P99/max", *(f"{values[i]/1e6:.3f}" for i in ranks))


def analyze(rows):
    head = rows[0]
    mode = head["mode"]
    live = head["live"] == "true"
    refresh = float(head["refresh_hz"])
    print(f"{mode} {head['model']} / {head['device_name']} live={live} "
          f"request={head['requested_hz']} Hz reported={refresh:g} Hz")
    print(f"  {head['stop']} valid={head['valid']} rows={len(rows)} "
          f"Rust={head['consumed']}/{head['sent']} skipped={head['skipped']} {head['failure']}")
    check(mode in ("A", "B") and head["unbuffered_requested"] == str(mode == "B").lower(),
          "mode/request mismatch")
    constant = list(head)[:22] + list(head)[39:46]
    sent = 0
    for seq, r in enumerate(rows, 1):
        check(all(head[k] == r[k] for k in constant), f"{mode} row {seq}: metadata changed")
        check(int(r["seq"]) == seq, f"{mode} row {seq}: sequence")
        for k in ("batch", "history_index", "history_size", "event_ns", "entry_ns", "age_ns",
                  "queued_ns", "taken_ns", "vsync_ns", "draw_start_ns", "submit_ns"):
            r[k] = int(r[k])
        event, entry = r["event_ns"], r["entry_ns"]
        dt = event - int(r["down_ns"])
        contact = r["action"] in ("0", "2")
        phase = ("end" if not contact else "warmup" if dt < 3_000_000_000 else
                 "record" if dt < 23_000_000_000 else "tail")
        check(phase == r["phase"] and entry - event == r["age_ns"], f"{mode} row {seq}: time")
        queued, taken = r["queued_ns"], r["taken_ns"]
        vsync, start, submit = r["vsync_ns"], r["draw_start_ns"], r["submit_ns"]
        if live and contact and not (int(r["flags"]) & 0x20):
            sent += 1
            check(entry <= queued <= taken, f"{mode} row {seq}: queue order")
        else:
            check(queued == taken == 0, f"{mode} row {seq}: unexpected queue")
        if vsync or start or submit:
            check(r["current"] == "true" and 0 < taken <= start <= submit and vsync > 0,
                  f"{mode} row {seq}: frame timestamps")
    for n, (batch, items) in enumerate(groupby(rows, lambda r: r["batch"]), 1):
        group = list(items)
        check(n == batch and all(
            r["history_index"] == i and r["history_size"] == len(group) - 1 and
            r["current"] == str(i == len(group) - 1).lower() and
            all(r[k] == group[0][k] for k in ("entry_ns", "action", "queued_ns", "taken_ns"))
            for i, r in enumerate(group)), f"{mode} batch {n}: history")
    check(sent == int(head["sent"]) == int(head["consumed"]), f"{mode}: Rust count mismatch")
    if live:
        last = next((r for r in reversed(rows) if r["queued_ns"]), None)
        check(last and last["submit_ns"], f"{mode}: missing final submission")
    rec = [r for r in rows if r["phase"] == "record"]
    cur = [r for r in rec if r["current"] == "true"]
    frames = [r for r in cur if r["submit_ns"]]
    check(head["stop"] == "COMPLETE" and not head["failure"] and len(cur) >= 2,
          f"{mode}: incomplete trial")
    times = [r["event_ns"] for r in rec]
    gaps = [b - a for a, b in zip(times, times[1:])]
    entries = [r["entry_ns"] for r in cur]
    check(min(gaps) >= 0 and times[-1] - times[0] >= 19_000_000_000 and hz(entries) > 0
          and head["valid"] == "true", f"{mode}: invalid interval")
    print(f"  record={len(rec)} current={len(cur)} history={len(rec)-len(cur)} "
          f"samples={hz(times):.3f} Hz callbacks={hz(entries):.3f} Hz maxGap={max(gaps)/1e6:.3f} ms")
    timing("entry", [r["age_ns"] for r in cur])
    if live:
        check(len(frames) > 1 and refresh > 0, f"{mode}: insufficient frames")
        submits = [r["submit_ns"] for r in frames]
        vsyncs = [r["vsync_ns"] for r in frames]
        check(all(a < b for a, b in zip(submits, submits[1:])), f"{mode}: submission order")
        draw = [r["submit_ns"] - r["draw_start_ns"] for r in frames]
        over = sum(t > 1e9 / refresh for t in draw)
        print(f"  frames={len(frames)} vsync={hz(vsyncs):.3f} Hz submit={hz(submits):.3f} Hz "
              f"over={over} ({100*over/len(draw):.3f}%)")
        timing("queue", [r["taken_ns"] - r["queued_ns"] for r in cur])
        timing("latest entry to draw", [r["draw_start_ns"] - r["entry_ns"] for r in frames])
        timing("latest at submit", [r["submit_ns"] - r["event_ns"] for r in frames])
        timing("draw", draw)
        timing("submit interval", [b - a for a, b in zip(submits, submits[1:])])
        # Each successful submission marks the last point consumed by a FIFO
        # worker. A frame marked on a tail row can still include record points.
        first_submit_ages = []
        frame = None
        for r in reversed(rows):
            if r["submit_ns"]:
                frame = r
            if r["phase"] == "record":
                check(frame is not None and 0 < r["taken_ns"] <= frame["draw_start_ns"],
                      f"{mode} row {r['seq']}: no covering frame")
                first_submit_ages.append(frame["submit_ns"] - r["event_ns"])
        timing("all points at first submit", first_submit_ages)
    return tuple(head[k] for k in ("model", "sdk", "device_id", "device_name", "vendor_id",
                 "product_id", "source", "tool", "rotation", "width_px", "height_px", "density",
                 "live", "adapter", "requested_hz", "refresh_hz"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    args = parser.parse_args()
    with args.csv.open(encoding="utf-8-sig", newline="") as source:
        reader = csv.DictReader(source)
        check(len(reader.fieldnames or []) == 51, "expected 51 columns from version 0.0.2")
        modes = {}
        for row in reader:
            check(None not in row and None not in row.values(), "wrong column count")
            modes.setdefault(row["mode"], []).append(row)
    check(bool(modes), "empty CSV")
    if any(rows[0]["device_name"].startswith("Replay") for rows in modes.values()):
        print("REPLAY: scheduled batches only. Input timing is simulated.")
    settings = [analyze(modes[m]) for m in sorted(modes)]
    if len(settings) == 2 and settings[0] != settings[1]:
        print("WARNING: different devices or settings. Do not use as a matched pair.")


if __name__ == "__main__":
    main()
