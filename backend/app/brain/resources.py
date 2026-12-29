"""Nonblocking resource samples, scoped to the Linux container when limited."""
import logging
import time
from pathlib import Path

import psutil

logger = logging.getLogger("gci.amygdala")


class ResourceMeter:
    def __init__(self, root=Path("/sys/fs/cgroup")):
        self.root = root
        self.previous = None
        self.last_cpu = 0.0
        self.source = None

    def _read(self, name):
        return (self.root / name).read_text(encoding="ascii").strip()

    def _cpu(self):
        quota, period = map(int, self._read("cpu.max").split())
        if quota <= 0 or period <= 0:
            raise ValueError("Invalid CPU quota")
        stats = dict(line.split() for line in self._read("cpu.stat").splitlines())
        used = int(stats["usage_usec"])
        now = time.monotonic()
        if self.previous is not None:
            then, prior = self.previous
            elapsed = now - then
            # Status requests between monitor ticks must not turn a short burst
            # into a false overload or reset the sampling interval.
            if elapsed < 1:
                return self.last_cpu
            capacity = elapsed * 1_000_000 * quota / period
            self.last_cpu = min(100.0, max(0.0, 100 * (used - prior) / capacity))
        self.previous = now, used
        return self.last_cpu

    def sample(self):
        try:
            cpu = self._cpu()
            cpu_source = "cgroup"
        except (OSError, KeyError, ValueError):
            self.previous = None
            self.last_cpu = 0.0
            cpu = psutil.cpu_percent(interval=None)
            cpu_source = "system"

        try:
            maximum = int(self._read("memory.max"))
            if maximum <= 0:
                raise ValueError("Invalid memory limit")
            current = int(self._read("memory.current"))
            # Inactive file cache is reclaimable under memory pressure.
            stats = dict(line.split() for line in self._read("memory.stat").splitlines())
            working = current - int(stats.get("inactive_file", "0"))
            memory = max(0.0, min(100.0, 100 * working / maximum))
            mem_source = "cgroup"
        except (OSError, ValueError):
            memory = psutil.virtual_memory().percent
            mem_source = "system"

        sources = cpu_source, mem_source
        if self.source != sources:
            logger.info("Resource monitor CPU=%s memory=%s", *sources)
            self.source = sources
        return round(cpu, 2), round(memory, 2)
