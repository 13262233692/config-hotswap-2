const { WebSocket } = require('ws');
const axios = require('axios');

class ConfigHotswap {
  constructor(options = {}) {
    this.serverUrl = options.serverUrl || 'http://localhost:8080';
    this.namespace = options.namespace || 'default';
    this.token = options.token || 'dev-token';
    this.config = new Map();
    this.version = 0;
    this.ws = null;
    this.listeners = new Map();
    this.reconnectAttempts = 0;
    this.maxReconnectAttempts = 10;
  }

  async init() {
    await this.loadSnapshot();
    this.connectWebSocket();
  }

  async loadSnapshot() {
    try {
      const response = await axios.get(
        `${this.serverUrl}/api/v1/sdk/snapshot`,
        {
          headers: {
            'X-Config-Token': this.token,
            'X-Namespace': this.namespace
          },
          params: { namespace: this.namespace }
        }
      );

      response.data.forEach(item => {
        this.config.set(item.key, item.value);
        this.version = Math.max(this.version, item.version);
      });

      console.log(`[ConfigHotswap] Loaded ${response.data.length} config entries`);
    } catch (error) {
      console.error('[ConfigHotswap] Failed to load snapshot:', error.message);
      throw error;
    }
  }

  connectWebSocket() {
    const wsUrl = `${this.serverUrl.replace('http://', 'ws://').replace('https://', 'wss://')}/ws`;
    this.ws = new WebSocket(wsUrl);

    this.ws.on('open', () => {
      console.log('[ConfigHotswap] WebSocket connected');
      this.reconnectAttempts = 0;
      this.ws.send(JSON.stringify({
        action: 'subscribe',
        payload: {
          namespace: this.namespace,
          token: this.token
        }
      }));
    });

    this.ws.on('message', (data) => {
      try {
        const msg = JSON.parse(data.toString());
        this.handleMessage(msg);
      } catch (e) {
        console.error('[ConfigHotswap] Failed to parse message:', e);
      }
    });

    this.ws.on('close', () => {
      console.log('[ConfigHotswap] WebSocket disconnected');
      this.scheduleReconnect();
    });

    this.ws.on('error', (error) => {
      console.error('[ConfigHotswap] WebSocket error:', error.message);
    });
  }

  handleMessage(msg) {
    switch (msg.action) {
      case 'init':
        msg.payload.forEach(item => {
          this.config.set(item.key, item.value);
          this.version = Math.max(this.version, item.version);
        });
        break;

      case 'update':
        const update = msg.payload;
        if (update.operation === 'delete') {
          this.config.delete(update.key);
        } else {
          this.config.set(update.key, update.value);
        }
        this.version = Math.max(this.version, update.version);
        this.notifyListeners(update.key, update.value, update.operation);
        console.log(`[ConfigHotswap] Config updated: ${update.key} (v${update.version})`);
        break;

      case 'subscribed':
        console.log(`[ConfigHotswap] Subscribed to namespace: ${msg.payload.namespace}`);
        break;

      case 'error':
        console.error('[ConfigHotswap] Server error:', msg.payload.message);
        break;
    }
  }

  notifyListeners(key, value, operation) {
    const keyListeners = this.listeners.get(key) || [];
    keyListeners.forEach(cb => cb({ key, value, operation }));

    const wildcardListeners = this.listeners.get('*') || [];
    wildcardListeners.forEach(cb => cb({ key, value, operation }));
  }

  scheduleReconnect() {
    if (this.reconnectAttempts >= this.maxReconnectAttempts) {
      console.error('[ConfigHotswap] Max reconnect attempts reached, falling back to long polling');
      this.startLongPolling();
      return;
    }

    const delay = Math.min(1000 * Math.pow(2, this.reconnectAttempts), 30000);
    this.reconnectAttempts++;

    console.log(`[ConfigHotswap] Reconnecting in ${delay}ms (attempt ${this.reconnectAttempts})`);
    setTimeout(() => this.connectWebSocket(), delay);
  }

  async startLongPolling() {
    console.log('[ConfigHotswap] Starting long polling as fallback');
    while (true) {
      try {
        const response = await axios.get(
          `${this.serverUrl}/api/v1/sdk/long-poll`,
          {
            headers: {
              'X-Config-Token': this.token,
              'X-Namespace': this.namespace
            },
            params: {
              namespace: this.namespace,
              version: this.version,
              wait: 300
            }
          }
        );

        if (response.data.has_changes) {
          response.data.updates.forEach(update => {
            if (update.operation === 'delete') {
              this.config.delete(update.key);
            } else {
              this.config.set(update.key, update.value);
            }
            this.version = Math.max(this.version, update.version);
            this.notifyListeners(update.key, update.value, update.operation);
          });
        }
      } catch (error) {
        console.error('[ConfigHotswap] Long poll error:', error.message);
        await new Promise(r => setTimeout(r, 5000));
      }
    }
  }

