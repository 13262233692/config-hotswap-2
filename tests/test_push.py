#!/usr/bin/env python3
import sys
import json
import time
import threading
import asyncio
import aiohttp
import websockets

BASE_URL = "http://localhost:8080"

async def test_websocket(sdk_token, namespace):
    ws_url = BASE_URL.replace("http://", "ws://") + "/ws"
    print(f"Connecting to WebSocket: {ws_url}")

    async with websockets.connect(ws_url) as ws:
        subscribe_msg = {
            "action": "subscribe",
            "payload": {
                "namespace": namespace,
                "token": sdk_token
            }
        }
        await ws.send(json.dumps(subscribe_msg))

        async def listen():
            async for message in ws:
                try:
                    msg = json.loads(message)
                    print(f"[WS] Received: {json.dumps(msg, indent=2)}")
                except Exception as e:
                    print(f"[WS] Parse error: {e}")

        listener = asyncio.create_task(listen())

        await asyncio.sleep(2)
        print("[WS] Sending ping...")
        await ws.send(json.dumps({"action": "ping"}))

        await asyncio.sleep(3)
        listener.cancel()
        try:
            await listener
        except asyncio.CancelledError:
            pass

async def test_sse(sdk_token, namespace):
    url = f"{BASE_URL}/sse/{namespace}"
    print(f"Connecting to SSE: {url}")

    headers = {"X-Config-Token": sdk_token}
    async with aiohttp.ClientSession() as session:
        async with session.get(url, headers=headers) as resp:
            count = 0
            async for line in resp.content:
                line = line.decode().strip()
                if line:
                    print(f"[SSE] {line}")
                    count += 1
                    if count >= 5:
                        break

async def test_long_poll(sdk_token, namespace):
    url = f"{BASE_URL}/api/v1/sdk/long-poll"
    print(f"Testing long poll: {url}")

    headers = {"X-Config-Token": sdk_token}
    params = {"namespace": namespace, "version": 0, "wait": 2}

    async with aiohttp.ClientSession() as session:
        start = time.time()
        async with session.get(url, headers=headers, params=params, timeout=5) as resp:
            data = await resp.json()
            elapsed = time.time() - start
            print(f"[Long Poll] Response in {elapsed:.2f}s:")
            print(json.dumps(data, indent=2))
            assert data["has_changes"] == True
            assert len(data["updates"]) > 0

def main():
    if len(sys.argv) < 3:
        print("Usage: python test_push.py <sdk_token> <namespace>")
        sys.exit(1)

    sdk_token = sys.argv[1]
    namespace = sys.argv[2]

    print("=== Push Mechanism Tests ===")
    print()

    print("1. Testing WebSocket...")
    asyncio.run(test_websocket(sdk_token, namespace))
    print()

    print("2. Testing SSE...")
    try:
        asyncio.run(test_sse(sdk_token, namespace))
    except Exception as e:
        print(f"[SSE] Test skipped: {e}")
    print()

    print("3. Testing Long Polling...")
    asyncio.run(test_long_poll(sdk_token, namespace))
    print()

    print("=== All tests completed ===")

if __name__ == "__main__":
    main()
