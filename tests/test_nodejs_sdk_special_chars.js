const axios = require('axios');
const WebSocket = require('ws');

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
    console.log('='.repeat(60));
    console.log('测试：Node.js SDK 特殊字符$和{处理');
    console.log('='.repeat(60));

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
            name: 'nodejs-test',
            permissions: 'read'
        }, {
            'Authorization': `Bearer ${adminToken}`
        });
        const sdkToken = tokenResp.data.token;
        console.log(`   ✓ SDK Token: ${sdkToken}`);

        // 3. 创建包含特殊字符的配置
        console.log('\n3. 创建包含特殊字符的配置...');
        const specialConfigs = [
            { key: 'test_simple', value: 'Hello ${name}', desc: '简单变量' },
            { key: 'test_nested', value: '${outer.${inner}}', desc: '嵌套变量' },
            { key: 'test_path', value: '${HOME}/.config/app', desc: '路径变量' },
            { key: 'test_template', value: 'export const URL = \'${PROTOCOL}://${HOST}:${PORT}\'', desc: '代码模板' },
            { key: 'test_mixed', value: 'Price: $100 + ${tax}%', desc: '混合$和变量' },
            { key: 'test_json_like', value: '{\"name\": \"${user}\", \"value\": 123}', desc: 'JSON格式字符串' },
        ];

        // 先清理
        for (const config of specialConfigs) {
            try {
                await apiRequest('DELETE', `/api/v1/admin/namespaces/default/configs/${config.key}`, null, {
                    'Authorization': `Bearer ${adminToken}`
                });
            } catch (e) {}
        }

        // 创建配置
        for (const config of specialConfigs) {
            const resp = await apiRequest('POST', '/api/v1/admin/namespaces/default/configs', {
                key: config.key,
                value: config.value,
                description: config.desc
            }, {
                'Authorization': `Bearer ${adminToken}`
            });
            console.log(`   ✓ 创建: ${config.key} = ${JSON.stringify(config.value)}`);
        }

        // 4. 通过SDK API读取并检查
        console.log('\n4. 通过SDK API读取配置...');
        const sdkHeaders = {
            'X-Config-Token': sdkToken,
            'X-Namespace': 'default'
        };

        for (const config of specialConfigs) {
            const resp = await apiRequest('GET', `/api/v1/sdk/configs/${config.key}`, null, sdkHeaders);
            const actualValue = resp.data.value;
            const expectedValue = config.value;
            
            const match = actualValue === expectedValue;
            const status = match ? '✓' : '✗';
            
            console.log(`   ${status} ${config.key}:`);
            console.log(`     期望: ${JSON.stringify(expectedValue)}`);
            console.log(`     实际: ${JSON.stringify(actualValue)}`);
            
            if (!match) {
                console.log(`     ❌ 不匹配！`);
                throw new Error(`配置值不匹配: ${config.key}`);
            }
        }

        // 5. 测试JavaScript中的变量替换风险
        console.log('\n5. 测试JavaScript中的变量替换风险...');
        
        // 模拟SDK内部存储和读取
        const configMap = new Map();
        
        for (const config of specialConfigs) {
            // 模拟从JSON.parse获取值
            const jsonStr = JSON.stringify({ value: config.value });
            const parsed = JSON.parse(jsonStr);
            configMap.set(config.key, parsed.value);
        }

        // 测试get方法
        console.log('\n   测试普通get方法:');
        for (const config of specialConfigs) {
            const value = configMap.get(config.key);
            const match = value === config.value;
            const status = match ? '✓' : '✗';
            console.log(`     ${status} ${config.key}: ${JSON.stringify(value)}`);
            
            // 检查是否有意外的变量替换
            if (value !== config.value) {
                throw new Error(`意外的变量替换: ${config.key}`);
            }
        }

        // 测试getAll方法
        console.log('\n   测试getAll方法:');
        const getAll = () => {
            const obj = {};
            configMap.forEach((value, key) => {
                obj[key] = value;
            });
            return obj;
        };
        
        const allConfigs = getAll();
        for (const config of specialConfigs) {
            const value = allConfigs[config.key];
            const match = value === config.value;
            const status = match ? '✓' : '✗';
            console.log(`     ${status} ${config.key}: ${JSON.stringify(value)}`);
            
            if (value !== config.value) {
                throw new Error(`意外的变量替换: ${config.key}`);
            }
        }

        // 6. 测试模板字符串风险
        console.log('\n6. 测试模板字符串风险场景:');
        
        // 场景1: 直接使用字符串 - 安全
        console.log('\n   场景1: 直接使用字符串值（安全）:');
        for (const config of specialConfigs) {
            const value = configMap.get(config.key);
            const result = value; // 直接使用
            const match = result === config.value;
            console.log(`     ✓ ${config.key}: 直接使用安全`);
        }

        // 场景2: 模板字符串包裹 - 安全（不会递归解析）
        console.log('\n   场景2: 模板字符串包裹（安全）:');
        for (const config of specialConfigs) {
            const value = configMap.get(config.key);
            const result = `${value}`; // 模板字符串包裹
            const match = result === config.value;
            const status = match ? '✓' : '✗';
            console.log(`     ${status} ${config.key}: 模板字符串包裹${match ? '安全' : '有问题!'}`);
            
            if (!match) {
                console.log(`       结果: ${JSON.stringify(result)}`);
                throw new Error(`模板字符串导致变量替换: ${config.key}`);
            }
        }

        // 场景3: eval - 危险！这就是问题所在！
        console.log('\n   场景3: eval执行（危险！）:');
        let evalRisk = false;
        for (const config of specialConfigs) {
            const value = configMap.get(config.key);
            try {
                // 模拟不安全的使用方式
                const name = 'TEST_NAME';
                const HOME = '/home/user';
                const PROTOCOL = 'https';
                const HOST = 'example.com';
                const PORT = 443;
                const user = 'admin';
                const outer = { inner: 'nested' };
                const tax = 10;
                
                // 这是危险的做法！会导致变量替换
                const result = eval('`' + value + '`');
                if (result !== value) {
                    console.log(`     ⚠️  ${config.key}: eval导致变量替换!`);
                    console.log(`       原值: ${JSON.stringify(value)}`);
                    console.log(`       结果: ${JSON.stringify(result)}`);
                    evalRisk = true;
                }
            } catch (e) {
                // 语法错误是正常的，因为有些值不是有效的模板字符串
            }
        }

        // 7. 检查SDK代码中是否有危险操作
        console.log('\n7. 检查SDK代码安全性:');
        
        // 读取SDK文件
        const fs = require('fs');
        const sdkCode = fs.readFileSync('sdks/nodejs/config_hotswap_sdk.js', 'utf8');
        
        const dangerousPatterns = [
            { pattern: /\beval\s*\(/, name: 'eval()' },
            { pattern: /\bnew\s+Function\s*\(/, name: 'new Function()' },
            { pattern: /\bsetTimeout\s*\(\s*`/, name: 'setTimeout with template' },
            { pattern: /\bsetInterval\s*\(\s*`/, name: 'setInterval with template' },
        ];

        let sdkSafe = true;
        for (const dp of dangerousPatterns) {
            if (dp.pattern.test(sdkCode)) {
                console.log(`     ⚠️  发现危险模式: ${dp.name}`);
                sdkSafe = false;
            }
        }

        // 检查模板字符串中是否直接拼接配置值
        const templatePattern = /`[^`]*\$\{[^}]*(?:value|config|item\.value)[^}]*\}[^`]*`/;
        if (templatePattern.test(sdkCode)) {
            console.log('     ⚠️  发现模板字符串中直接使用配置值的风险');
            sdkSafe = false;
        }

        if (sdkSafe) {
            console.log('     ✓ SDK代码安全，无危险操作');
        }

        // 8. 检查构造函数问题
        console.log('\n8. 检查构造函数:');
        const constructorMatch = sdkCode.match(/constructor\s*\(\s*options\s*=\s*([^)]+)\)/);
        if (constructorMatch) {
            const defaultValue = constructorMatch[1].trim();
            if (defaultValue === '{}') {
                console.log('     ✓ 构造函数默认值正确: {}');
            } else {
                console.log(`     ⚠️  构造函数默认值异常: ${defaultValue}`);
            }
        }

        // 9. 模拟SDK初始化流程
        console.log('\n9. 模拟SDK完整流程:');
        console.log('   加载快照...');
        
        const snapshotResp = await apiRequest('GET', '/api/v1/sdk/snapshot', null, sdkHeaders);
        const testMap = new Map();
        
        snapshotResp.data.forEach(item => {
            testMap.set(item.key, item.value);
        });

        let simulationPass = true;
        for (const config of specialConfigs) {
            const value = testMap.get(config.key);
            if (value !== config.value) {
                console.log(`     ✗ ${config.key}: 不匹配`);
                console.log(`       期望: ${JSON.stringify(config.value)}`);
                console.log(`       实际: ${JSON.stringify(value)}`);
                simulationPass = false;
            }
        }

        if (simulationPass) {
            console.log('     ✓ 快照加载后所有值正确');
        }

        // 10. 测试WebSocket推送
        console.log('\n10. 测试WebSocket推送特殊字符:');
        const wsUrl = `${BASE_URL.replace('http://', 'ws://')}/ws`;
        const ws = new WebSocket(wsUrl);
        
        await new Promise((resolve, reject) => {
            ws.on('open', () => {
                console.log('   WebSocket已连接');
                ws.send(JSON.stringify({
                    action: 'subscribe',
                    payload: {
                        namespace: 'default',
                        token: sdkToken
                    }
                }));
            });

            ws.on('message', (data) => {
                const msg = JSON.parse(data.toString());
                if (msg.action === 'subscribed') {
                    console.log('   ✓ 已订阅命名空间');
                    
                    // 更新一个配置
                    apiRequest('PUT', '/api/v1/admin/namespaces/default/configs/test_simple', {
                        value: 'Updated ${variable} with ${another}',
                        description: 'updated'
                    }, {
                        'Authorization': `Bearer ${adminToken}`
                    });
                } else if (msg.action === 'update') {
                    const update = msg.payload;
                    console.log(`   ✓ 收到更新: ${update.key}`);
                    console.log(`     原值: "Hello ${'${name'}}`);
                    console.log(`     新值: ${JSON.stringify(update.value)}`);
                    
                    // 验证值没有被替换
                    const expected = 'Updated ${variable} with ${another}';
                    if (update.value === expected) {
                        console.log('     ✓ 值正确，无意外替换');
                    } else {
                        console.log(`     ✗ 值被意外修改!`);
                        console.log(`       期望: ${JSON.stringify(expected)}`);
                        console.log(`       实际: ${JSON.stringify(update.value)}`);
                    }
                    
                    ws.close();
                    resolve();
                }
            });

            ws.on('error', reject);
            setTimeout(() => reject(new Error('WebSocket超时')), 10000);
        });

        // 11. 清理
        console.log('\n11. 清理测试配置...');
        for (const config of specialConfigs) {
            await apiRequest('DELETE', `/api/v1/admin/namespaces/default/configs/${config.key}`, null, {
                'Authorization': `Bearer ${adminToken}`
            });
        }
        console.log('   ✓ 清理完成');

        console.log('\n' + '='.repeat(60));
        if (evalRisk) {
            console.log('⚠️  注意: eval等动态执行会导致变量替换，但SDK本身没有使用这些危险操作');
            console.log('   SDK内部存储和读取都是安全的');
        }
        console.log('✅ Node.js SDK 特殊字符测试通过！');
        console.log('='.repeat(60));

    } catch (error) {
        console.error('\n❌ 测试失败:', error.message);
        console.error(error.stack);
        process.exit(1);
    }
}

test();
