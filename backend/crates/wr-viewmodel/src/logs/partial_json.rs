//! 日志正文 JSON 解析与截断 JSON 的部分树恢复
//! （移植 `pages/home/shared/logs/partial-json.ts`）。
//!
//! `parse_partial_json` 是递归下降解析：文本尽头只可能来自截断——丢弃截断
//! 处未完成的标量/键值对，按已收集条目闭合容器；任何语法错误（非截断的
//! 畸形文本）整体放弃返回 `None`。仅接受 `{` / `[` 开头的文本。

use serde_json::{Map, Number, Value};

/// `parseLogJson`：等价 `JSON.parse`，失败返回 `None`。
pub fn parse_log_json(value: &str) -> Option<Value> {
    serde_json::from_str(value).ok()
}

/// `parsePartialJson`：截断 JSON 的部分树恢复，失败返回 `None`。
pub fn parse_partial_json(value: &str) -> Option<Value> {
    let mut parser = PartialJsonParser::new(value);
    parser.parse_root()
}

enum PartialResult {
    Done(Value),
    Eof,
    Syntax,
}

enum StringResult {
    Done(String),
    Eof,
    Syntax,
}

struct PartialJsonParser {
    text: Vec<char>,
    pos: usize,
    /// 任一层在文本尽头截断（eof）时置位：截断恢复的合法性凭证。
    /// 区分「截断文本」与「完整 JSON 后跟垃圾尾巴」—— 前者接受，
    /// 后者整体拒绝（不是单个 JSON 文档）。
    hit_eof: bool,
}

impl PartialJsonParser {
    fn new(value: &str) -> Self {
        Self {
            text: value.chars().collect(),
            pos: 0,
            hit_eof: false,
        }
    }

    fn parse_root(&mut self) -> Option<Value> {
        self.skip_ws();
        match self.peek() {
            Some('{') | Some('[') => {}
            _ => return None,
        }
        let result = self.parse_value();
        let value = match result {
            PartialResult::Done(value) => value,
            PartialResult::Eof | PartialResult::Syntax => return None,
        };
        if self.hit_eof {
            return Some(value);
        }
        // 完整解析（无截断）时根值之后只允许空白：还有残余说明这不是单个
        // JSON 文档。
        self.skip_ws();
        if self.pos < self.text.len() {
            return None;
        }
        Some(value)
    }

    fn parse_value(&mut self) -> PartialResult {
        let Some(ch) = self.peek() else {
            self.hit_eof = true;
            return PartialResult::Eof;
        };
        match ch {
            '{' => self.parse_object(),
            '[' => self.parse_array(),
            '"' => match self.parse_string() {
                StringResult::Done(text) => PartialResult::Done(Value::String(text)),
                StringResult::Eof => PartialResult::Eof,
                StringResult::Syntax => PartialResult::Syntax,
            },
            '-' | '0'..='9' => self.parse_number(),
            't' | 'f' | 'n' => self.parse_literal(),
            _ => PartialResult::Syntax,
        }
    }

    /// 对象：截断（自身 eof 或条目值 eof）时按已收集条目收尾；语法错误传播。
    fn parse_object(&mut self) -> PartialResult {
        self.pos += 1; // 消费 '{'
        let mut entries = Map::new();
        loop {
            self.skip_ws();
            let Some(ch) = self.peek() else {
                self.hit_eof = true;
                return PartialResult::Done(Value::Object(entries));
            };
            match ch {
                '}' => {
                    self.pos += 1;
                    return PartialResult::Done(Value::Object(entries));
                }
                ',' => {
                    // 条目分隔；开头出现逗号（`{"a":1,,` / `{,`）按语法错误对待。
                    if entries.is_empty() && self.last_meaningful_was_opener() {
                        return PartialResult::Syntax;
                    }
                    self.pos += 1;
                    continue;
                }
                '"' => {}
                _ => return PartialResult::Syntax,
            }
            let key = match self.parse_string() {
                StringResult::Done(key) => key,
                StringResult::Eof => {
                    self.hit_eof = true;
                    return PartialResult::Done(Value::Object(entries));
                }
                StringResult::Syntax => return PartialResult::Syntax,
            };
            self.skip_ws();
            match self.peek() {
                None => {
                    self.hit_eof = true;
                    return PartialResult::Done(Value::Object(entries));
                }
                Some(':') => {
                    self.pos += 1;
                }
                Some(_) => return PartialResult::Syntax,
            }
            self.skip_ws();
            match self.parse_value() {
                PartialResult::Done(value) => {
                    entries.insert(key, value);
                }
                PartialResult::Eof => {
                    // 截断：丢弃该条目（键一并丢）。
                    self.hit_eof = true;
                    return PartialResult::Done(Value::Object(entries));
                }
                PartialResult::Syntax => return PartialResult::Syntax,
            }
        }
    }