  get(key, defaultValue = null) {
    const value = this.config.has(key) ? this.config.get(key) : defaultValue;
    if (typeof value === 'string' && value.includes('${')) {
      console.warn(`[ConfigHotswap] 配置值 '${key}' 包含模板字符串语法 '${'。
        为避免意外的变量替换，请注意：
        - 不要使用 eval('`' + value + '`')
        - 不要使用 new Function('return `' + value + '`')()
        - 如需插值，请使用 safeInterpolate() 方法
        - 如需转义，请使用 escapeTemplateChars() 方法`);
    }
    return value;
  }

  getAll() {
    const obj = {};
    this.config.forEach((value, key) => {
      obj[key] = value;
    });
    return obj;
  }

  /**
   * 安全地对配置值进行字符串插值
   * 避免使用 eval 或 new Function 导致的安全问题
   * 
   * @param {string} key - 配置键名
   * @param {Object} variables - 变量键值对
   * @returns {string} 插值后的字符串
   * 
   * @example
   * // 配置值: "Hello ${{name}}, age: ${{age}}"
   * const result = config.safeInterpolate('greeting', { name: 'Alice', age: 25 });
   * // 结果: "Hello Alice, age: 25"
   */
  safeInterpolate(key, variables = {}) {
    const value = this.get(key);
    if (typeof value !== 'string') {
      return value;
    }
    return value.replace(/\\$\\{([^}]+)\\}/g, (match, varName) => {
      const trimmedName = varName.trim();
      if (Object.prototype.hasOwnProperty.call(variables, trimmedName)) {
        return String(variables[trimmedName]);
      }
      console.warn(`[ConfigHotswap] safeInterpolate: 变量 '${trimmedName}' 未提供，保留原样`);
      return match;
    });
  }

  /**
   * 转义字符串中的模板字符串语法
   * 将 ${` 替换为 `\\${` 以避免被解析为模板
   * 
   * @param {string} key - 配置键名
   * @returns {string} 转义后的字符串
   */
  escapeTemplateChars(key) {
    const value = this.get(key);
    if (typeof value !== 'string') {
      return value;
    }
    return value.replace(/\\$\\{/g, '\\\\${{');
  }

  /**
   * 检查配置值是否包含潜在的模板字符串语法
   * 
   * @param {string} key - 配置键名
   * @returns {boolean} 是否包含模板语法
   */
  hasTemplateSyntax(key) {
    const value = this.get(key);
    return typeof value === 'string' && value.includes('${');
  }

  onChange(key, callback) {
    if (!this.listeners.has(key)) {
      this.listeners.set(key, []);
    }
    this.listeners.get(key).push(callback);
    return () => {
      const listeners = this.listeners.get(key).filter(cb => cb !== callback);
      this.listeners.set(key, listeners);
    };
  }

  onAnyChange(callback) {
    return this.onChange('*', callback);
  }

  close() {
    if (this.ws) {
      this.ws.close();
    }
  }
}

// 安全警告
ConfigHotswap.SECURITY_WARNING = `
================================================================================
                              安全警告
================================================================================

为防止配置值中的 ${...} 被意外解析为变量替换，请注意：

❌ 危险用法（会导致变量替换）：
   const value = config.get('template');  // "Hello ${name}"
   const result = eval('`' + value + '`');  // ❌ 危险！
   const result = new Function('return `' + value + '`')();  // ❌ 危险！

✅ 安全用法：
   const value = config.get('template');  // 直接使用，不做处理
   
   // 如需插值，使用安全方法：
   const result = config.safeInterpolate('template', { name: 'Alice' });
   
   // 如需转义模板语法：
   const escaped = config.escapeTemplateChars('template');

================================================================================
`;

// 导出安全工具函数
ConfigHotswap.escapeString = function(str) {
  if (typeof str !== 'string') return str;
  return str.replace(/\\$\\{/g, '\\\\${{');
};

ConfigHotswap.safeInterpolateString = function(str, variables = {}) {
  if (typeof str !== 'string') return str;
  return str.replace(/\\$\\{([^}]+)\\}/g, (match, varName) => {
    const trimmedName = varName.trim();
    if (Object.prototype.hasOwnProperty.call(variables, trimmedName)) {
      return String(variables[trimmedName]);
    }
    return match;
  });
};

// 防止意外的全局变量替换
if (typeof window !== 'undefined') {
  window.ConfigHotswap = ConfigHotswap;
}

module.exports = ConfigHotswap;
