from types import SimpleNamespace
from unittest.mock import patch

import pytest

from app.brain.resources import ResourceMeter


def setup_limits(root):
    for name, value in {
        "cpu.max": "15000 100000",
        "cpu.stat": "usage_usec 123456",
        "memory.max": "1000",
        "memory.current": "950",
        "memory.stat": "inactive_file 500",
    }.items():
        (root / name).write_text(value)
    return ResourceMeter(root)


@pytest.mark.parametrize("used,expected", [(30000, 2), (1350000, 90), (1800000, 100), (-1, 0)])
def test_quota_and_working_set(tmp_path, used, expected):
    meter = setup_limits(tmp_path)
    with patch("app.brain.resources.time", monotonic=lambda: 0):
        assert meter.sample() == (0, 45)
    (tmp_path / "cpu.stat").write_text(f"usage_usec {123456+used}")
    with patch("app.brain.resources.time", monotonic=lambda: 10):
        assert meter.sample() == (expected, 45)


def test_extra_status_read_does_not_change_baseline(tmp_path):
    meter = setup_limits(tmp_path)
    with patch("app.brain.resources.time") as timer:
        timer.monotonic.side_effect = [0, 0.1, 10]
        meter.sample()
        (tmp_path / "cpu.stat").write_text("usage_usec 273456")
        assert meter.sample()[0] == 0
        assert meter.sample()[0] == 10


@pytest.mark.parametrize("invalid", ["max 100000", "0 100000", "broken"])
def test_unlimited_cpu_preserves_memory_limit(tmp_path, invalid):
    meter = setup_limits(tmp_path)
    (tmp_path / "cpu.max").write_text(invalid)
    with patch("app.brain.resources.psutil.cpu_percent", return_value=23) as cpu:
        assert meter.sample() == (23, 45)
        cpu.assert_called_once_with(interval=None)


def test_host_fallback(tmp_path):
    with patch("app.brain.resources.psutil.cpu_percent", return_value=2), \
            patch("app.brain.resources.psutil.virtual_memory", return_value=SimpleNamespace(percent=40)):
        assert ResourceMeter(tmp_path).sample() == (2, 40)