    /// 数组：语义同 `parse_object`。
    fn parse_array(&mut self) -> PartialResult {
        self.pos += 1; // 消费 '['
        let mut items: Vec<Value> = Vec::new();
        let mut expect_value = true;
        loop {
            self.skip_ws();
            let Some(ch) = self.peek() else {
                self.hit_eof = true;
                return PartialResult::Done(Value::Array(items));
            };
            match ch {
                ']' => {
                    if expect_value && !items.is_empty() {
                        return PartialResult::Syntax;
                    }
                    self.pos += 1;
                    return PartialResult::Done(Value::Array(items));
                }
                ',' => {
                    if expect_value {
                        return PartialResult::Syntax;
                    }
                    self.pos += 1;
                    expect_value = true;
                    continue;
                }
                _ => {}
            }
            if !expect_value {
                return PartialResult::Syntax;
            }
            match self.parse_value() {
                PartialResult::Done(value) => {
                    items.push(value);
                    expect_value = false;
                }
                PartialResult::Eof => {
                    self.hit_eof = true;
                    return PartialResult::Done(Value::Array(items));
                }
                PartialResult::Syntax => return PartialResult::Syntax,
            }
        }
    }

    /// 字符串：未闭合即截断（eof）；转义按 JSON 语义解码（`\n`/`\uXXXX` 等）。
    fn parse_string(&mut self) -> StringResult {
        self.pos += 1; // 消费 '"'
        let mut out = String::new();
        while self.pos < self.text.len() {
            let ch = self.text[self.pos];
            if ch == '\\' {
                match self.decode_escape(&mut out) {
                    EscapeOutcome::Ok => continue,
                    EscapeOutcome::Eof => {
                        self.hit_eof = true;
                        return StringResult::Eof;
                    }
                    EscapeOutcome::Syntax => return StringResult::Syntax,
                }
            }
            if ch == '"' {
                self.pos += 1;
                return StringResult::Done(out);
            }
            out.push(ch);
            self.pos += 1;
        }
        self.hit_eof = true;
        StringResult::Eof
    }

