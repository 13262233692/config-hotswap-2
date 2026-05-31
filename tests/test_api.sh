#!/bin/bash
set -e

echo "=== Config Hotswap Test Script ==="

BASE_URL="http://localhost:8080"
NAMESPACE="default"

echo ""
echo "1. Testing health endpoint..."
curl -s $BASE_URL/health | python3 -m json.tool

echo ""
echo "2. Logging in as admin..."
LOGIN_RESPONSE=$(curl -s -X POST $BASE_URL/api/v1/login \
  -H "Content-Type: application/json" \
  -d '{"username": "admin", "password": "admin123"}')
echo $LOGIN_RESPONSE | python3 -m json.tool

TOKEN=$(echo $LOGIN_RESPONSE | python3 -c "import sys, json; print(json.load(sys.stdin)['token'])")
echo "Token: $TOKEN"

echo ""
echo "3. Creating config entries..."
curl -s -X POST $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "key": "db.connection",
    "value": "postgres://localhost:5432/mydb",
    "change_description": "Initial database connection"
  }' | python3 -m json.tool

curl -s -X POST $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "key": "feature.flag1",
    "value": true,
    "change_description": "Initial feature flag"
  }' | python3 -m json.tool

curl -s -X POST $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "key": "app.timeout",
    "value": 30,
    "change_description": "App timeout setting"
  }' | python3 -m json.tool

echo ""
echo "4. Getting all configs..."
curl -s $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs \
  -H "Authorization: Bearer $TOKEN" | python3 -m json.tool

echo ""
echo "5. Creating SDK token..."
TOKEN_RESPONSE=$(curl -s -X POST $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/tokens \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "name": "test-sdk-token",
    "permissions": "read",
    "expires_at": null
  }')
echo $TOKEN_RESPONSE | python3 -m json.tool
SDK_TOKEN=$(echo $TOKEN_RESPONSE | python3 -c "import sys, json; print(json.load(sys.stdin)['token'])")
echo "SDK Token: $SDK_TOKEN"

echo ""
echo "6. Testing SDK snapshot endpoint..."
curl -s $BASE_URL/api/v1/sdk/snapshot?namespace=$NAMESPACE \
  -H "X-Config-Token: $SDK_TOKEN" | python3 -m json.tool

echo ""
echo "7. Testing SDK long poll endpoint (non-blocking)..."
curl -s -m 2 "$BASE_URL/api/v1/sdk/long-poll?namespace=$NAMESPACE&version=0&wait=1" \
  -H "X-Config-Token: $SDK_TOKEN" | python3 -m json.tool || echo "Timeout (expected)"

echo ""
echo "8. Updating config..."
curl -s -X PUT $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs/feature.flag1 \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{
    "value": false,
    "change_description": "Disable feature flag"
  }' | python3 -m json.tool

echo ""
echo "9. Getting config versions..."
curl -s $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs/feature.flag1/versions \
  -H "Authorization: Bearer $TOKEN" | python3 -m json.tool

echo ""
echo "10. Rolling back to version 1..."
curl -s -X POST $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs/feature.flag1/rollback \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"target_version": 1}' | python3 -m json.tool

echo ""
echo "11. Getting rolled back config..."
curl -s $BASE_URL/api/v1/admin/namespaces/$NAMESPACE/configs/feature.flag1 \
  -H "Authorization: Bearer $TOKEN" | python3 -m json.tool

echo ""
echo "12. Generating Node.js SDK..."
curl -s "$BASE_URL/api/v1/admin/sdk/generate/nodejs?server_url=http://localhost:8080&namespace=$NAMESPACE&token=$SDK_TOKEN"

echo ""
echo "13. Generating Python SDK..."
curl -s "$BASE_URL/api/v1/admin/sdk/generate/python?server_url=http://localhost:8080&namespace=$NAMESPACE&token=$SDK_TOKEN" | head -30

echo ""
echo "14. Testing SSE endpoint (press Ctrl+C to stop)..."
echo "curl -H \"X-Config-Token: $SDK_TOKEN\" $BASE_URL/sse/$NAMESPACE"

echo ""
echo "=== Test Complete ==="
echo ""
echo "Useful commands:"
echo "  # Start server"
echo "  cargo run -- --bind 0.0.0.0:8080"
echo ""
echo "  # Watch WebSocket traffic"
echo "  wscat -c ws://localhost:8080/ws"
echo ""
echo "  # SDK tokens:"
echo "  Admin token: $TOKEN"
echo "  SDK token: $SDK_TOKEN"
