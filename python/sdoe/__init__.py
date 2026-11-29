"""sdoe - design-of-experiments engine.

The engine runs in a native library that comes with the package. Each command
takes a method name and a dict of parameters and returns the reply of the
engine, a dict:

    {"ok": True, "result": ..., "changed": bool, "revision": n}
    {"ok": False, "error": "..."}

The reply format, the methods and their parameters are the same as in the C
interface; see API.md.

    import sdoe
    with sdoe.Engine() as engine:
        engine.call("project.example", {"name": "reactor"})
        fit = engine.call("analysis.fit", {"response": "6"})
"""

import ctypes
import json
import os
import sys

__all__ = ["Engine", "version"]


def _load():
    here = os.path.dirname(os.path.abspath(__file__))
    name = "sdoe.dll" if sys.platform == "win32" else "libsdoe.dylib" if sys.platform == "darwin" else "libsdoe.so"
    lib = ctypes.CDLL(os.path.join(here, name))
    lib.sdoe_engine_new.restype = ctypes.c_void_p
    lib.sdoe_engine_free.argtypes = [ctypes.c_void_p]
    lib.sdoe_call.restype = ctypes.c_void_p
    lib.sdoe_call.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p]
    lib.sdoe_string_free.argtypes = [ctypes.c_void_p]
    lib.sdoe_version.restype = ctypes.c_void_p
    return lib


_lib = _load()


def _take(pointer):
    """Copies a string returned by the library and releases it."""
    if not pointer:
        raise RuntimeError("sdoe: the library returned no reply")
    try:
        return ctypes.string_at(pointer).decode("utf-8")
    finally:
        _lib.sdoe_string_free(pointer)


def version():
    """The version of the library."""
    return _take(_lib.sdoe_version())


class Engine:
    """An engine with its own project. Calls on one engine are serialised."""

    def __init__(self):
        self._handle = _lib.sdoe_engine_new()
        if not self._handle:
            raise RuntimeError("sdoe: cannot create an engine")

    def call(self, method, params=None):
        """Runs a command and returns the reply as a dict."""
        if not self._handle:
            raise ValueError("the engine is closed")
        text = None if params is None else json.dumps(params)
        reply = _lib.sdoe_call(self._handle, method.encode("utf-8"), None if text is None else text.encode("utf-8"))
        return json.loads(_take(reply))

    def close(self):
        """Releases the engine. Closing twice does nothing."""
        handle, self._handle = self._handle, None
        if handle:
            _lib.sdoe_engine_free(handle)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    def __del__(self):
        self.close()
