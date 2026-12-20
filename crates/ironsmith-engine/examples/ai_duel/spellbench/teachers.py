"""Generate a balanced set of training games with disjoint validation shuffles."""
import itertools
import json
import subprocess
import sys
from pathlib import Path

BOTS = ("oh2-r2s1-b512", "chains-a-c4-u1048576", "basilisk-3", "basilisk-4")


def record(binary, out, rounds):
    with subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as worker, Path(out).open("x") as dest:
        for i, (r, a, b) in enumerate(itertools.product(range(rounds), range(8), range(8))):
            bots = [BOTS[(a + b + r) % 4], BOTS[(a - b + r // 4) % 4]]
            print(json.dumps([981000 + i, [a, b], bots, True]), file=worker.stdin, flush=True)
            line = worker.stdout.readline()
            row = json.loads(line)
            if "error" in row:
                raise ValueError(row)
            print(line.strip(), file=dest, flush=True)
            if (i + 1) % 64 == 0:
                print(i + 1, flush=True)
        worker.stdin.close()


if __name__ == "__main__":
    record(sys.argv[1], sys.argv[2], int(sys.argv[3]))
