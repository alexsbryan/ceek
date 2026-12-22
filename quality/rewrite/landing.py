"""Optional ceek-breadth harness wrapper. Order handoffs after a recorded done."""

import json
import os
from pathlib import Path
import subprocess
import sys
import time


def ahead(rows, mine):
    # Every host sees the same queue order. Never wait on a later row, including
    # when more than one session finishes in the same Eutropia poll.
    earlier = []
    for row in rows:
        if row["row"] == mine:
            return earlier if row["state"] == "leased" else []
        if row["state"] == "leased" and row["age_s"] < 600:
            earlier.append(row["row"])
    return []


def handoff(mine, status, deadline, now=time.monotonic, pause=time.sleep):
    previous = []
    while now() < deadline:
        earlier = ahead(status(), mine)
        if not earlier:
            return
        if earlier != previous:
            print(f"ceek landing: {mine} waiting for {', '.join(earlier)}", file=sys.stderr, flush=True)
            previous = earlier
        pause(min(30, max(0, deadline - now())))
    print("ceek landing: wait budget exhausted, resuming normal landing", file=sys.stderr)


def status(executable):
    # This script is installed beside the queue's private config and state.
    host = Path(__file__).resolve().parent
    env = dict(os.environ, XDG_CONFIG_HOME=str(host / "config"), XDG_STATE_HOME=str(host / "state"))
    output = subprocess.check_output([executable, "status", "--json"], cwd=host, env=env, timeout=15)
    (queue,) = [q for q in json.loads(output)["queues"] if q["label"] == "ceek-breadth"]
    return queue["rows"]


def main(executable, harness):
    started = time.monotonic()
    code = subprocess.call(harness)
    # Fedora's harness can exit 143 after the gate wrote done. Eutropia
    # still lands that result. Keep its place in line and preserve the exit.
    if code not in (0, 143) or "EUTROPIA_RESULT" not in os.environ:
        return code
    try:
        result = Path(os.environ["EUTROPIA_RESULT"])
        if result.is_file() and result.read_text().strip() == "done":
            # Two earlier slots at most. Keep five minutes of the queue's
            # 90-minute session in reserve even if the implementation took longer.
            deadline = min(time.monotonic() + 1800, started + 5100)
            handoff(result.parent.parent.name, lambda: status(executable), deadline)
    except (OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError) as error:
        # Advisory only. Eutropia still merges, checks and fences the actual push.
        print(
            f"ceek landing: status unavailable ({type(error).__name__}), resuming normal landing",
            file=sys.stderr,
        )
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], sys.argv[2:]))
