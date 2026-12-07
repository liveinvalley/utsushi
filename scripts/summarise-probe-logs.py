#!/usr/bin/env python3
"""Prints the rows of docs/p0/matrix.md from utsushi-probe logs.

usage: summarise-probe-logs.py <platform directory>...

Each directory holds the .jsonl files of one platform; its name is the platform.
"""

import json
import sys
from collections import Counter
from pathlib import Path


def read(path):
    records = []
    lines = path.read_text(encoding="utf-8").splitlines()
    for number, line in enumerate(lines, 1):
        try:
            records.append(json.loads(line))
        except json.JSONDecodeError as error:
            # A killed process can leave half a line at the end, nowhere else.
            if number != len(lines):
                sys.exit(f"{path}:{number}: {error}")
            print(f"warning: {path}: last line is incomplete", file=sys.stderr)
    if not records or records[0].get("event") != "start":
        sys.exit(f"{path}: the first record is not a start record")
    return records


def table(title, header, rows):
    if rows:
        print(f"\n### {title}\n")
        print("| " + " | ".join(header) + " |")
        print("|" + "---|" * len(header))
        for row in sorted(rows, key=lambda row: [str(cell) for cell in row]):
            print("| " + " | ".join(str(cell).replace("|", "\\|") for cell in row) + " |")


def ending(records, exits):
    """How the process ended. `exits`: (pid, time, exit code) of launched probes."""
    start = records[0]
    later = [(t, code) for (pid, t, code) in exits if pid == start["pid"] and t >= start["time"]]
    code = f" (exit code {min(later)[1]})" if later else ""
    if any(r["event"] == "panic" for r in records):
        return "panic" + code
    if records[-1]["event"] == "end":
        return "normal" if records[-1]["ok"] else "failed" + code
    return f"**died after {records[-1]['ms'] / 1000:.0f} s**" + code


def capture_rows(platform, records, end):
    start = records[0]
    outputs = {r["output"] for r in records if r["event"] == "summary"}
    for output in sorted(outputs, key=lambda o: -1 if o is None else o) or [None]:
        mine = [r for r in records if r.get("output") == output]
        summaries = [r for r in mine if r["event"] == "summary"]
        total = Counter()
        # Not from the summaries: a killed process never writes its last one.
        errors = Counter(r["symbol"] or r["hresult"] for r in mine if r["event"] == "api_error")
        for s in summaries:
            for key in ("frames", "image_frames", "dirty_rects", "move_rects", "black_frames", "timeouts"):
                total[key] += s.get(key, 0)
        seconds = sum(s["window_ms"] for s in summaries) / 1000
        down = sum(s["window_ms"] for s in summaries if not s["up"]) / 1000
        # Short windows at the end of a run give meaningless rates.
        rates = [s.get("image_frames", 0) * 1000 / s["window_ms"] for s in summaries if s["window_ms"] >= 900]
        recoveries = [r for r in mine if r["event"] == "recovered" and r["cause"] != "start"]
        desktops = []
        for r in mine:
            if r["event"] in ("recovered", "summary"):
                name = r.get("desktop") or r.get("thread_desktop")
                if name and name not in desktops:
                    desktops.append(name)
        states = []
        for s in summaries:
            session = s["session"]
            text = f"{session.get('protocol')}/{session.get('state')}" if "error" not in session else "error"
            if text not in states:
                states.append(text)
        methods = sorted({r["method"] for r in mine if r["event"] == "dup_created"})
        if start["subcommand"] == "gdi":
            rects = "n/a"
            black = f"{total['black_frames']} of {total['frames']} frames"
        else:
            rects = f"{total['dirty_rects']} / {total['move_rects']}"
            snaps = [r for r in records if r["event"] == "snapshot" and f"-out{output}-" in (r["file"] or "")]
            black = f"{sum(s['black'] for s in snaps)} of {len(snaps)} snapshots"
        yield (
            platform,
            start["label"] or "-",
            start["subcommand"] if output is None else f"{start['subcommand']} output {output}",
            start["session_id"],
            ", ".join(states) or "-",
            "yes" if total["image_frames"] else "**no**",
            ", ".join(methods) or "-",
            f"{total['image_frames'] / seconds:.1f} / {max(rates, default=0):.0f}" if seconds else "-",
            rects,
            total["timeouts"],
            ", ".join(f"{name} x{n}" for name, n in sorted(errors.items())) or "none",
            f"{len(recoveries)}, max {max(r['after_ms'] for r in recoveries)} ms" if recoveries else "0",
            f"{down:.0f} of {seconds:.0f} s",
            ", ".join(desktops) or "-",
            black,
            end,
        )