    /// 消费一个以 `\` 起始的转义序列并追加到 `out`；文本在序列中途结束 →
    /// eof；非法转义 → syntax。
    fn decode_escape(&mut self, out: &mut String) -> EscapeOutcome {
        let Some(kind) = self.text.get(self.pos + 1).copied() else {
            return EscapeOutcome::Eof;
        };
        if kind == 'u' {
            let hex_start = self.pos + 2;
            let hex_end = (hex_start + 4).min(self.text.len());
            let hex: String = self.text[hex_start..hex_end].iter().collect();
            if hex.len() != 4 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
                // 不足 4 位：文本也到此为止按截断，否则按语法错误。
                return if self.pos + 2 + hex.len() >= self.text.len() {
                    EscapeOutcome::Eof
                } else {
                    EscapeOutcome::Syntax
                };
            }
            self.pos += 6;
            let code = u32::from_str_radix(&hex, 16).unwrap_or(0);
            if (0xD800..=0xDBFF).contains(&code) {
                // 高位代理：紧跟 `\uXXXX` 低位代理时合并为一个码点。
                let low = self.try_consume_low_surrogate();
                match low {
                    Some(low_code) => {
                        let combined = 0x10000 + ((code - 0xD800) << 10) + (low_code - 0xDC00);
                        out.push(char::from_u32(combined).unwrap_or('\u{FFFD}'));
                    }
                    None => out.push('\u{FFFD}'),
                }
            } else if (0xDC00..=0xDFFF).contains(&code) {
                out.push('\u{FFFD}');
            } else {
                out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
            }
            return EscapeOutcome::Ok;
        }
        let decoded = match kind {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{0008}',
            'f' => '\u{000C}',
            '"' | '\\' | '/' => kind,
            _ => return EscapeOutcome::Syntax,
        };
        self.pos += 2;
        out.push(decoded);
        EscapeOutcome::Ok
    }

    /// 尝试消费紧随高代理之后的 `\uXXXX` 低位代理；不匹配时不前进。
    fn try_consume_low_surrogate(&mut self) -> Option<u32> {
        if self.text.get(self.pos) != Some(&'\\') || self.text.get(self.pos + 1) != Some(&'u') {
            return None;
        }
        let hex_start = self.pos + 2;
        if hex_start + 4 > self.text.len() {
            return None;
        }
        let hex: String = self.text[hex_start..hex_start + 4].iter().collect();
        if !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return None;
        }
        let code = u32::from_str_radix(&hex, 16).ok()?;
        if !(0xDC00..=0xDFFF).contains(&code) {
            return None;
        }
        self.pos += 6;
        Some(code)
    }

    fn parse_number(&mut self) -> PartialResult {
        let start = self.pos;
        let mut end = start;
        if self.text.get(end) == Some(&'-') {
            end += 1;
        }
        // 正则要求首字符是数字（`--3` 等畸形按语法错误）。
        if !self.text.get(end).is_some_and(|ch| ch.is_ascii_digit()) {
            return PartialResult::Syntax;
        }
        end += 1;
        while let Some(ch) = self.text.get(end) {
            if ch.is_ascii_digit() || matches!(ch, '.' | 'e' | 'E' | '+' | '-') {
                end += 1;
            } else {
                break;
            }
        }
        let raw: String = self.text[start..end].iter().collect();
        let raw_len = end - start;
        match parse_js_number(&raw) {
            Some(number) => {
                self.pos = end;
                PartialResult::Done(Value::Number(number))
            }
            None => {
                // `1e`（指数中途截断）在文本尽头按截断丢弃；畸形按语法错误。
                if self.pos + raw_len >= self.text.len() {
                    self.hit_eof = true;
                    PartialResult::Eof
                } else {
                    PartialResult::Syntax
                }
            }
        }
    }

    fn parse_literal(&mut self) -> PartialResult {
        let remaining = &self.text[self.pos..];
        for literal in ["true", "false", "null"] {
            if remaining.len() >= literal.len()
                && literal
                    .chars()
                    .zip(remaining.iter())
                    .all(|(l, ch)| l == *ch)
            {
                self.pos += literal.len();
                let value = match literal {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    _ => Value::Null,
                };
                return PartialResult::Done(value);
            }
        }
        // 字面量真前缀且文本到此为止：截断（如 `tru`）；否则语法错误。
        for literal in ["true", "false", "null"] {
            if remaining.len() < literal.len()
                && literal
                    .chars()
                    .zip(remaining.iter())
                    .all(|(l, ch)| l == *ch)
            {
                self.hit_eof = true;
                return PartialResult::Eof;
            }
        }
        PartialResult::Syntax
    }

    /// 对象首条目前的逗号判定辅助：`{,` 形态。
    fn last_meaningful_was_opener(&self) -> bool {
        self.text[..self.pos]
            .iter()
            .rev()
            .find(|ch| !ch.is_whitespace())
            .is_some_and(|ch| *ch == '{')
    }

    fn skip_ws(&mut self) {
        while self.text.get(self.pos).is_some_and(|ch| ch.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.pos).copied()
    }
}

enum EscapeOutcome {
    Ok,
    Eof,
    Syntax,
}

/// 模拟 JS `Number(raw)`：合法十进制数字面量 → 有限 f64；否则 `None`。
///
/// 与 JS 的差异：JS `Number("1e999")` 得到 `Infinity`（非 NaN，会被接受），
/// `serde_json::Number` 无法表示非有限值，这里按解析失败处理。
fn parse_js_number(raw: &str) -> Option<Number> {
    let (negative, body) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    if body.is_empty() {
        return None;
    }
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };
    let mut seen_dot = false;
    let mut digits_before = 0usize;
    for ch in mantissa.chars() {
        if ch.is_ascii_digit() {
            if !seen_dot {
                digits_before += 1;
            }
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return None;
        }
    }
    if digits_before == 0 {
        return None;
    }
    if let Some(exp) = exponent {
        let exp_body = exp.strip_prefix('+').unwrap_or(exp);
        let exp_body = exp_body.strip_prefix('-').unwrap_or(exp_body);
        if exp_body.is_empty() || !exp_body.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
    }
    let mantissa_norm = mantissa.strip_suffix('.').unwrap_or(mantissa);
    let mut normalized = String::new();
    if negative {
        normalized.push('-');
    }
    normalized.push_str(mantissa_norm);
    if let Some(exp) = exponent {
        normalized.push('e');
        normalized.push_str(exp);
    }
    let value = normalized.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
        return Some(Number::from(value as i64));
    }
    Number::from_f64(value)
}
