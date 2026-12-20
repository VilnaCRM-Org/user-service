#!/usr/bin/env python3
"""Run the QA cases against the running stack and write results.json.

Usage: python3 tests/qa/run_qa.py [--only PREFIX[,PREFIX]] [--workers N] [--out results.json]
Cases run in two phases: the parallel ones in a thread pool, then the serial ones (mailbox, dependency failure) one at a time.
"""
import argparse
import glob
import importlib
import json
import os
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import qa_lib  # noqa: E402
from registry import CASES  # noqa: E402


def load():
    for f in sorted(glob.glob(os.path.join(os.path.dirname(os.path.abspath(__file__)), "cases_*.py"))):
        importlib.import_module(os.path.basename(f)[:-3])


def run_one(c):
    qa_lib._ctx.case = c.id
    t0 = time.time()
    try:
        c.fn()
        c.result = "PASS"
    except qa_lib.Skip as e:
        c.result, c.detail = "BLOCKED", str(e)
    except AssertionError as e:
        c.result = "KNOWN-FAIL" if "KNOWN" in c.tags else "FAIL"
        c.detail = str(e)[:600]
    except Exception as e:  # noqa: BLE001
        c.result = "ERROR"
        c.detail = (type(e).__name__ + ": " + str(e))[:300] + " | " + traceback.format_exc().splitlines()[-3].strip()
    c.seconds = round(time.time() - t0, 2)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="")
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--out", default="results.json")
    a = ap.parse_args()
    load()
    sel = [c for c in CASES if not a.only or any(c.id.startswith(p) for p in a.only.split(","))]
    par = [c for c in sel if not c.serial]
    serial_cases = [c for c in sel if c.serial]
    with ThreadPoolExecutor(max_workers=a.workers) as ex:
        list(ex.map(run_one, par))
    for c in serial_cases:
        run_one(c)
    out = {c.id: {"result": c.result, "detail": c.detail, "seconds": c.seconds} for c in sel}
    json.dump({"run": qa_lib.RUN, "results": out, "contract": qa_lib.CONTRACT_FINDINGS, "observed": sorted(qa_lib.OBSERVED)}, open(a.out, "w"), indent=1)
    from collections import Counter
    print(Counter(c.result for c in sel))
    for c in sel:
        if c.result in ("FAIL", "ERROR", "BLOCKED", "KNOWN-FAIL"):
            print(f"{c.result:10} {c.id} {c.title}\n           {c.detail[:300]}")


if __name__ == "__main__":
    main()
