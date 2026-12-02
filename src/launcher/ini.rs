use encoding_rs::{Encoding, GB18030, UTF_8, UTF_16BE, UTF_16LE};
use std::ops::Range;

pub struct IniText {
    pub text: String,
    encoding: &'static Encoding,
    bom: &'static [u8],
}

impl IniText {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (encoding, bom) = if let Some((encoding, len)) = Encoding::for_bom(bytes) {
            let bom: &[u8] = match len {
                3 => b"\xef\xbb\xbf",
                _ if encoding == UTF_16LE => b"\xff\xfe",
                _ => b"\xfe\xff",
            };
            (encoding, bom)
        } else if std::str::from_utf8(bytes).is_ok() {
            (UTF_8, &[][..])
        } else {
            (GB18030, &[][..])
        };
        let text = encoding
            .decode_without_bom_handling_and_without_replacement(&bytes[bom.len()..])
            .ok_or("无法识别 INI 文件编码")?
            .into_owned();
        Ok(Self {
            text,
            encoding,
            bom,
        })
    }

    pub fn encode(&self, text: &str) -> Result<Vec<u8>, String> {
        let mut bytes = self.bom.to_vec();
        if self.encoding == UTF_16LE || self.encoding == UTF_16BE {
            for unit in text.encode_utf16() {
                bytes.extend(if self.encoding == UTF_16LE {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
        } else {
            let (encoded, _, errors) = self.encoding.encode(text);
            if errors {
                return Err("新值包含原文件编码无法表示的字符".into());
            }
            bytes.extend_from_slice(&encoded);
        }
        Ok(bytes)
    }
}

pub fn section(line: &str) -> Option<&str> {
    let (name, trailing) = line.trim().strip_prefix('[')?.split_once(']')?;
    let trailing = trailing.trim_start();
    (trailing.is_empty() || trailing.starts_with([';', '#'])).then(|| name.trim())
}

pub fn assignment(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    if line.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim_end(), value))
}

pub(super) fn value_span(value: &str) -> Range<usize> {
    let first = value.len() - value.trim_start().len();
    let mut quote = None;
    let mut escaped = false;
    let mut space = first != 0;
    let mut end = value.len();
    for (offset, ch) in value[first..].char_indices() {
        if escaped {
            escaped = false;
        } else if ch == '\\' && quote.is_some() {
            escaped = true;
        } else if quote == Some(ch) {
            quote = None;
        } else if quote.is_none() {
            if matches!(ch, ';' | '#') && space {
                end = first + offset;
                break;
            }
            if ch == '"' {
                quote = Some(ch);
            }
        }
        space = ch.is_whitespace();
    }
    if first == end && end < value.len() && first > 0 {
        return first - 1..first - 1;
    }
    first..first + value[first..end].trim_end().len()
}
