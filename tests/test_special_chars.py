import urllib.request
import urllib.parse
import json
import time

BASE_URL = "http://localhost:8080"

def api_request(method, path, data=None, headers=None, token=None):
    url = f"{BASE_URL}{path}"
    req_headers = {"Content-Type": "application/json"}
    if headers:
        req_headers.update(headers)
    if token:
        req_headers["Authorization"] = f"Bearer {token}"
    
    body = None
    if data:
        body = json.dumps(data).encode('utf-8')
    
    req = urllib.request.Request(url, data=body, method=method, headers=req_headers)
    try:
        with urllib.request.urlopen(req) as resp:
            return resp.status, json.loads(resp.read().decode('utf-8'))
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read().decode('utf-8'))

print("=" * 60)
print("测试：配置值包含特殊字符$和{")
print("=" * 60)

# 1. 登录获取token
print("\n1. 管理员登录...")
status, resp = api_request("POST", "/api/v1/login", {"username": "admin", "password": "admin123"})
assert status == 200, f"登录失败: {resp}"
admin_token = resp["token"]
print(f"   ✓ 登录成功")

# 2. 创建命名空间
print("\n2. 确保存在default命名空间...")
status, resp = api_request("GET", "/api/v1/admin/namespaces", token=admin_token)
assert status == 200, f"获取命名空间失败: {resp}"
print(f"   ✓ 命名空间列表获取成功")

# 3. 生成SDK token
print("\n3. 生成SDK token...")
status, resp = api_request("POST", "/api/v1/admin/namespaces/default/tokens", {"name": "test", "permissions": "read"}, token=admin_token)
assert status == 200, f"生成SDK token失败: {resp}"
sdk_token = resp["token"]
print(f"   ✓ SDK token: {sdk_token}")

# 4. 创建包含特殊字符的配置
print("\n4. 创建包含特殊字符的配置...")
special_configs = [
    {"key": "test_simple_var", "value": "Hello ${name}", "description": "简单变量替换"},
    {"key": "test_nested", "value": "${outer.${inner}}", "description": "嵌套变量"},
    {"key": "test_multiple", "value": "${a} + ${b} = ${c}", "description": "多个变量"},
    {"key": "test_mixed", "value": "Price: $100 + ${tax}%", "description": "混合$和变量"},
    {"key": "test_braces", "value": "{json: ${value}}", "description": "包含大括号"},
    {"key": "test_complex", "value": "export const URL = '${PROTOCOL}://${HOST}:${PORT}'", "description": "复杂模板"},
    {"key": "test_escaped", "value": "Use \\${var} for variables", "description": "转义的变量"},
]

# 先尝试清理可能存在的测试配置
for config in special_configs:
    status, _ = api_request("DELETE", f"/api/v1/admin/namespaces/default/configs/{config['key']}", token=admin_token)

for config in special_configs:
    status, resp = api_request("POST", "/api/v1/admin/namespaces/default/configs", 
                              {"key": config["key"], 
                               "value": config["value"], 
                               "description": config["description"]}, 
                              token=admin_token)
    assert status == 200, f"创建配置失败 {config['key']}: {resp}"
    print(f"   ✓ 创建: {config['key']} = {config['value']!r}")

# 5. 通过SDK API读取配置并验证
print("\n5. 通过SDK API读取配置并验证...")
sdk_headers = {"X-Config-Token": sdk_token, "X-Namespace": "default"}

for config in special_configs:
    status, resp = api_request("GET", f"/api/v1/sdk/configs/{config['key']}", 
                              headers=sdk_headers)
    assert status == 200, f"读取配置失败 {config['key']}: {resp}"
    actual_value = resp["value"]
    expected_value = config["value"]
    match = actual_value == expected_value
    status_str = "✓" if match else "✗"
    print(f"   {status_str} {config['key']}:")
    print(f"     期望: {expected_value!r}")
    print(f"     实际: {actual_value!r}")
    if not match:
        print(f"     差异: {expected_value!r} != {actual_value!r}")
        raise AssertionError(f"配置值不匹配: {config['key']}")

# 6. 测试SDK快照接口
print("\n6. 测试SDK快照接口...")
status, resp = api_request("GET", "/api/v1/sdk/snapshot", headers=sdk_headers)
assert status == 200, f"获取快照失败: {resp}"

snapshot_values = {item["key"]: item["value"] for item in resp}
for config in special_configs:
    actual_value = snapshot_values.get(config["key"])
    expected_value = config["value"]
    match = actual_value == expected_value
    status_str = "✓" if match else "✗"
    print(f"   {status_str} {config['key']}: {'匹配' if match else '不匹配'}")
    if not match:
        print(f"     期望: {expected_value!r}, 实际: {actual_value!r}")
        raise AssertionError(f"快照值不匹配: {config['key']}")

# 7. 测试配置更新
print("\n7. 测试更新包含特殊字符的配置...")
updated_value = "Updated ${new_var} with ${another}"
status, resp = api_request("PUT", "/api/v1/admin/namespaces/default/configs/test_simple_var", 
                          {"value": updated_value, "description": "updated"}, 
                          token=admin_token)
assert status == 200, f"更新配置失败: {resp}"
print(f"   ✓ 更新配置: test_simple_var = {updated_value!r}")

# 验证更新后的值
status, resp = api_request("GET", "/api/v1/sdk/configs/test_simple_var", headers=sdk_headers)
assert status == 200, f"读取配置失败: {resp}"
assert resp["value"] == updated_value, f"更新后值不匹配: {resp['value']!r} != {updated_value!r}"
print(f"   ✓ 验证更新后的值: {resp['value']!r}")

# 8. 清理测试配置
print("\n8. 清理测试配置...")
for config in special_configs:
    status, resp = api_request("DELETE", f"/api/v1/admin/namespaces/default/configs/{config['key']}", token=admin_token)
    assert status == 200, f"删除配置失败 {config['key']}: {resp}"
print(f"   ✓ 清理完成")

print("\n" + "=" * 60)
print("✅ 所有特殊字符测试通过！")
print("=" * 60)
