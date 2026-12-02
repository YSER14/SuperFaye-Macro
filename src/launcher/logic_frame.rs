use std::io::Read;
use std::ops::Range;
use std::path::Path;

use serde_json::{Value, json};

use super::ini::{self, IniText};
use super::plugins::regular_metadata;
use crate::macro_io::parser::write_bytes_atomic;

pub(super) const FILE_NAME: &str = "LogicFrame.ini";
const MAX_INI_BYTES: u64 = 1024 * 1024;

#[derive(Default)]
struct LogicalFps {
    value: Option<Range<usize>>,
    section_end: Option<usize>,
}

fn locate(text: &str) -> Result<LogicalFps, String> {
    let mut found = LogicalFps::default();
    let mut offset = 0;
    let mut in_section = false;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        if let Some(section) = ini::section(body) {
            in_section = section.eq_ignore_ascii_case("LogicalFps");
            if in_section && found.section_end.is_some() {
                return Err("INI 中存在多个 LogicalFps 段".into());
            }
        } else if in_section
            && let Some((key, raw)) = ini::assignment(body)
            && key.eq_ignore_ascii_case("Value")
        {
            if found.value.is_some() {
                return Err("LogicalFps 段中存在多个 Value 项".into());
            }
            let start = offset + body.len() - raw.len();
            let span = ini::value_span(raw);
            found.value = Some(start + span.start..start + span.end);
        }
        offset += line.len();
        if in_section {
            found.section_end = Some(offset);
        }
    }
    Ok(found)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    if !path.is_absolute()
        || !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(FILE_NAME))
    {
        return Err("请选择 LogicFrame.ini 文件".into());
    }
    let meta = regular_metadata(path).ok_or("LogicFrame.ini 不存在或不是普通文件")?;
    if meta.len() > MAX_INI_BYTES {
        return Err("LogicFrame.ini 大小超过 1 MB".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_INI_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("读取 LogicFrame.ini 失败：{err}"))?;
    if bytes.len() as u64 > MAX_INI_BYTES {
        return Err("LogicFrame.ini 大小超过 1 MB".into());
    }
    Ok(bytes)
}

fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", md5::compute(bytes))
}

fn report(path: &Path, bytes: &[u8], text: &str, found: &LogicalFps) -> Value {
    json!({
        "path": path.to_string_lossy(),
        "value": found.value.as_ref().map(|span| &text[span.clone()]),
        "revision": fingerprint(bytes),
    })
}

pub(super) fn status(path: &Path) -> Result<Value, String> {
    let bytes = read(path)?;
    let ini = IniText::decode(&bytes)?;
    let found = locate(&ini.text)?;
    Ok(report(path, &bytes, &ini.text, &found))
}

pub(super) fn set_value(path: &Path, fps: i32, revision: &str) -> Result<Value, String> {
    let before = read(path)?;
    let changed = "LogicFrame.ini 已有改动，请先重新读取";
    if fingerprint(&before) != revision {
        return Err(changed.into());
    }
    let ini = IniText::decode(&before)?;
    let found = locate(&ini.text)?;
    let mut text = ini.text.clone();
    if let Some(span) = found.value {
        let quoted = text[span.clone()].starts_with('"') && text[span.clone()].ends_with('"');
        let replacement = if quoted {
            format!("\"{fps}\"")
        } else {
            fps.to_string()
        };
        text.replace_range(span, &replacement);
    } else {
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let at = found.section_end.unwrap_or(text.len());
        let prefix = if at > 0 && !text[..at].ends_with('\n') {
            eol
        } else {
            ""
        };
        let header = if found.section_end.is_none() {
            format!("[LogicalFps]{eol}")
        } else {
            String::new()
        };
        text.insert_str(at, &format!("{prefix}{header}Value={fps}{eol}"));
    }
    let after = ini.encode(&text)?;
    if before != after {
        if read(path)? != before {
            return Err(changed.into());
        }
        write_bytes_atomic(path, &after)
            .map_err(|err| format!("保存 LogicFrame.ini 失败：{err}"))?;
    }
    Ok(report(path, &after, &text, &locate(&text)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_utf16_bom_crlf_comments_and_unrelated_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let raw = "[LogicalFps]\r\n Value = \"220\" ; 帧率\r\n[Else]\r\nValue=11\r\n";
        let encode = |text: &str| {
            [0xff, 0xfe]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect::<Vec<_>>()
        };
        std::fs::write(&path, encode(raw)).unwrap();
        let revision = status(&path).unwrap()["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        set_value(&path, 120, &revision).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            encode(&raw.replace("220", "120"))
        );
        assert!(set_value(&path, 60, &revision).is_err());
    }

    #[test]
    fn inserts_missing_value_and_rejects_ambiguous_sections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "[LogicalFps]\n[Else]\nValue=11").unwrap();
        let info = status(&path).unwrap();
        set_value(&path, 60, info["revision"].as_str().unwrap()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[LogicalFps]\nValue=60\n[Else]\nValue=11"
        );
        assert!(locate("[LogicalFps]\nValue=100\n[LogicalFPS]\nValue=120").is_err());
    }
}
