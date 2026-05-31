// 测试正则表达式转义问题
const regex1 = /\\$\\{([^}]+)\\}/g;  // 当前SDK生成的
const regex2 = /\$\{([^}]+)\}/g;      // 我们需要的
const testStr = 'Hello ${name}, age: ${age}';

console.log('Current regex (from SDK):', regex1);
console.log('Match result:', testStr.match(regex1));

console.log('\nDesired regex:', regex2);
console.log('Match result:', testStr.match(regex2));

console.log('\nReplace with regex2:');
console.log(testStr.replace(regex2, (m, name) => name === 'name' ? 'Alice' : '25'));
