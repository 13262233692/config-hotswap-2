const fs = require('fs');

// 读取Rust文件
let content = fs.readFileSync('d:/SOLO-1/config-hotswap-2/src/sdk_generator.rs', 'utf8');

console.log('Before fix:');
const lines = content.split('\n');
lines.forEach((line, i) => {
  if (line.includes('replace') || line.includes('includes')) {
    console.log(`Line ${i+1}: ${line.trim()}`);
  }
});

// 修复所有正则表达式中的多余反斜杠
// 把 \\}} 改成 \}}
content = content.replace(/\\\\\}\}/g, '\\}}');

console.log('\nAfter fix:');
const lines2 = content.split('\n');
lines2.forEach((line, i) => {
  if (line.includes('replace') || line.includes('includes')) {
    console.log(`Line ${i+1}: ${line.trim()}`);
  }
});

// 写入文件
fs.writeFileSync('d:/SOLO-1/config-hotswap-2/src/sdk_generator.rs', content);

console.log('\nFixed escape sequences in sdk_generator.rs');
