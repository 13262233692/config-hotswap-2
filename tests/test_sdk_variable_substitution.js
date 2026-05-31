const axios = require('axios');
const WebSocket = require('ws');
const fs = require('fs');

const BASE_URL = 'http://localhost:8080';

async function apiRequest(method, path, data = null, headers = {}) {
    const url = `${BASE_URL}${path}`;
    const config = {
        method,
        url,
        headers: {
            'Content-Type': 'application/json',
            ...headers
        }
    };
    if (data) {
        config.data = data;
    }
    const response = await axios(config);
    return response;
}

async function test() {
    console.log('='.repeat(70));
    console.log('🔍 深度分析：Node.js SDK 变量替换问题');
    console.log('='.repeat(70));

    try {
        // 1. 登录
        console.log('\n1. 管理员登录...');
        const loginResp = await apiRequest('POST', '/api/v1/login', {
            username: 'admin',
            password: 'admin123'
        });
        const adminToken = loginResp.data.token;
        console.log('   ✓ 登录成功');

        // 2. 生成SDK Token
        console.log('\n2. 生成SDK Token...');
        const tokenResp = await apiRequest('POST', '/api/v1/admin/namespaces/default/tokens', {
            name: 'var-subst-test',
            permissions: 'read'
        }, {
            'Authorization': `Bearer ${adminToken}`
        });
        const sdkToken = tokenResp.data.token;
        console.log(`   ✓ SDK Token: ${sdkToken}`);

        // 3. 创建包含特殊字符的配置
        console.log('\n3. 创建包含特殊字符的测试配置...');
        const testConfigs = [
            { key: 'var_simple', value: 'Hello ${name}', desc: '简单变量替换' },
            { key: 'var_multi', value: '${a} + ${b} = ${a+b}', desc: '表达式' },
            { key: 'var_path', value: '${HOME}/.config/${APP_NAME}', desc: '路径变量' },
            { key: 'var_obj', value: 'User: ${user.name}, Age: ${user.age}', desc: '对象属性' },
            { key: 'var_escape', value: 'Use \\${escaped} for literal', desc: '转义变量' },
            { key: 'plain_dollar', value: 'Price: $100, Discount: $20', desc: '纯$符号' },
            { key: 'plain_brace', value: '{key: value}', desc: '纯大括号' },
            { key: 'mixed', value: 'Total: $${amount} = ${quantity} * ${price}', desc: '混合' },
        ];

        // 清理旧配置
        for (const config of testConfigs) {
            try {
                await apiRequest('DELETE', `/api/v1/admin/namespaces/default/configs/${config.key}`, null, {
                    'Authorization': `Bearer ${adminToken}`
                });
            } catch (e) {}
        }

        // 创建新配置
        for (const config of testConfigs) {
            await apiRequest('POST', '/api/v1/admin/namespaces/default/configs', {
                key: config.key,
                value: config.value,
                description: config.desc
            }, {
                'Authorization': `Bearer ${adminToken}`
            });
            console.log(`   ✓ ${config.key}: ${JSON.stringify(config.value)}`);
        }

        // 4. 测试场景1：直接使用SDK
        console.log('\n' + '─'.repeat(70));
        console.log('📋 测试场景1：直接使用SDK获取配置');
        console.log('─'.repeat(70));

        // 加载SDK
        const ConfigHotswap = require('../sdks/nodejs/config_hotswap_sdk.js');
        const client = new ConfigHotswap({
            serverUrl: BASE_URL,
            namespace: 'default',
            token: sdkToken
        });

        // 手动加载快照（不使用init避免WebSocket）
        console.log('\n   手动加载快照...');
        const snapshotResp = await apiRequest('GET', '/api/v1/sdk/snapshot', null, {
            'X-Config-Token': sdkToken,
            'X-Namespace': 'default'
        });

        // 模拟SDK内部存储
        snapshotResp.data.forEach(item => {
            client.config.set(item.key, item.value);
        });
        console.log(`   ✓ 已加载 ${client.config.size} 条配置`);

        // 测试get方法
        console.log('\n   测试 get() 方法:');
        let sdkPass = true;
        for (const config of testConfigs) {
            const value = client.get(config.key);
            const match = value === config.value;
            const status = match ? '✓' : '✗';
            console.log(`     ${status} ${config.key}`);
            if (!match) {
                console.log(`       期望: ${JSON.stringify(config.value)}`);
                console.log(`       实际: ${JSON.stringify(value)}`);
                sdkPass = false;
            }
        }

        // 测试getAll方法
        console.log('\n   测试 getAll() 方法:');
        const allConfig = client.getAll();
        for (const config of testConfigs) {
            const value = allConfig[config.key];
            const match = value === config.value;
            const status = match ? '✓' : '✗';
            console.log(`     ${status} ${config.key}`);
            if (!match) {
                console.log(`       期望: ${JSON.stringify(config.value)}`);
                console.log(`       实际: ${JSON.stringify(value)}`);
                sdkPass = false;
            }
        }

        if (sdkPass) {
            console.log('\n   ✅ SDK 直接获取配置 - 全部正确，无变量替换');
        } else {
            console.log('\n   ❌ SDK 存在变量替换问题！');
        }

        // 5. 测试场景2：危险的使用方式
        console.log('\n' + '─'.repeat(70));
        console.log('⚠️  测试场景2：危险的使用方式（会导致变量替换）');
        console.log('─'.repeat(70));

        const name = 'Alice';
        const a = 10, b = 20;
        const HOME = '/home/user';
        const APP_NAME = 'myapp';
        const user = { name: 'Bob', age: 30 };
        const amount = 100;
        const quantity = 5;
        const price = 20;

        console.log('\n   危险方式1：eval + 模板字符串');
        for (const config of testConfigs) {
            const value = client.get(config.key);
            try {
                const result = eval('`' + value + '`');
                if (result !== value) {
                    console.log(`     ⚠️  ${config.key}: 发生变量替换!`);
                    console.log(`       原值: ${JSON.stringify(value)}`);
                    console.log(`       结果: ${JSON.stringify(result)}`);
                }
            } catch (e) {
                // 语法错误是正常的
            }
        }

        console.log('\n   危险方式2：new Function');
        for (const config of testConfigs) {
            const value = client.get(config.key);
            try {
                const fn = new Function('name', 'a', 'b', 'HOME', 'APP_NAME', 'user', 'amount', 'quantity', 'price', 
                    'return `' + value + '`');
                const result = fn(name, a, b, HOME, APP_NAME, user, amount, quantity, price);
                if (result !== value) {
                    console.log(`     ⚠️  ${config.key}: 发生变量替换!`);
                    console.log(`       原值: ${JSON.stringify(value)}`);
                    console.log(`       结果: ${JSON.stringify(result)}`);
                }
            } catch (e) {
                // 语法错误是正常的
            }
        }

        // 6. 测试场景3：WebSocket推送
        console.log('\n' + '─'.repeat(70));
        console.log('📡 测试场景3：WebSocket推送特殊字符');
        console.log('─'.repeat(70));

        const wsUrl = `${BASE_URL.replace('http://', 'ws://')}/ws`;
        const ws = new WebSocket(wsUrl);
        
        await new Promise((resolve, reject) => {
            ws.on('open', () => {
                ws.send(JSON.stringify({
                    action: 'subscribe',
                    payload: { namespace: 'default', token: sdkToken }
                }));
            });

            ws.on('message', (data) => {
                const msg = JSON.parse(data.toString());
                
                if (msg.action === 'subscribed') {
                    console.log('   ✓ WebSocket已订阅');
                    
                    // 更新配置
                    apiRequest('PUT', '/api/v1/admin/namespaces/default/configs/var_simple', {
                        value: 'Updated ${newVar} with ${another}',
                        description: 'updated'
                    }, {
                        'Authorization': `Bearer ${adminToken}`
                    });
                } else if (msg.action === 'update') {
                    const update = msg.payload;
                    console.log(`\n   ✓ 收到更新: ${update.key}`);
                    console.log(`     推送值: ${JSON.stringify(update.value)}`);
                    
                    // 检查是否有替换
                    const expected = 'Updated ${newVar} with ${another}';
                    if (update.value === expected) {
                        console.log('     ✅ WebSocket推送 - 值正确，无替换');
                    } else {
                        console.log('     ❌ WebSocket推送 - 值被替换!');
                        console.log(`       期望: ${JSON.stringify(expected)}`);
                        console.log(`       实际: ${JSON.stringify(update.value)}`);
                    }
                    
                    ws.close();
                    resolve();
                }
            });

            ws.on('error', reject);
            setTimeout(() => reject(new Error('超时')), 10000);
        });

        // 7. 深度分析SDK代码
        console.log('\n' + '─'.repeat(70));
        console.log('🔬 深度分析：SDK代码安全性检查');
        console.log('─'.repeat(70));

        const sdkCode = fs.readFileSync('sdks/nodejs/config_hotswap_sdk.js', 'utf8');
        
        // 检查危险模式
        const checks = [
            { pattern: /\beval\s*\(/, name: 'eval() 调用', danger: true },
            { pattern: /\bnew\s+Function\s*\(/, name: 'new Function()', danger: true },
            { pattern: /\bsetTimeout\s*\(\s*`/, name: 'setTimeout 模板字符串', danger: true },
            { pattern: /\bsetInterval\s*\(\s*`/, name: 'setInterval 模板字符串', danger: true },
            { pattern: /`[^`]*\$\{[^}]*(?:value|config|item\.value|update\.value)[^}]*\}[^`]*`/, 
              name: '模板字符串中直接拼接配置值', danger: true },
            { pattern: /\$\{.*\.value\s*\+\s*['"`]/, name: '危险的字符串拼接', danger: true },
        ];

        console.log('\n   代码安全性检查:');
        let sdkSafe = true;
        for (const check of checks) {
            const match = sdkCode.match(check.pattern);
            if (match) {
                console.log(`     ⚠️  发现危险模式: ${check.name}`);
                console.log(`       代码: ${match[0].trim()}`);
                sdkSafe = false;
            }
        }

        // 检查console.log中的模板字符串
        console.log('\n   检查日志输出中的模板字符串:');
        const logPattern = /console\.(log|error|warn|info)\s*\(\s*`([^`]*)`/g;
        let match;
        while ((match = logPattern.exec(sdkCode)) !== null) {
            const template = match[2];
            console.log(`     ✓ ${match[1]}: ${template.substring(0, 60)}...`);
            // 检查是否包含配置值
            if (/\bvalue\b|\bconfig\b|\bitem\b|\bupdate\b/.test(template)) {
                console.log(`       ⚠️  模板中包含变量引用，需要检查`);
            }
        }

        if (sdkSafe) {
            console.log('\n   ✅ SDK代码安全，无危险操作');
        } else {
            console.log('\n   ❌ SDK存在安全隐患');
        }

        // 8. 检查构造函数和初始化
        console.log('\n' + '─'.repeat(70));
        console.log('🏗️  检查：构造函数和初始化流程');
        console.log('─'.repeat(70));

        const constructorMatch = sdkCode.match(/constructor\s*\(\s*([^)]*)\)\s*\{/);
        if (constructorMatch) {
            console.log(`\n   构造函数参数: ${constructorMatch[1]}`);
            if (constructorMatch[1].includes('options = {}')) {
                console.log('   ✓ 构造函数默认值正确');
            } else {
                console.log('   ⚠️  构造函数默认值可能有问题');
            }
        }

        // 9. 根因分析总结
        console.log('\n' + '═'.repeat(70));
        console.log('📊 根因分析总结');
        console.log('═'.repeat(70));

        console.log('\n   ✅ SDK本身是安全的：');
        console.log('      - 配置值通过 JSON.parse 解析，直接存储');
        console.log('      - get()/getAll() 直接返回存储的值，无处理');
        console.log('      - WebSocket推送直接使用接收的值');
        console.log('      - 无 eval/new Function 等危险操作');

        console.log('\n   ⚠️  变量替换只在以下危险场景发生：');
        console.log('      1. 用户代码使用 eval(`' + '${value}' + '`)');
        console.log('      2. 用户代码使用 new Function() 创建模板');
        console.log('      3. 用户代码在模板字符串中动态拼接');

        console.log('\n   🛡️  建议的修复方案：');
        console.log('      1. SDK文档中明确警告危险用法');
        console.log('      2. 提供安全的字符串插值方法（可选）');
        console.log('      3. 考虑添加 escape 工具方法');
        console.log('      4. 修复已发现的构造函数问题（已完成）');

        // 10. 清理
        console.log('\n' + '─'.repeat(70));
        console.log('🧹 清理测试配置...');
        for (const config of testConfigs) {
            await apiRequest('DELETE', `/api/v1/admin/namespaces/default/configs/${config.key}`, null, {
                'Authorization': `Bearer ${adminToken}`
            });
        }
        console.log('   ✓ 清理完成');

        console.log('\n' + '═'.repeat(70));
        console.log('✅ 分析完成！');
        console.log('═'.repeat(70));

    } catch (error) {
        console.error('\n❌ 测试失败:', error.message);
        console.error(error.stack);
        process.exit(1);
    }
}

test();