def main(directories):
    captures, inputs, attention, machines = [], [], [], []
    for directory in map(Path, directories):
        platform = directory.resolve().name
        paths = sorted(directory.glob("*.jsonl"))
        if not paths:
            sys.exit(f"{directory}: no .jsonl files")
        logs = [read(path) for path in paths]
        exits = [
            (r["pid"], r["time"], r["exit_code"])
            for records in logs
            for r in records
            if r["event"] == "child_exited"
        ]
        for records in logs:
            start = records[0]
            label = start["label"] or "-"
            end = ending(records, exits)
            if start["subcommand"] in ("dup", "gdi"):
                captures += capture_rows(platform, records, end)
            elif start["subcommand"] == "input-test":
                keys = [r for r in records if r["event"] == "key"]
                moves = [r for r in records if r["event"] == "pointer"]
                desktop = next((r["desktop"] for r in records if r["event"] == "desktop_attached"), "-")
                inputs.append((
                    platform, label, start["session_id"], desktop,
                    f"{sum(k['sent'] for k in keys)} of {len(keys)}",
                    f"{sum(m['actual'] == m['expected'] for m in moves)} of {len(moves)}",
                    end,
                ))
            elif start["subcommand"] == "enum":
                names = [r for r in records if r["event"] == "adapter"]
                for a in names or [None]:
                    outs = [r for r in records if r["event"] == "output" and a and r["adapter"] == a["adapter"]]
                    layout = next((r for r in records if r["event"] == "keyboard_layout"), {})
                    machines.append((
                        platform, label, start["os_build"], start["architecture"], start["session_id"],
                        f"{a['description']} ({a['vendor_id']}:{a['device_id']})" if a else "none",
                        "; ".join(f"{o['name']} {o['desktop_coordinates']}" for o in outs) or "none",
                        layout.get("foreground") or layout.get("own_thread") or "-",
                    ))
            for i, r in enumerate(records):
                if r["event"] == "sas_policy":
                    rest = records[i:]
                    token = next((x for x in rest if x["event"] == "sas_token"), {})
                    failed = [x for x in rest if x["event"] == "api_error"]
                    sent = any(x["event"] == "sas_sent" for x in rest)
                    attention.append((
                        platform, r["time"], token.get("session", "-"), token.get("token", "-"),
                        r["SoftwareSASGeneration"],
                        "yes" if sent else "**no**",
                        next((f"{x['before']} -> {x['after']}" for x in rest if x["event"] == "sas_result"), "-"),
                        ", ".join(f"{x['function']}: {x['symbol'] or x['hresult']}" for x in failed) or "none",
                    ))
    table("Machines (`enum`)",
          ["Platform", "Label", "OS build", "Arch", "Session", "Adapter", "Outputs", "Keyboard layout"], machines)
    table("Capture (`dup`, `gdi`)",
          ["Platform", "Label", "Method", "Session", "Session state", "Works", "API", "Pictures/s avg / max",
           "Dirty / move rects", "Time-outs", "Errors", "Recoveries", "Down", "Desktops", "Black", "Process end"],
          captures)
    table("Input (`input-test`)",
          ["Platform", "Label", "Session", "Desktop", "Key events sent", "Pointer positions reached", "Process end"],
          inputs)
    table("Secure attention sequence (`sas`)",
          ["Platform", "Time (UTC)", "Session", "Token", "SoftwareSASGeneration", "Called", "Input desktop", "Errors"], attention)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main(sys.argv[1:])
