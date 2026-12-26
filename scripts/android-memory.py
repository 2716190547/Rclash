#!/usr/bin/env python3
"""Sample an already running Rclash process without changing the window or VPN."""

import argparse
import re
import statistics
import subprocess
import time

PACKAGE = "com.rclash.remote"
LIMIT_MIB = {"foreground": 120, "background": 50}


def sample():
    try:
        report = subprocess.check_output(
            ["adb", "shell", "dumpsys", "meminfo", "-s", PACKAGE],
            text=True, timeout=15,
        )
    except FileNotFoundError:
        raise SystemExit("找不到 adb，请将 Android SDK platform-tools 加入 PATH。")
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"无法读取 Android 内存统计。{error}")

    pids = re.findall(r"MEMINFO in pid (\d+)", report)
    if len(pids) != 1:
        raise SystemExit("未找到唯一的 Rclash 进程，请确认应用正在运行。")
    # Pick the first (PSS) column of each App Summary row. Older Android
    # releases label TOTAL PSS as TOTAL and omit the RSS column entirely.
    values = {}
    for key in ("TOTAL PSS", "TOTAL RSS", "Native Heap", "Graphics", "Java Heap", "Code"):
        label = r"TOTAL(?: PSS)?" if key == "TOTAL PSS" else key
        match = re.search(rf"\b{label}:[ \t]*(\d+)", report)
        if match:
            values[key] = int(match[1])
    if not values.get("TOTAL PSS"):
        raise SystemExit("系统未返回有效的 TOTAL PSS，无法判断是否达标。")
    return pids[0], values


def main():
    parser = argparse.ArgumentParser(description="在当前窗口状态连续采样三次，不操作设备界面。")
    parser.add_argument("stage", choices=LIMIT_MIB, help="当前窗口状态，由操作者指定")
    stage = parser.parse_args().stage
    samples = []
    first_pid = None
    for index in range(3):
        if index:
            time.sleep(5)
        pid, values = sample()
        if first_pid is not None and pid != first_pid:
            raise SystemExit("采样期间进程发生变化，请重新采样。")
        first_pid = pid
        samples.append(values)
        print(f"{stage}  PID {pid}  TOTAL PSS {values['TOTAL PSS'] / 1024:.2f} MiB", flush=True)

    print("三次采样中位数")
    medians = {
        key: statistics.median(row[key] for row in samples)
        for key in samples[0] if all(key in row for row in samples)
    }
    for key, median in medians.items():
        print(f"{key:<14} {median / 1024:8.2f} MiB")
    limit = LIMIT_MIB[stage]
    if medians["TOTAL PSS"] >= limit * 1024:
        raise SystemExit(f"未达标，目标为 TOTAL PSS < {limit} MiB。")
    print(f"达标，TOTAL PSS < {limit} MiB。")


if __name__ == "__main__":
    main()
