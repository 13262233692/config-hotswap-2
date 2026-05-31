// 测试JS模板字符串中的转义
const key = "test_key";
const value = "Hello ${name}";

// 当前生成的警告模板字符串
const warn1 = `[ConfigHotswap] 配置值 '${key}' 包含模板字符串语法 '${'。
  为避免意外的变量替换，请注意...`;
console.log("Warn1:", warn1);

// 更安全的方式：使用字符串拼接
const warn2 = `[ConfigHotswap] 配置值 '${key}' 包含模板字符串语法 '\${'。\n  为避免意外的变量替换，请注意...`;
console.log("Warn2:", warn2);

// 验证String.raw是否正确
const escaped = "Hello ${name}".replace(/\$\{/g, String.raw`\${`);
console.log("Escaped:", escaped);

// 验证正则替换
const interpolated = "Hello ${name}, age: ${age}".replace(/\$\{([^}]+)\}/g, (match, varName) => {
  const vars = { name: "Alice", age: "25" };
  const trimmedName = varName.trim();
  if (Object.prototype.hasOwnProperty.call(vars, trimmedName)) {
    return String(vars[trimmedName]);
  }
  return match;
});
console.log("Interpolated:", interpolated);
