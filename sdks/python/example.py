import time
from config_hotswap_sdk import ConfigHotswap

def on_change(key, value, operation):
    print(f"Config changed: {key} = {value} ({operation})")

def on_flag_change(key, value, operation):
    print(f"Feature flag changed: {key} = {value} ({operation})")

def main():
    client = ConfigHotswap(
        server_url="http://localhost:8080",
        namespace="default",
        token="YOUR_TOKEN_HERE"
    )

    client.on_any_change(on_change)
    client.on_change("feature.flag1", on_flag_change)

    try:
        client.init()

        time.sleep(2)

        print("All configs:", client.get_all())
        print("feature.flag1:", client.get("feature.flag1", False))
        print("db.connection:", client.get("db.connection", "default"))

        while True:
            time.sleep(5)
            print("Current configs:", client.get_all())
    except Exception as e:
        print(f"Error: {e}")

if __name__ == "__main__":
    main()
