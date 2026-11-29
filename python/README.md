# sdoe

Design-of-experiments engine. The package holds the native library of the engine and a small ctypes interface to it.

```python
import sdoe

with sdoe.Engine() as engine:
    engine.call("project.example", {"name": "reactor"})
    reply = engine.call("analysis.fit", {"response": "6"})
    print(reply["ok"])
```

Each command takes a method name and a dict of parameters and returns a dict: `{"ok": True, "result": ..., "changed": bool, "revision": n}` or `{"ok": False, "error": "..."}`. The wheel includes `API.md` (under `sdoe-<version>.dist-info/licenses`) with the methods and parameters.
