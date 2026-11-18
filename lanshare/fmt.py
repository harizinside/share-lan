import argparse
import os
import re
import sys
import time


def human(n):
    n = float(n)
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if n < 1024 or unit == "TB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1024
    return f"{n:.1f} TB"


def parse_size(text):
    m = re.fullmatch(r"\s*(\d+(?:\.\d+)?)\s*([kmgt]?)b?\s*", str(text), re.I)
    if not m:
        raise argparse.ArgumentTypeError(f"couldn't parse size: {text!r} (example: 500M, 20G)")
    mult = {"": 1, "k": 1 << 10, "m": 1 << 20, "g": 1 << 30, "t": 1 << 40}[m.group(2).lower()]
    return int(float(m.group(1)) * mult)


def _setup_windows_console():
    """Make the Windows console render ANSI colors and Unicode symbols.

    Switches the console to the UTF-8 code page, enables Virtual Terminal
    processing, and reconfigures stdout/stderr to lossy UTF-8 so a symbol
    that still can't be represented degrades to '?' instead of crashing.
    A no-op that returns True everywhere else.
    """
    if sys.platform != "win32":
        return True
    try:
        import ctypes

        kernel32 = ctypes.windll.kernel32
        kernel32.SetConsoleOutputCP(65001)
        handle = kernel32.GetStdHandle(-11)  # STD_OUTPUT_HANDLE
        mode = ctypes.c_uint32()
        if not kernel32.GetConsoleMode(handle, ctypes.byref(mode)):
            return False
        if not kernel32.SetConsoleMode(handle, mode.value | 0x0004):  # ENABLE_VIRTUAL_TERMINAL_PROCESSING
            return False
    except (AttributeError, OSError):
        return False
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except (AttributeError, ValueError):
            pass
    return True


class C:
    """ANSI colors, automatically off when output is piped."""

    on = (
        sys.stdout.isatty()
        and os.environ.get("NO_COLOR") is None
        and _setup_windows_console()
    )

    @classmethod
    def _w(cls, code, s):
        return f"\033[{code}m{s}\033[0m" if cls.on else str(s)

    @classmethod
    def dim(cls, s):
        return cls._w("2", s)

    @classmethod
    def bold(cls, s):
        return cls._w("1", s)

    @classmethod
    def accent(cls, s):
        return cls._w("38;5;141", s)

    @classmethod
    def ok(cls, s):
        return cls._w("38;5;114", s)

    @classmethod
    def warn(cls, s):
        return cls._w("38;5;214", s)

    @classmethod
    def bad(cls, s):
        return cls._w("38;5;203", s)


def log(msg):
    print(f"{C.dim(time.strftime('%H:%M:%S'))}  {msg}", flush=True)


def die(msg):
    print(f"\n  {C.bad('✗')} {msg}\n", file=sys.stderr)
    sys.exit(1)
