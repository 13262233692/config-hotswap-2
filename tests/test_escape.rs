fn main() {
    // 测试 String.raw 在 format! 中的表现
    let s1 = format!(r#"String.raw`\${{`"#);
    println!("String.raw: [{}]", s1);
    
    // 测试完整的 replace 语句
    let s2 = format!(r#"return value.replace(/\$\{{/g, String.raw`\${{`);"#);
    println!("Replace: [{}]", s2);
    
    // 测试正则 replace
    let s3 = format!(r#"return value.replace(/\$\{{([^}}]+)\}}/g, (match, varName) => {{"#);
    println!("Regex replace: [{}]", s3);
    
    // 测试 includes
    let s4 = format!(r#"value.includes('${{')"#);
    println!("Includes: [{}]", s4);
    
    // 测试警告模板字符串
    let s5 = format!(r#"`配置值 '${{key}}' 包含模板字符串语法 '${{'。`"#);
    println!("Warn template: [{}]", s5);
}
