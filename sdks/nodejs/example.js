const ConfigHotswap = require('./config_hotswap_sdk');

async function main() {
  const client = new ConfigHotswap({
    serverUrl: 'http://localhost:8080',
    namespace: 'default',
    token: 'YOUR_TOKEN_HERE'
  });

  client.onAnyChange(({ key, value, operation }) => {
    console.log(`Config changed: ${key} = ${JSON.stringify(value)} (${operation})`);
  });

  client.onChange('feature.flag1', ({ value, operation }) => {
    console.log(`Feature flag1 changed: ${JSON.stringify(value)} (${operation})`);
  });

  try {
    await client.init();

    console.log('All configs:', client.getAll());
    console.log('feature.flag1:', client.get('feature.flag1', false));
    console.log('db.connection:', client.get('db.connection', 'default'));

    setInterval(() => {
      console.log('Current configs:', client.getAll());
    }, 5000);
  } catch (error) {
    console.error('Failed to initialize:', error);
  }
}

main().catch(console.error);
