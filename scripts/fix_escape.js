const fs = require('fs');

// 读取Rust文件
let content = fs.readFileSync('d:/SOLO-1/config-hotswap-2/src/sdk_generator.rs', 'utf8');

// 修复正则表达式中的多余反斜杠
// 把 /\\$\\{{ 改成 /\$\{{
content = content.replace(/\/\\\\\$\\\\\{\{/g, '/\\$\\{{');

// 把 \\}}\}/g 改成 \}}\}/g
content = content.replace(/\\\\\}\}\}\/g/g, '\\}}\}/g');

// 把 '\\\\${{{{' 改成 '\\${{{'
content = content.replace(/'\\\\\\\\\$\{\{\{\{'/g, "'\\\\${{{'");

// 把 /\\$\\{{/g 改成 /\$\{{/g
content = content.replace(/\/\\\\\$\\\\\{\{\/g/g, '/\\$\\{{/g');

// 写入文件
fs.writeFileSync('d:/SOLO-1/config-hotswap-2/src/sdk_generator.rs', content);

console.log('Fixed escape sequences in sdk_generator.rs');

// 验证修复
const lines = content.split('\n');
lines.forEach((line, i) => {
  if (line.includes('replace') || line.includes('includes')) {
    console.log(`Line ${i+1}: ${line.trim()}`);
  }
});
