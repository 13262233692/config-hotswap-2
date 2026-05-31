use std::collections::HashMap;

#[derive(Clone, Copy)]
pub enum SdkLanguage {
    NodeJs,
    Python,
    Rust,
}

impl SdkLanguage {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "nodejs" | "node" | "javascript" | "js" => Some(SdkLanguage::NodeJs),
            "python" | "py" => Some(SdkLanguage::Python),
            "rust" | "rs" => Some(SdkLanguage::Rust),
            _ => None,
        }
    }

    pub fn file_extension(&self) -> &'static str {
        match self {
            SdkLanguage::NodeJs => "js",
            SdkLanguage::Python => "py",
            SdkLanguage::Rust => "rs",
        }
    }
}

pub struct SdkGenerator {
    pub server_url: String,
    pub namespace: String,
    pub token: String,
}

impl SdkGenerator {
    pub fn new(server_url: &str, namespace: &str, token: &str) -> Self {
        Self {
            server_url: server_url.to_string(),
            namespace: namespace.to_string(),
            token: token.to_string(),
        }
    }

    pub fn generate(&self, lang: SdkLanguage) -> String {
        match lang {
            SdkLanguage::NodeJs => self.generate_nodejs(),
            SdkLanguage::Python => self.generate_python(),
            SdkLanguage::Rust => self.generate_rust(),
        }
    }

