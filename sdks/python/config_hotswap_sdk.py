import asyncio
import json
import threading
import time
from typing import Any, Callable, Dict, Optional

try:
    import websockets
    import aiohttp
except ImportError:
    raise ImportError("Please install required packages: pip install websockets aiohttp")


class ConfigHotswap:
    def __init__(
        self,
        server_url: str = "http://localhost:8080",
        namespace: str = "default",
        token: str = "sk_bd52b1edab9145afb5f2ed3da535d498",
        enable_websocket: bool = True,
        long_poll_timeout: int = 300,
    ):
        self.server_url = server_url
        self.namespace = namespace
        self.token = token
        self.enable_websocket = enable_websocket
        self.long_poll_timeout = long_poll_timeout
        self.config: Dict[str, Any] = {}
        self.version = 0
        self.listeners: Dict[str, list] = {}
        self.ws = None
        self._loop = None
        self._thread = None
        self._running = False
        self._reconnect_attempts = 0
        self._max_reconnect_attempts = 10

    async def _init(self):
        await self._load_snapshot()
        if self.enable_websocket:
            await self._connect_websocket()
        else:
            asyncio.create_task(self._start_long_polling())

    def init(self):
        self._loop = asyncio.new_event_loop()
        self._running = True
        self._thread = threading.Thread(target=self._run_event_loop, daemon=True)
        self._thread.start()
        self._loop.call_soon_threadsafe(
            lambda: asyncio.create_task(self._init())
        )

    def _run_event_loop(self):
        asyncio.set_event_loop(self._loop)
        self._loop.run_forever()

    async def _load_snapshot(self):
        try:
            async with aiohttp.ClientSession() as session:
                headers = {
                    "X-Config-Token": self.token,
                    "X-Namespace": self.namespace,
                }
                params = {"namespace": self.namespace}
                url = f"{self.server_url}/api/v1/sdk/snapshot"

                async with session.get(url, headers=headers, params=params) as resp:
                    if resp.status == 200:
                        data = await resp.json()
                        for item in data:
                            self.config[item["key"]] = item["value"]
                            self.version = max(self.version, item["version"])
                        print(f"[ConfigHotswap] Loaded {len(data)} config entries")
                    else:
                        raise Exception(f"HTTP {resp.status}: {await resp.text()}")
        except Exception as e:
            print(f"[ConfigHotswap] Failed to load snapshot: {e}")
            raise

    async def _connect_websocket(self):
        ws_url = self.server_url.replace("http://", "ws://").replace("https://", "wss://")
        ws_url = f"{ws_url}/ws"

        try:
            async with websockets.connect(ws_url) as ws:
                self.ws = ws
                self._reconnect_attempts = 0
                print("[ConfigHotswap] WebSocket connected")

                subscribe_msg = {
                    "action": "subscribe",
                    "payload": {
                        "namespace": self.namespace,
                        "token": self.token,
                    },
                }
                await ws.send(json.dumps(subscribe_msg))

                async for message in ws:
                    try:
                        msg = json.loads(message)
                        await self._handle_message(msg)
                    except Exception as e:
                        print(f"[ConfigHotswap] Failed to parse message: {e}")
        except Exception as e:
            print(f"[ConfigHotswap] WebSocket error: {e}")
            self.ws = None
            if self._running:
                await self._schedule_reconnect()

    async def _handle_message(self, msg):
        action = msg.get("action")
        payload = msg.get("payload")

        if action == "init":
            for item in payload:
                self.config[item["key"]] = item["value"]
                self.version = max(self.version, item["version"])

        elif action == "update":
            key = payload["key"]
            value = payload["value"]
            operation = payload["operation"]

            if operation == "delete":
                self.config.pop(key, None)
            else:
                self.config[key] = value

            self.version = max(self.version, payload["version"])
            self._notify_listeners(key, value, operation)
            print(f"[ConfigHotswap] Config updated: {key} (v{payload['version']})")

        elif action == "subscribed":
            print(f"[ConfigHotswap] Subscribed to namespace: {payload['namespace']}")

        elif action == "error":
            print(f"[ConfigHotswap] Server error: {payload.get('message')}")

    def _notify_listeners(self, key, value, operation):
        for cb in self.listeners.get(key, []):
            try:
                cb(key=key, value=value, operation=operation)
            except Exception as e:
                print(f"[ConfigHotswap] Listener error: {e}")

        for cb in self.listeners.get("*", []):
            try:
                cb(key=key, value=value, operation=operation)
            except Exception as e:
                print(f"[ConfigHotswap] Listener error: {e}")

    async def _schedule_reconnect(self):
        if self._reconnect_attempts >= self._max_reconnect_attempts:
            print("[ConfigHotswap] Max reconnect attempts reached, falling back to long polling")
            asyncio.create_task(self._start_long_polling())
            return

        delay = min(1000 * (2 ** self._reconnect_attempts), 30000) / 1000
        self._reconnect_attempts += 1

        print(f"[ConfigHotswap] Reconnecting in {delay}s (attempt {self._reconnect_attempts})")
        await asyncio.sleep(delay)
        await self._connect_websocket()

    async def _start_long_polling(self):
        print("[ConfigHotswap] Starting long polling as fallback")
        while self._running:
            try:
                async with aiohttp.ClientSession() as session:
                    headers = {
                        "X-Config-Token": self.token,
                        "X-Namespace": self.namespace,
                    }
                    params = {
                        "namespace": self.namespace,
                        "version": self.version,
                        "wait": self.long_poll_timeout,
                    }
                    url = f"{self.server_url}/api/v1/sdk/long-poll"

                    async with session.get(url, headers=headers, params=params, timeout=self.long_poll_timeout + 10) as resp:
                        if resp.status == 200:
                            data = await resp.json()
                            if data["has_changes"]:
                                for update in data["updates"]:
                                    key = update["key"]
                                    value = update["value"]
                                    operation = update["operation"]

                                    if operation == "delete":
                                        self.config.pop(key, None)
                                    else:
                                        self.config[key] = value

                                    self.version = max(self.version, update["version"])
                                    self._notify_listeners(key, value, operation)
                        else:
                            await asyncio.sleep(5)
            except Exception as e:
                print(f"[ConfigHotswap] Long poll error: {e}")
                await asyncio.sleep(5)

    def get(self, key: str, default: Any = None) -> Any:
        return self.config.get(key, default)

    def get_all(self) -> Dict[str, Any]:
        return self.config.copy()

    def on_change(self, key: str, callback: Callable):
        if key not in self.listeners:
            self.listeners[key] = []
        self.listeners[key].append(callback)

    def on_any_change(self, callback: Callable):
        self.on_change("*", callback)

    def close(self):
        self._running = False
        if self._loop:
            self._loop.call_soon_threadsafe(self._loop.stop)
        if self._thread:
            self._thread.join(timeout=1)
