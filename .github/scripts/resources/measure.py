"""Compares the memory and processor time of the example in `app` between GPUI and this fork.

Usage: measure.py GPUI_EXECUTABLE FORK_EXECUTABLE REPEATS
"""

import ctypes
import filecmp
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import psutil

gpui, fork = (str(Path(argument).resolve()) for argument in sys.argv[1:3])
repeats = int(sys.argv[3])
MEGABYTE = 1024 * 1024
if filecmp.cmp(gpui, fork, shallow=False):
    sys.exit("Both programs are the same file, so there is nothing to compare")


def cycles(process):
    count = ctypes.c_uint64()
    if not ctypes.windll.kernel32.QueryProcessCycleTime(ctypes.c_void_p(int(process)), ctypes.byref(count)):
        raise ctypes.WinError()
    return count.value


def cycles_per_second():
    this_process = -1
    started, first = time.perf_counter(), cycles(this_process)
    while time.perf_counter() - started < 0.5:
        pass
    return (cycles(this_process) - first) / (time.perf_counter() - started)


if sys.platform == "win32":
    CYCLES_PER_SECOND = cycles_per_second()


def processor_time(app, process):
    if sys.platform == "win32":
        # The times that Windows reports count whole ticks of 16 ms and miss shorter work.
        return cycles(app._handle) / CYCLES_PER_SECOND
    times = process.cpu_times()
    return times.user + times.system


def memory(process):
    """The memory that only this process uses, and all that it has in physical memory."""
    if sys.platform == "darwin":
        # Includes what Metal allocated for the process, which the resident size doesn't.
        report = subprocess.run(["sudo", "footprint", str(process.pid)], capture_output=True, text=True).stdout
        found = re.search(r"phys_footprint: ([\d.]+) (KB|MB|GB)", report)
        if not found:
            sys.exit(f"footprint says: {report}")
        own = float(found[1]) * {"KB": 1 / 1024, "MB": 1, "GB": 1024}[found[2]]
    elif sys.platform == "win32":
        own = process.memory_info().private / MEGABYTE
    else:
        own = process.memory_full_info().uss / MEGABYTE
    return own, process.memory_info().rss / MEGABYTE


def run(executable, mode):
    samples = {}
    with subprocess.Popen([executable, mode], stdout=subprocess.PIPE, text=True) as app:
        process = psutil.Process(app.pid)
        for line in app.stdout:
            name, frames = line.split()
            samples[name] = (time.perf_counter(), processor_time(app, process), int(frames))
            if name == "animated":
                still_memory = memory(process)
            if name == "end":
                animated_memory = memory(process)
                break
        app.stdout.read()
        app.wait(timeout=30)
    if app.returncode:
        sys.exit(f"{executable} {mode} exited with {app.returncode}")

    def between(first, last):
        (start, cpu_start, frames_start), (end, cpu_end, frames_end) = samples[first], samples[last]
        return end - start, cpu_end - cpu_start, frames_end - frames_start

    seconds, cpu, frames = between("still", "animated")
    result = {"processor while still, %": 100 * cpu / seconds, "frames drawn while still": frames}
    seconds, cpu, frames = between("animated", "end")
    result |= {
        "frames per second": frames / seconds,
        "processor time per frame, ms": 1000 * cpu / max(frames, 1),
        "processor while animated, %": 100 * cpu / seconds,
        "own memory while still, MB": still_memory[0],
        "own memory after animating, MB": animated_memory[0],
        "resident memory after animating, MB": animated_memory[1],
    }
    return result


def size(executable):
    with tempfile.TemporaryDirectory() as directory:
        copy = shutil.copy(executable, Path(directory) / "app")
        if sys.platform != "win32":
            subprocess.run(["strip", copy], check=True)
        return Path(copy).stat().st_size / MEGABYTE


variants = {"GPUI": (gpui, "plain"), "fork": (fork, "plain"), "fork with glass": (fork, "glass")}
results = {name: [] for name in variants}
for _ in range(repeats):
    for name, (executable, mode) in variants.items():
        results[name].append(run(executable, mode))

print(f"| | {' | '.join(variants)} |\n|---|{'---|' * len(variants)}")
sizes = {name: size(executable) for name, (executable, _) in variants.items()}
print(f"| size of the program, MB | {' | '.join(f'{value:.2f}' for value in sizes.values())} |")
for key in results["GPUI"][0]:
    cells = []
    for runs in results.values():
        values = [run[key] for run in runs]
        cells.append(f"{statistics.median(values):.1f} ({min(values):.1f}–{max(values):.1f})")
    print(f"| {key} | {' | '.join(cells)} |")
