import urllib.request
import json

BASE_URL = "http://localhost:8080"

# Login
login_data = json.dumps({'username': 'admin', 'password': 'admin123'}).encode()
req = urllib.request.Request(f'{BASE_URL}/api/v1/login', 
                             data=login_data,
                             headers={'Content-Type': 'application/json'},
                             method='POST')
resp = urllib.request.urlopen(req)
login_result = json.loads(resp.read().decode())
token = login_result['token']
print(f"Token: {token[:50]}...")

# Test create config with error handling
try:
    config_data = json.dumps({
        'key': 'test.feature',
        'value': True,
        'change_description': 'Test config creation'
    }).encode()
    req = urllib.request.Request(
        f'{BASE_URL}/api/v1/admin/namespaces/default/configs',
        data=config_data,
        headers={
            'Content-Type': 'application/json',
            'Authorization': f'Bearer {token}'
        },
        method='POST')
    resp = urllib.request.urlopen(req)
    print('Create config:', json.dumps(json.loads(resp.read().decode()), indent=2))
except urllib.error.HTTPError as e:
    print(f"HTTP Error {e.code}: {e.read().decode()}")
except Exception as e:
    print(f"Error: {e}")

# Try listing namespaces first
try:
    req = urllib.request.Request(
        f'{BASE_URL}/api/v1/admin/namespaces',
        headers={'Authorization': f'Bearer {token}'})
    resp = urllib.request.urlopen(req)
    print('\nNamespaces:', json.dumps(json.loads(resp.read().decode()), indent=2))
except Exception as e:
    print(f"Error listing namespaces: {e}")

# Try getting all configs
try:
    req = urllib.request.Request(
        f'{BASE_URL}/api/v1/admin/namespaces/default/configs',
        headers={'Authorization': f'Bearer {token}'})
    resp = urllib.request.urlopen(req)
    print('\nAll configs:', json.dumps(json.loads(resp.read().decode()), indent=2))
except urllib.error.HTTPError as e:
    print(f"HTTP Error {e.code}: {e.read().decode()}")