    fn generate_nodejs(&self) -> String {
        format!(
            r#"const {{ WebSocket }} = require('ws');
const axios = require('axios');

class ConfigHotswap {{
  constructor(options = {{}}) {{
    this.serverUrl = options.serverUrl || '{server_url}';
    this.namespace = options.namespace || '{namespace}';
    this.token = options.token || '{token}';
    this.config = new Map();
    this.version = 0;
    this.ws = null;
    this.listeners = new Map();
    this.reconnectAttempts = 0;
    this.maxReconnectAttempts = 10;
  }}

  async init() {{
    await this.loadSnapshot();
    this.connectWebSocket();
  }}

  async loadSnapshot() {{
    try {{
      const response = await axios.get(
        `${{this.serverUrl}}/api/v1/sdk/snapshot`,
        {{
          headers: {{
            'X-Config-Token': this.token,
            'X-Namespace': this.namespace
          }},
          params: {{ namespace: this.namespace }}
        }}
      );

      response.data.forEach(item => {{
        this.config.set(item.key, item.value);
        this.version = Math.max(this.version, item.version);
      }});

      console.log(`[ConfigHotswap] Loaded ${{response.data.length}} config entries`);
    }} catch (error) {{
      console.error('[ConfigHotswap] Failed to load snapshot:', error.message);
      throw error;
    }}
  }}

  connectWebSocket() {{
    const wsUrl = `${{this.serverUrl.replace('http://', 'ws://').replace('https://', 'wss://')}}/ws`;
    this.ws = new WebSocket(wsUrl);

    this.ws.on('open', () => {{
      console.log('[ConfigHotswap] WebSocket connected');
      this.reconnectAttempts = 0;
      this.ws.send(JSON.stringify({{
        action: 'subscribe',
        payload: {{
          namespace: this.namespace,
          token: this.token
        }}
      }}));
    }});

    this.ws.on('message', (data) => {{
      try {{
        const msg = JSON.parse(data.toString());
        this.handleMessage(msg);
      }} catch (e) {{
        console.error('[ConfigHotswap] Failed to parse message:', e);
      }}
    }});

    this.ws.on('close', () => {{
      console.log('[ConfigHotswap] WebSocket disconnected');
      this.scheduleReconnect();
    }});

    this.ws.on('error', (error) => {{
      console.error('[ConfigHotswap] WebSocket error:', error.message);
    }});
  }}

  handleMessage(msg) {{
    switch (msg.action) {{
      case 'init':
        msg.payload.forEach(item => {{
          this.config.set(item.key, item.value);
          this.version = Math.max(this.version, item.version);
        }});
        break;

      case 'update':
        const update = msg.payload;
        if (update.operation === 'delete') {{
          this.config.delete(update.key);
        }} else {{
          this.config.set(update.key, update.value);
        }}
        this.version = Math.max(this.version, update.version);
        this.notifyListeners(update.key, update.value, update.operation);
        console.log(`[ConfigHotswap] Config updated: ${{update.key}} (v${{update.version}})`);
        break;

      case 'subscribed':
        console.log(`[ConfigHotswap] Subscribed to namespace: ${{msg.payload.namespace}}`);
        break;

      case 'error':
        console.error('[ConfigHotswap] Server error:', msg.payload.message);
        break;
    }}
  }}

  notifyListeners(key, value, operation) {{
    const keyListeners = this.listeners.get(key) || [];
    keyListeners.forEach(cb => cb({{ key, value, operation }}));

    const wildcardListeners = this.listeners.get('*') || [];
    wildcardListeners.forEach(cb => cb({{ key, value, operation }}));
  }}

  scheduleReconnect() {{
    if (this.reconnectAttempts >= this.maxReconnectAttempts) {{
      console.error('[ConfigHotswap] Max reconnect attempts reached, falling back to long polling');
      this.startLongPolling();
      return;
    }}

    const delay = Math.min(1000 * Math.pow(2, this.reconnectAttempts), 30000);
    this.reconnectAttempts++;

    console.log(`[ConfigHotswap] Reconnecting in ${{delay}}ms (attempt ${{this.reconnectAttempts}})`);
    setTimeout(() => this.connectWebSocket(), delay);
  }}

  async startLongPolling() {{
    console.log('[ConfigHotswap] Starting long polling as fallback');
    while (true) {{
      try {{
        const response = await axios.get(
          `${{this.serverUrl}}/api/v1/sdk/long-poll`,
          {{
            headers: {{
              'X-Config-Token': this.token,
              'X-Namespace': this.namespace
            }},
            params: {{
              namespace: this.namespace,
              version: this.version,
              wait: 300
            }}
          }}
        );

        if (response.data.has_changes) {{
          response.data.updates.forEach(update => {{
            if (update.operation === 'delete') {{
              this.config.delete(update.key);
            }} else {{
              this.config.set(update.key, update.value);
            }}
            this.version = Math.max(this.version, update.version);
            this.notifyListeners(update.key, update.value, update.operation);
          }});
        }}
      }} catch (error) {{
        console.error('[ConfigHotswap] Long poll error:', error.message);
        await new Promise(r => setTimeout(r, 5000));
      }}
    }}
  }}

  get(key, defaultValue = null) {{
    const value = this.config.has(key) ? this.config.get(key) : defaultValue;
    if (typeof value === 'string' && value.includes('${{')) {{
      console.warn('[ConfigHotswap] 配置值 \'' + key + '\' 包含模板字符串语法 \${{。\n' +
        '  为避免意外的变量替换，请注意：\n' +
        '  - 不要使用 eval(\'`\'+ value +\'`\') \n' +
        '  - 不要使用 new Function(\'return \`\' + value +\'\`\')()\n' +
        '  - 如需插值，请使用 safeInterpolate() 方法\n' +
        '  - 如需转义，请使用 escapeTemplateChars() 方法');
    }}
    return value;
  }}

  getAll() {{
    const obj = {{}};
    this.config.forEach((value, key) => {{
      obj[key] = value;
    }});
    return obj;
  }}

  /**
   * 安全地对配置值进行字符串插值
   * 避免使用 eval 或 new Function 导致的安全问题
   * 
   * @param {{string}} key - 配置键名
   * @param {{Object}} variables - 变量键值对
   * @returns {{string}} 插值后的字符串
   * 
   * @example
   * // 配置值: "Hello ${{{{name}}}}, age: ${{{{age}}}}"
   * const result = config.safeInterpolate('greeting', {{ name: 'Alice', age: 25 }});
   * // 结果: "Hello Alice, age: 25"
   */
  safeInterpolate(key, variables = {{}}) {{
    const value = this.get(key);
    if (typeof value !== 'string') {{
      return value;
    }}
    return value.replace(/\$\{{([^}}]+)\}}/g, (match, varName) => {{
      const trimmedName = varName.trim();
      if (Object.prototype.hasOwnProperty.call(variables, trimmedName)) {{
        return String(variables[trimmedName]);
      }}
      console.warn(`[ConfigHotswap] safeInterpolate: 变量 '${{trimmedName}}' 未提供，保留原样`);
      return match;
    }});
  }}

  /**
   * 转义字符串中的模板字符串语法
   * 将 ${{` 替换为 String.raw`\${{` 以避免被解析为模板
   * 
   * @param {{string}} key - 配置键名
   * @returns {{string}} 转义后的字符串
   */
  escapeTemplateChars(key) {{
    const value = this.get(key);
    if (typeof value !== 'string') {{
      return value;
    }}
    return value.replace(/\$\{{/g, String.raw`\${{`);
  }}

  /**
   * 检查配置值是否包含潜在的模板字符串语法
   * 
   * @param {{string}} key - 配置键名
   * @returns {{boolean}} 是否包含模板语法
   */
  hasTemplateSyntax(key) {{
    const value = this.get(key);
    return typeof value === 'string' && value.includes('${{');
  }}

  onChange(key, callback) {{
    if (!this.listeners.has(key)) {{
      this.listeners.set(key, []);
    }}
    this.listeners.get(key).push(callback);
    return () => {{
      const listeners = this.listeners.get(key).filter(cb => cb !== callback);
      this.listeners.set(key, listeners);
    }};
  }}

  onAnyChange(callback) {{
    return this.onChange('*', callback);
  }}

  close() {{
    if (this.ws) {{
      this.ws.close();
    }}
  }}
}}

// 安全警告
ConfigHotswap.SECURITY_WARNING = `
================================================================================
                              安全警告
================================================================================

为防止配置值中的 ${{...}} 被意外解析为变量替换，请注意：

❌ 危险用法（会导致变量替换）：
   const value = config.get('template');  // "Hello ${{name}}"
   const result = eval('`' + value + '`');  // ❌ 危险！
   const result = new Function('return `' + value + '`')();  // ❌ 危险！

✅ 安全用法：
   const value = config.get('template');  // 直接使用，不做处理
   
   // 如需插值，使用安全方法：
   const result = config.safeInterpolate('template', {{ name: 'Alice' }});
   
   // 如需转义模板语法：
   const escaped = config.escapeTemplateChars('template');

================================================================================
`;

// 导出安全工具函数
ConfigHotswap.escapeString = function(str) {{
  if (typeof str !== 'string') return str;
  return str.replace(/\$\{{/g, String.raw`\${{`);
}};

ConfigHotswap.safeInterpolateString = function(str, variables = {{}}) {{
  if (typeof str !== 'string') return str;
  return str.replace(/\$\{{([^}}]+)\}}/g, (match, varName) => {{
    const trimmedName = varName.trim();
    if (Object.prototype.hasOwnProperty.call(variables, trimmedName)) {{
      return String(variables[trimmedName]);
    }}
    return match;
  }});
}};

// 防止意外的全局变量替换
if (typeof window !== 'undefined') {{
  window.ConfigHotswap = ConfigHotswap;
}}

module.exports = ConfigHotswap;
"#,
            server_url = self.server_url,
            namespace = self.namespace,
            token = self.token
        )
    }

