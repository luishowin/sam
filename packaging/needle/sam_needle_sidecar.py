#!/usr/bin/env python3
"""Sam's local Needle sidecar.

One JSON object per line over a Unix socket:

    {"query": "...", "tools": [...], "system": "..."}
    {"call": {"name": "...", "arguments": {...}}, "confidence": null}

The sidecar never executes anything. It loads a pinned Cactus archive, asks
Needle for one call from the small tool subset in the request, and returns it.
Sam validates the call and policy decides.

Run it only inside the pinned environment built by the package. It has no
network code and no shell.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import signal
import socketserver
import sys
import threading
from collections import OrderedDict

import cactus


class Engine:
    """One copy of the weights, re-primed when the tool subset changes.

    The Cactus runtime binds a system prompt and a tool list with
    ``cactus_init``; the weights stay loaded across calls. Loading them once
    and re-priming costs about a second on a miss and nothing on a hit,
    where a new ``Cactus`` agent per subset spawns a worker process and
    reloads the weights (about 2.8 s and 170 MB each).

    This uses the runtime's internal loader, so it is pinned to the Cactus
    release the package installs. If those names move, ``main`` falls back
    to ``AgentCache``.
    """

    def __init__(self, weights: str, buffer_size: int = 65536) -> None:
        import ctypes

        from cactus import _worker
        from cactus.agent import runtime
        from cactus.agent.text import _confidence_head_present, _weight_generation

        # Without a trained head the runtime's confidence is not a probability
        # (a wrong call can score 1.0). Report it only when it means something.
        self.calibrated = _confidence_head_present(weights)
        self._lib = _worker._load_library(
            runtime._library_path(_weight_generation(weights))
        )
        with open(weights, "rb") as handle:
            data = handle.read()
        if self._lib.cactus_load(data, len(data)) < 0:
            raise RuntimeError(f"cactus_load failed for {weights}")
        self._buffer = ctypes.create_string_buffer(buffer_size)
        self._key: str | None = None
        # The first completion pays for allocation and page-in. Pay it here,
        # at login, not on the first question.
        # A real request primes about 400 tokens of tools, so warm at that size.
        warm = [
            {
                "name": f"warm.tool_{i}",
                "description": "Warm the runtime before the first question. " * 3,
                "parameters": {
                    "type": "object",
                    "properties": {"value": {"type": "string", "description": "Any text."}},
                    "required": ["value"],
                },
            }
            for i in range(7)
        ]
        self.complete(warm, None, "hello")

    def complete(self, tools: list[dict], system: str | None, query: str) -> dict:
        tools_json = json.dumps(tools, sort_keys=True, separators=(",", ":"))
        key = hashlib.sha256(f"{system or ''}|{tools_json}".encode()).hexdigest()
        if key != self._key:
            self._key = None
            if self._lib.cactus_init((system or "").encode(), tools_json.encode(), None) < 0:
                raise RuntimeError("cactus_init failed")
            self._key = key
        self._lib.cactus_reset()
        code = self._lib.cactus_complete(
            query.encode(), None, 0, 256, self._buffer, len(self._buffer)
        )
        if code < 0:
            raise RuntimeError(f"cactus_complete failed (code {code})")
        response = json.loads(self._buffer.value.decode("utf-8"))
        if not self.calibrated:
            response["confidence"] = None
        return response


class AgentCache:
    """The fallback: a small LRU of Cactus agents keyed by the tool subset.

    The model binds its tools at construction, so a different subset needs a
    different agent, and each agent is its own worker process.
    """

    def __init__(self, weights: str, limit: int = 2) -> None:
        self.weights = weights
        self.limit = limit
        self._agents: OrderedDict[str, cactus.Cactus] = OrderedDict()

    def complete(self, tools: list[dict], system: str | None, query: str) -> dict:
        raw = json.dumps(tools, sort_keys=True, separators=(",", ":"))
        key = hashlib.sha256(f"{system or ''}|{raw}".encode()).hexdigest()
        agent = self._agents.get(key)
        if agent is None:
            kwargs = {"tools": tools, "weights": self.weights, "stateless": True}
            if system:
                kwargs["system"] = system
                kwargs["auto_date"] = False
            agent = cactus.Cactus(**kwargs)
            self._agents[key] = agent
            while len(self._agents) > self.limit:
                self._agents.popitem(last=False)[1].close()
        self._agents.move_to_end(key)
        return agent.complete(query)


class Handler(socketserver.StreamRequestHandler):
    def handle(self) -> None:
        for line in self.rfile:
            line = line.strip()
            if not line:
                continue
            try:
                request = json.loads(line)
                query = request["query"]
                tools = request["tools"]
                system = request.get("system")
                if not isinstance(query, str) or not query.strip():
                    raise ValueError("query must be a non-empty string")
                if not isinstance(tools, list) or not (4 <= len(tools) <= 8):
                    raise ValueError("tools must contain 4 to 8 schemas")
                with self.server.model_lock:
                    response = self.server.model.complete(tools, system, query)
                calls = response.get("function_calls") or []
                call = calls[0] if calls else None
                reply = {
                    "call": call,
                    "confidence": response.get("confidence"),
                    "schema": request.get("fingerprint"),
                }
            except Exception as exc:  # noqa: BLE001 - keep the sidecar alive
                reply = {"call": None, "error": str(exc)}
            try:
                self.wfile.write(json.dumps(reply, separators=(",", ":")).encode() + b"\n")
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                # Sam stopped waiting and kept its deterministic row.
                return


class Server(socketserver.ThreadingUnixStreamServer):
    daemon_threads = True
    allow_reuse_address = True


def _stop(_signum, _frame) -> None:
    raise SystemExit(0)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--socket",
        default=os.path.join(
            os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "sam", "needle.sock"
        ),
    )
    parser.add_argument(
        "--weights",
        default=os.path.expanduser("~/.local/share/sam/needle/sam-needle.cact"),
    )
    parser.add_argument(
        "--warm", type=int, default=2, help="agents kept by the fallback cache"
    )
    args = parser.parse_args()

    if not os.path.isfile(args.weights):
        print(f"sam-needle: weights not found: {args.weights}", file=sys.stderr)
        return 2
    os.makedirs(os.path.dirname(args.socket), mode=0o700, exist_ok=True)
    try:
        os.unlink(args.socket)
    except FileNotFoundError:
        pass

    # Load before binding: Sam treats a present socket as a ready router.
    try:
        model = Engine(args.weights)
    except (ImportError, AttributeError, OSError, RuntimeError) as exc:
        print(f"sam-needle: direct engine unavailable ({exc}); using agents", file=sys.stderr)
        model = AgentCache(args.weights, args.warm)
    server = Server(args.socket, Handler)
    os.chmod(args.socket, 0o600)
    server.model = model
    server.model_lock = threading.Lock()
    signal.signal(signal.SIGTERM, _stop)
    try:
        server.serve_forever()
    finally:
        server.server_close()
        try:
            os.unlink(args.socket)
        except FileNotFoundError:
            pass
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
