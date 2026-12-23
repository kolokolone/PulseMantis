"""Linux amd64 only. Install an irreversible syscall filter before parsing user code."""
import ctypes as c
import os
import resource
import sys


class Filter(c.Structure):
    _fields_ = [("op", c.c_ushort), ("yes", c.c_ubyte), ("no", c.c_ubyte), ("k", c.c_uint)]


class Program(c.Structure):
    _fields_ = [("length", c.c_ushort), ("instructions", c.POINTER(Filter))]


def restrict(replay=False):
    if sys.platform != "linux" or os.uname().machine != "x86_64" or os.getuid() == 0:
        raise RuntimeError
    for kind, limit in [(resource.RLIMIT_AS, 96 << 20), (resource.RLIMIT_CPU, 30 if replay else 2),
                        (resource.RLIMIT_CORE, 0), (resource.RLIMIT_FSIZE, 0),
                        (resource.RLIMIT_NOFILE, 4), (resource.RLIMIT_NPROC, 0)]:
        resource.setrlimit(kind, (limit, limit))
    # seccomp_data.arch then nr. No open, socket, exec, clone, ptrace or kill.
    rules = [Filter(0x20, 0, 0, 4), Filter(0x15, 1, 0, 0xc000003e),
             Filter(6, 0, 0, 0x80000000), Filter(0x20, 0, 0, 0)]
    # read/write on inherited pipes, memory, signals, time, futex and exit
    for nr in (0, 1, 9, 10, 11, 12, 13, 14, 15, 25, 28, 60, 202, 228, 231):
        rules.extend([Filter(0x15, 0, 1, nr), Filter(6, 0, 0, 0x7fff0000)])
    rules.append(Filter(6, 0, 0, 0x00050001))  # EPERM
    program = Program(len(rules), (Filter * len(rules))(*rules))
    libc = c.CDLL(None)
    if libc.prctl(38, 1, 0, 0, 0) or libc.prctl(22, 2, c.byref(program), 0, 0):
        raise RuntimeError