    fn generate_python(&self) -> String {
        format!(
            r#"import asyncio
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
        server_url: str = "{server_url}",
        namespace: str = "{namespace}",
        token: str = "{token}",
        enable_websocket: bool = True,
        long_poll_timeout: int = 300,
    ):
        self.server_url = server_url
        self.namespace = namespace
        self.token = token
        self.enable_websocket = enable_websocket
        self.long_poll_timeout = long_poll_timeout
        self.config: Dict[str, Any] = {{}}
        self.version = 0
        self.listeners: Dict[str, list] = {{}}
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
                headers = {{
                    "X-Config-Token": self.token,
                    "X-Namespace": self.namespace,
                }}
                params = {{"namespace": self.namespace}}
                url = f"{{self.server_url}}/api/v1/sdk/snapshot"

                async with session.get(url, headers=headers, params=params) as resp:
                    if resp.status == 200:
                        data = await resp.json()
                        for item in data:
                            self.config[item["key"]] = item["value"]
                            self.version = max(self.version, item["version"])
                        print(f"[ConfigHotswap] Loaded {{len(data)}} config entries")
                    else:
                        raise Exception(f"HTTP {{resp.status}}: {{await resp.text()}}")
        except Exception as e:
            print(f"[ConfigHotswap] Failed to load snapshot: {{e}}")
            raise

    async def _connect_websocket(self):
        ws_url = self.server_url.replace("http://", "ws://").replace("https://", "wss://")
        ws_url = f"{{ws_url}}/ws"

        try:
            async with websockets.connect(ws_url) as ws:
                self.ws = ws
                self._reconnect_attempts = 0
                print("[ConfigHotswap] WebSocket connected")

                subscribe_msg = {{
                    "action": "subscribe",
                    "payload": {{
                        "namespace": self.namespace,
                        "token": self.token,
                    }},
                }}
                await ws.send(json.dumps(subscribe_msg))

                async for message in ws:
                    try:
                        msg = json.loads(message)
                        await self._handle_message(msg)
                    except Exception as e:
                        print(f"[ConfigHotswap] Failed to parse message: {{e}}")
        except Exception as e:
            print(f"[ConfigHotswap] WebSocket error: {{e}}")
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
            print(f"[ConfigHotswap] Config updated: {{key}} (v{{payload['version']}})")

        elif action == "subscribed":
            print(f"[ConfigHotswap] Subscribed to namespace: {{payload['namespace']}}")

        elif action == "error":
            print(f"[ConfigHotswap] Server error: {{payload.get('message')}}")

    def _notify_listeners(self, key, value, operation):
        for cb in self.listeners.get(key, []):
            try:
                cb(key=key, value=value, operation=operation)
            except Exception as e:
                print(f"[ConfigHotswap] Listener error: {{e}}")

        for cb in self.listeners.get("*", []):
            try:
                cb(key=key, value=value, operation=operation)
            except Exception as e:
                print(f"[ConfigHotswap] Listener error: {{e}}")

    async def _schedule_reconnect(self):
        if self._reconnect_attempts >= self._max_reconnect_attempts:
            print("[ConfigHotswap] Max reconnect attempts reached, falling back to long polling")
            asyncio.create_task(self._start_long_polling())
            return

        delay = min(1000 * (2 ** self._reconnect_attempts), 30000) / 1000
        self._reconnect_attempts += 1

        print(f"[ConfigHotswap] Reconnecting in {{delay}}s (attempt {{self._reconnect_attempts}})")
        await asyncio.sleep(delay)
        await self._connect_websocket()

    async def _start_long_polling(self):
        print("[ConfigHotswap] Starting long polling as fallback")
        while self._running:
            try:
                async with aiohttp.ClientSession() as session:
                    headers = {{
                        "X-Config-Token": self.token,
                        "X-Namespace": self.namespace,
                    }}
                    params = {{
                        "namespace": self.namespace,
                        "version": self.version,
                        "wait": self.long_poll_timeout,
                    }}
                    url = f"{{self.server_url}}/api/v1/sdk/long-poll"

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
                print(f"[ConfigHotswap] Long poll error: {{e}}")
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
"#,
            server_url = self.server_url,
            namespace = self.namespace,
            token = self.token
        )
    }

    fn generate_rust(&self) -> String {
        format!(
            r#"use futures_util::{{StreamExt, SinkExt}};
use serde::{{Deserialize, Serialize}};
use std::collections::HashMap;
use std::sync::{{Arc, Mutex}};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::{{connect_async, tungstenite::protocol::Message}};

const DEFAULT_SERVER_URL: &str = "{server_url}";
const DEFAULT_NAMESPACE: &str = "{namespace}";
const DEFAULT_TOKEN: &str = "{token}";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigEntry {{
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub updated_at: String,
}}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigUpdate {{
    pub key: String,
    pub value: serde_json::Value,
    pub version: i64,
    pub operation: String,
    pub timestamp: String,
}}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WsMessage {{
    action: String,
    payload: serde_json::Value,
}}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SubscribePayload {{
    namespace: String,
    token: String,
}}

pub type ChangeCallback = Arc<dyn Fn(&str, &serde_json::Value, &str) + Send + Sync>;

pub struct ConfigHotswap {{
    server_url: String,
    namespace: String,
    token: String,
    config: Arc<Mutex<HashMap<String, serde_json::Value>>>,
    version: Arc<Mutex<i64>>,
    listeners: Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    shutdown_tx: Option<mpsc::Sender<()>>,
}}

impl ConfigHotswap {{
    pub fn new(
        server_url: String,
        namespace: String,
        token: String,
    ) -> Self {{
        Self {{
            server_url,
            namespace,
            token,
            config: Arc::new(Mutex::new(HashMap::new())),
            version: Arc::new(Mutex::new(0)),
            listeners: Arc::new(Mutex::new(HashMap::new())),
            shutdown_tx: None,
        }}
    }}

    pub async fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {{
        self.load_snapshot().await?;
        self.start_websocket().await?;
        Ok(())
    }}

    async fn load_snapshot(&self) -> Result<(), Box<dyn std::error::Error>> {{
        let client = reqwest::Client::new();
        let url = format!("{{}}/api/v1/sdk/snapshot", self.server_url);

        let response = client
            .get(&url)
            .header("X-Config-Token", &self.token)
            .header("X-Namespace", &self.namespace)
            .query(&[("namespace", &self.namespace)])
            .send()
            .await?;

        let entries: Vec<ConfigEntry> = response.json().await?;

        let mut config = self.config.lock().unwrap();
        let mut version = self.version.lock().unwrap();

        for entry in entries {{
            config.insert(entry.key.clone(), entry.value.clone());
            if entry.version > *version {{
                *version = entry.version;
            }}
        }}

        println!("[ConfigHotswap] Loaded {{}} config entries", entries.len());
        Ok(())
    }}

    async fn start_websocket(&mut self) -> Result<(), Box<dyn std::error::Error>> {{
        let ws_url = self.server_url
            .replace("http://", "ws://")
            .replace("https://", "wss://");
        let ws_url = format!("{{}}/ws", ws_url);

        let config = self.config.clone();
        let version = self.version.clone();
        let listeners = self.listeners.clone();
        let namespace = self.namespace.clone();
        let token = self.token.clone();
        let server_url = self.server_url.clone();

        let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);
        self.shutdown_tx = Some(shutdown_tx);

        tokio::spawn(async move {{
            let mut reconnect_attempts = 0;
            let max_attempts = 10;

            loop {{
                tokio::select! {{
                    _ = shutdown_rx.recv() => {{
                        println!("[ConfigHotswap] Shutting down WebSocket");
                        break;
                    }}
                    result = connect_async(&ws_url) => {{
                        match result {{
                            Ok((ws_stream, _)) => {{
                                println!("[ConfigHotswap] WebSocket connected");
                                reconnect_attempts = 0;

                                let (mut write, mut read) = ws_stream.split();

                                let subscribe_msg = WsMessage {{
                                    action: "subscribe".to_string(),
                                    payload: serde_json::to_value(SubscribePayload {{
                                        namespace: namespace.clone(),
                                        token: token.clone(),
                                    }}).unwrap(),
                                }};

                                let _ = write.send(Message::Text(
                                    serde_json::to_string(&subscribe_msg).unwrap()
                                )).await;

                                loop {{
                                    tokio::select! {{
                                        _ = shutdown_rx.recv() => break,
                                        msg = read.next() => {{
                                            match msg {{
                                                Some(Ok(Message::Text(text))) => {{
                                                    if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {{
                                                        Self::handle_message(
                                                            ws_msg,
                                                            &config,
                                                            &version,
                                                            &listeners,
                                                        ).await;
                                                    }}
                                                }}
                                                Some(Ok(Message::Close(_))) => break,
                                                Some(Err(e)) => {{
                                                    println!("[ConfigHotswap] WebSocket error: {{}}", e);
                                                    break;
                                                }}
                                                None => break,
                                                _ => {{}}
                                            }}
                                        }}
                                    }}
                                }}
                            }}
                            Err(e) => {{
                                println!("[ConfigHotswap] WebSocket connect error: {{}}", e);
                            }}
                        }}

                        reconnect_attempts += 1;
                        if reconnect_attempts >= max_attempts {{
                            println!("[ConfigHotswap] Max reconnect attempts reached, falling back to long polling");
                            Self::start_long_polling(
                                &server_url,
                                &namespace,
                                &token,
                                &config,
                                &version,
                                &listeners,
                            ).await;
                            break;
                        }}

                        let delay = Duration::from_millis(
                            std::cmp::min(1000 * (1 << reconnect_attempts), 30000) as u64
                        );
                        println!("[ConfigHotswap] Reconnecting in {{:?}} (attempt {{}})", delay, reconnect_attempts);
                        tokio::sleep(delay).await;
                    }}
                }}
            }}
        }});

        Ok(())
    }}

    async fn handle_message(
        msg: WsMessage,
        config: &Arc<Mutex<HashMap<String, serde_json::Value>>>,
        version: &Arc<Mutex<i64>>,
        listeners: &Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    ) {{
        match msg.action.as_str() {{
            "init" => {{
                if let Ok(entries) = serde_json::from_value::<Vec<ConfigEntry>>(msg.payload) {{
                    let mut cfg = config.lock().unwrap();
                    let mut ver = version.lock().unwrap();
                    for entry in entries {{
                        cfg.insert(entry.key.clone(), entry.value);
                        if entry.version > *ver {{
                            *ver = entry.version;
                        }}
                    }}
                }}
            }}
            "update" => {{
                if let Ok(update) = serde_json::from_value::<ConfigUpdate>(msg.payload) {{
                    let mut cfg = config.lock().unwrap();
                    let mut ver = version.lock().unwrap();

                    if update.operation == "delete" {{
                        cfg.remove(&update.key);
                    }} else {{
                        cfg.insert(update.key.clone(), update.value.clone());
                    }}

                    if update.version > *ver {{
                        *ver = update.version;
                    }}

                    println!("[ConfigHotswap] Config updated: {{}} (v{{}})", update.key, update.version);

                    let listeners_map = listeners.lock().unwrap();
                    if let Some(cbs) = listeners_map.get(&update.key) {{
                        for cb in cbs {{
                            cb(&update.key, &update.value, &update.operation);
                        }}
                    }}
                    if let Some(cbs) = listeners_map.get("*") {{
                        for cb in cbs {{
                            cb(&update.key, &update.value, &update.operation);
                        }}
                    }}
                }}
            }}
            "subscribed" => {{
                println!("[ConfigHotswap] Subscribed to namespace");
            }}
            "error" => {{
                println!("[ConfigHotswap] Server error: {{:?}}", msg.payload);
            }}
            _ => {{}}
        }}
    }}

    async fn start_long_polling(
        server_url: &str,
        namespace: &str,
        token: &str,
        config: &Arc<Mutex<HashMap<String, serde_json::Value>>>,
        version: &Arc<Mutex<i64>>,
        listeners: &Arc<Mutex<HashMap<String, Vec<ChangeCallback>>>>,
    ) {{
        println!("[ConfigHotswap] Starting long polling");
        let client = reqwest::Client::new();
        let url = format!("{{}}/api/v1/sdk/long-poll", server_url);

        loop {{
            let current_version = *version.lock().unwrap();
            let result = client
                .get(&url)
                .header("X-Config-Token", token)
                .header("X-Namespace", namespace)
                .query(&[
                    ("namespace", namespace),
                    ("version", &current_version.to_string()),
                    ("wait", "300"),
                ])
                .timeout(Duration::from_secs(310))
                .send()
                .await;

            match result {{
                Ok(resp) => {{
                    if let Ok(data) = resp.json::<serde_json::Value>().await {{
                        if data.get("has_changes").and_then(|v| v.as_bool()).unwrap_or(false) {{
                            if let Some(updates) = data.get("updates").and_then(|v| v.as_array()) {{
                                for update in updates {{
                                    if let (Some(key), Some(value), Some(operation), Some(ver)) = (
                                        update.get("key").and_then(|v| v.as_str()),
                                        update.get("value"),
                                        update.get("operation").and_then(|v| v.as_str()),
                                        update.get("version").and_then(|v| v.as_i64()),
                                    ) {{
                                        let mut cfg = config.lock().unwrap();
                                        let mut current_ver = version.lock().unwrap();

                                        if operation == "delete" {{
                                            cfg.remove(key);
                                        }} else {{
                                            cfg.insert(key.to_string(), value.clone());
                                        }}

                                        if ver > *current_ver {{
                                            *current_ver = ver;
                                        }}

                                        let listeners_map = listeners.lock().unwrap();
                                        if let Some(cbs) = listeners_map.get(key) {{
                                            for cb in cbs {{
                                                cb(key, value, operation);
                                            }}
                                        }}
                                        if let Some(cbs) = listeners_map.get("*") {{
                                            for cb in cbs {{
                                                cb(key, value, operation);
                                            }}
                                        }}
                                    }}
                                }}
                            }}
                        }}
                    }}
                }}
                Err(e) => {{
                    println!("[ConfigHotswap] Long poll error: {{}}", e);
                    tokio::sleep(Duration::from_secs(5)).await;
                }}
            }}
        }}
    }}

    pub fn get(&self, key: &str) -> Option<serde_json::Value> {{
        self.config.lock().unwrap().get(key).cloned()
    }}

    pub fn get_or_default(&self, key: &str, default: serde_json::Value) -> serde_json::Value {{
        self.config.lock().unwrap().get(key).cloned().unwrap_or(default)
    }}

    pub fn get_all(&self) -> HashMap<String, serde_json::Value> {{
        self.config.lock().unwrap().clone()
    }}

    pub fn get_version(&self) -> i64 {{
        *self.version.lock().unwrap()
    }}

    pub fn on_change<F>(&self, key: &str, callback: F)
    where
        F: Fn(&str, &serde_json::Value, &str) + Send + Sync + 'static,
    {{
        let mut listeners = self.listeners.lock().unwrap();
        listeners
            .entry(key.to_string())
            .or_insert_with(Vec::new)
            .push(Arc::new(callback));
    }}

    pub fn on_any_change<F>(&self, callback: F)
    where
        F: Fn(&str, &serde_json::Value, &str) + Send + Sync + 'static,
    {{
        self.on_change("*", callback);
    }}

    pub fn close(&mut self) {{
        if let Some(tx) = self.shutdown_tx.take() {{
            let _ = tx.try_send(());
        }}
    }}
}}
"#,
            server_url = self.server_url,
            namespace = self.namespace,
            token = self.token
        )
    }

    pub fn generate_all(&self) -> HashMap<String, String> {
        let mut results = HashMap::new();

        for lang in [SdkLanguage::NodeJs, SdkLanguage::Python, SdkLanguage::Rust].into_iter() {
            let code = self.generate(lang);
            let filename = format!("config_hotswap_sdk.{}", lang.file_extension());
            results.insert(filename, code);
        }

        results
    }
}
