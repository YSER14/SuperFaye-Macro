//! 原神弹琴：曲谱数据模型、文本简谱解析与去重指纹。
//!
//! 统一约定：
//! - `LyreEvent::t_ms` / `d_ms` 是「音乐时间毫秒」：`tempo` 为 60 时 1000 等于一拍。
//!   播放时按 `60.0 / bpm` 缩放，因此同一份曲谱可以任意改速。
//! - 音符用 `(octave, degree)` 保存：octave 0=低音、1=中音、2=高音；degree 1..7=do..ti。
//!   按键字母在播放/展示时由 [`keys_for_notes`] 解析，方便整体升降八度。
//! - `fingerprint` 是内容级去重指纹（忽略文件来源、标题与时间微抖动）。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const TEMPO_MIN: f32 = 20.0;
pub const TEMPO_MAX: f32 = 300.0;
pub const DEFAULT_TEMPO: f32 = 100.0;
pub const DEFAULT_HOLD_MS: u32 = 60;
pub const DEFAULT_STAGGER_MS: u32 = 4;
pub const MAX_CHORD: usize = 8;

/// 低音 / 中音 / 高音三行，与游戏内乐器界面一致。
pub const ROWS: [&str; 3] = ["ZXCVBNM", "ASDFGHJ", "QWERTYU"];
pub type Note = (i8, u8);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LyreEvent {
    /// 起始时间（音乐时间毫秒，tempo=60 时即真实毫秒）
    #[serde(rename = "t")]
    pub t_ms: u32,
    /// 时值（音乐时间毫秒）
    #[serde(rename = "d")]
    pub d_ms: u32,
    /// 音符列表；空表示休止
    #[serde(rename = "n", default)]
    pub notes: Vec<Note>,
}

#[cfg(test)]
impl LyreEvent {
    pub fn is_rest(&self) -> bool {
        self.notes.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Song {
    pub schema: u32,
    pub id: String,
    pub title: String,
    /// `builtin` / `midi` / `text` / `import`
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub source_file: String,
    /// `builtin` 表示随程序附带的曲库；`import` 表示用户导入
    #[serde(default)]
    pub origin: String,
    pub tempo: f32,
    #[serde(default = "default_stagger")]
    pub stagger_ms: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub events: Vec<LyreEvent>,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub created_ms: u64,
}

fn default_stagger() -> u32 {
    DEFAULT_STAGGER_MS
}

/// 曲库列表用的轻量投影（不含 events）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongMeta {
    pub id: String,
    pub title: String,
    pub source: String,
    pub source_file: String,
    pub origin: String,
    pub tempo: f32,
    pub note_count: u32,
    pub duration_ms: u32,
    pub warnings: Vec<String>,
    pub fingerprint: String,
    pub created_ms: u64,
}

impl Song {
    pub fn note_count(&self) -> u32 {
        self.events.iter().map(|e| e.notes.len() as u32).sum()
    }

    pub fn duration_ms(&self) -> u32 {
        self.events
            .iter()
            .map(|e| e.t_ms.saturating_add(e.d_ms))
            .max()
            .unwrap_or(0)
    }

    /// 以给定 BPM 播放时的真实秒数。
    pub fn duration_secs_at(&self, bpm: f32) -> f64 {
        let bpm = if bpm.is_finite() && bpm > 0.0 {
            bpm
        } else {
            self.tempo.max(1.0)
        };
        f64::from(self.duration_ms()) / 1000.0 * 60.0 / f64::from(bpm)
    }

    pub fn meta(&self) -> SongMeta {
        SongMeta {
            id: self.id.clone(),
            title: self.title.clone(),
            source: self.source.clone(),
            source_file: self.source_file.clone(),
            origin: self.origin.clone(),
            tempo: self.tempo,
            note_count: self.note_count(),
            duration_ms: self.duration_ms(),
            warnings: self.warnings.clone(),
            fingerprint: self.fingerprint.clone(),
            created_ms: self.created_ms,
        }
    }

    /// 排序、补齐 id / 指纹 / 创建时间。所有新曲谱在落盘前都必须调用。
    pub fn finalize(mut self) -> Self {
        self.schema = SCHEMA_VERSION;
        self.events.sort_by_key(|e| (e.t_ms, e.d_ms));
        self.fingerprint = self.compute_fingerprint();
        if self.id.trim().is_empty() {
            self.id = format!("song-{}", &self.fingerprint[..16.min(self.fingerprint.len())]);
        }
        if self.created_ms == 0 {
            self.created_ms = now_ms();
        }
        if self.tempo < TEMPO_MIN || self.tempo > TEMPO_MAX || !self.tempo.is_finite() {
            self.tempo = DEFAULT_TEMPO;
        }
        self.stagger_ms = self.stagger_ms.min(500);
        self
    }

    /// 内容指纹：只取「时间 + 音高」，忽略标题、来源与毫秒级抖动。
    pub fn compute_fingerprint(&self) -> String {
        let mut canonical = String::with_capacity(self.events.len() * 24);
        for event in &self.events {
            // 10ms 量化，抑制不同 MIDI 导出造成的微小时间差
            canonical.push_str(&(event.t_ms / 10).to_string());
            canonical.push(':');
            let (keys, _) = keys_for_notes(&event.notes, 0);
            canonical.push_str(&keys.join(","));
            canonical.push(';');
        }
        format!("{:x}", md5::compute(canonical.as_bytes()))
    }

    pub fn resolved_keys(&self, transpose: i32) -> (Vec<Vec<String>>, u32) {
        let mut clamped = 0u32;
        let keys = self
            .events
            .iter()
            .map(|event| {
                let (keys, c) = keys_for_notes(&event.notes, transpose);
                clamped += c;
                keys
            })
            .collect();
        (keys, clamped)
    }
}

/// 把音符解析为琴键字母，`transpose` 为整体升降八度。
/// 返回 `(每小节的按键列表, 越界被夹到边缘键的音符数)`。
pub fn keys_for_notes(notes: &[Note], transpose: i32) -> (Vec<String>, u32) {
    let mut keys = Vec::with_capacity(notes.len());
    let mut clamped = 0u32;
    for &(octave, degree) in notes {
        if !(1..=7).contains(&degree) {
            continue;
        }
        let mut oct = i32::from(octave) + transpose;
        if oct < 0 {
            oct = 0;
            clamped += 1;
        } else if oct > 2 {
            oct = 2;
            clamped += 1;
        }
        let row = ROWS[oct as usize].as_bytes();
        let key = row[(degree - 1) as usize] as char;
        let key = key.to_string();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    (keys, clamped)
}

/// 琴键字母 → 音符，未知字母返回 None。
pub fn note_for_key(key: char) -> Option<Note> {
    let upper = key.to_ascii_uppercase();
    for (octave, row) in ROWS.iter().enumerate() {
        if let Some(index) = row.chars().position(|c| c == upper) {
            return Some((octave as i8, (index + 1) as u8));
        }
    }
    None
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// 文本简谱解析
// ---------------------------------------------------------------------------

struct LineParser {
    number: usize,
}

fn duration_of(suffix: &str, token: &str, line: usize) -> Result<f64, String> {
    let mut rest = suffix;
    let mut dotted = false;
    if let Some(stripped) = rest.strip_prefix('.') {
        dotted = true;
        rest = stripped;
    }
    let mut duration = 1.0f64;
    if let Some(num) = rest.strip_prefix(':') {
        duration = num
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("第 {line} 行：时值不合法：“{token}”"))?;
    } else if !rest.is_empty() {
        return Err(format!("第 {line} 行：无法识别的记号“{token}”"));
    }
    if dotted {
        duration *= 1.5;
    }
    if !(duration > 0.0 && duration <= 16.0) || !duration.is_finite() {
        return Err(format!("第 {line} 行：时值不合法：“{token}”"));
    }
    Ok(duration)
}

fn parse_note_token(token: &str, line: usize) -> Result<(Note, f64), String> {
    let chars: Vec<char> = token.chars().collect();
    if chars.is_empty() {
        return Err(format!("第 {line} 行：空音符"));
    }

    // 琴键字母写法：Q / A / Z，可带 . 与 :dur
    if chars[0].is_ascii_alphabetic() {
        if let Some(note) = note_for_key(chars[0]) {
            let suffix: String = chars[1..].iter().collect();
            let duration = duration_of(&suffix, token, line)?;
            return Ok((note, duration));
        }
        return Err(format!("第 {line} 行：无法识别的音符“{token}”"));
    }

    let mut octave: i8 = 1;
    let mut index = 0usize;
    match chars[0] {
        '<' => {
            octave = 0;
            index = 1;
        }
        '>' => {
            octave = 2;
            index = 1;
        }
        _ => {}
    }
    if index >= chars.len() || !('1'..='7').contains(&chars[index]) {
        return Err(format!("第 {line} 行：无法识别的音符“{token}”"));
    }
    let degree = chars[index].to_digit(10).unwrap_or(0) as u8;
    index += 1;

    if index < chars.len() {
        match chars[index] {
            '\'' => {
                if octave != 1 {
                    return Err(format!("第 {line} 行：八度标记重复：“{token}”"));
                }
                octave = 2;
                index += 1;
            }
            ',' => {
                if octave != 1 {
                    return Err(format!("第 {line} 行：八度标记重复：“{token}”"));
                }
                octave = 0;
                index += 1;
            }
            _ => {}
        }
    }
    let suffix: String = chars[index..].iter().collect();
    if suffix.contains('\'') || suffix.contains(',') {
        return Err(format!("第 {line} 行：八度标记重复：“{token}”"));
    }
    let duration = duration_of(&suffix, token, line)?;
    Ok(((octave, degree), duration))
}

fn tokenize(line: &str, number: usize) -> Result<Vec<String>, String> {
    let chars: Vec<char> = line.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if ch == '|' {
            tokens.push("|".to_string());
            index += 1;
            continue;
        }
        if ch == '[' {
            let end = chars[index..]
                .iter()
                .position(|&c| c == ']')
                .map(|offset| index + offset)
                .ok_or_else(|| format!("第 {number} 行：和弦缺少 “]”"))?;
            let mut cursor = end + 1;
            while cursor < chars.len()
                && !chars[cursor].is_whitespace()
                && chars[cursor] != '|'
                && chars[cursor] != '['
            {
                cursor += 1;
            }
            tokens.push(chars[index..cursor].iter().collect());
            index = cursor;
            continue;
        }
        let mut cursor = index;
        while cursor < chars.len()
            && !chars[cursor].is_whitespace()
            && chars[cursor] != '|'
            && chars[cursor] != '['
        {
            cursor += 1;
        }
        tokens.push(chars[index..cursor].iter().collect());
        index = cursor;
    }
    Ok(tokens)
}

fn parse_token(
    parser: &LineParser,
    token: &str,
) -> Result<Option<(Vec<Note>, f64, TokenKind)>, String> {
    if token == "|" {
        return Ok(None);
    }
    if let Some(rest) = token.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| format!("第 {} 行：和弦缺少 “]”", parser.number))?;
        let body = &rest[..end];
        let suffix = &rest[end + 1..];
        let duration = duration_of(suffix, token, parser.number)?;
        let mut notes: Vec<Note> = Vec::new();
        for part in body.split_whitespace() {
            if part.contains(':') {
                return Err(format!(
                    "第 {} 行：和弦内单个音不能写时值，请写在和弦后面，如 [1 3 5]:2",
                    parser.number
                ));
            }
            let (note, _) = parse_note_token(part, parser.number)?;
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        if notes.is_empty() {
            return Err(format!("第 {} 行：空和弦 “[]”", parser.number));
        }
        return Ok(Some((notes, duration, TokenKind::Note)));
    }
    if let Some(rest) = token.strip_prefix('-') {
        let duration = duration_of(rest, token, parser.number)?;
        return Ok(Some((Vec::new(), duration, TokenKind::Extend)));
    }
    if token.starts_with('0') {
        let duration = duration_of(&token[1..], token, parser.number)?;
        return Ok(Some((Vec::new(), duration, TokenKind::Rest)));
    }
    let (note, duration) = parse_note_token(token, parser.number)?;
    Ok(Some((vec![note], duration, TokenKind::Note)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Note,
    Rest,
    Extend,
}

/// 解析简谱文本。支持：`1`~`7`、`<1`/`1,`、`>1`/`1'`、`1:2`、`1.`、`-`、`0`、
/// `[1 3 5]:2`、直接写琴键 `Q/A/Z`、小节线 `|`、`#` 注释，以及
/// `@title` / `@tempo` / `@octave` / `@stagger` 指令。
pub fn parse_text_song(text: &str, fallback_title: &str) -> Result<Song, String> {
    let mut title = if fallback_title.trim().is_empty() {
        "未命名".to_string()
    } else {
        fallback_title.trim().to_string()
    };
    let mut tempo = DEFAULT_TEMPO;
    let mut octave_shift: i32 = 0;
    let mut stagger_ms = DEFAULT_STAGGER_MS;
    let mut events: Vec<LyreEvent> = Vec::new();
    let mut cursor = 0.0f64;

    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let without_comment = raw
            .split('#')
            .next()
            .unwrap_or("")
            .split('＃')
            .next()
            .unwrap_or("");
        let line = without_comment.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('@') {
            for mark in ['，', '、', '；', '：'] {
                if line.contains(mark) {
                    return Err(format!(
                        "第 {number} 行：检测到中文标点“{mark}”，请改用半角符号：\
                         空格分隔音符、: 表示时值、, 表示低八度"
                    ));
                }
            }
        }

        if let Some(body) = line.strip_prefix('@') {
            let body = body.trim();
            let (key, value) = match body.find(|c: char| c.is_whitespace() || c == ':' || c == '=') {
                Some(pos) => (
                    body[..pos].to_ascii_lowercase(),
                    body[pos + 1..].trim().to_string(),
                ),
                None => (body.to_ascii_lowercase(), String::new()),
            };
            match key.as_str() {
                "title" => {
                    if !value.is_empty() {
                        title = value;
                    }
                }
                "tempo" | "bpm" => {
                    let parsed: f32 = value
                        .parse()
                        .map_err(|_| format!("第 {number} 行：@tempo 需要一个数字"))?;
                    if !(TEMPO_MIN..=TEMPO_MAX).contains(&parsed) {
                        return Err(format!(
                            "第 {number} 行：@tempo 需在 {TEMPO_MIN}–{TEMPO_MAX} 之间"
                        ));
                    }
                    tempo = parsed;
                }
                "octave" | "shift" => {
                    let parsed: i32 = value
                        .parse()
                        .map_err(|_| format!("第 {number} 行：@octave 需要整数（如 -1、0、1）"))?;
                    if !(-2..=2).contains(&parsed) {
                        return Err(format!("第 {number} 行：@octave 只能是 -2 ~ 2"));
                    }
                    octave_shift = parsed;
                }
                "stagger" => {
                    let parsed: f32 = value
                        .parse()
                        .map_err(|_| format!("第 {number} 行：@stagger 需要一个秒数（如 0.08）"))?;
                    if !(0.0..=0.5).contains(&parsed) {
                        return Err(format!("第 {number} 行：@stagger 需在 0 ~ 0.5 秒之间"));
                    }
                    stagger_ms = (parsed * 1000.0).round() as u32;
                }
                other => return Err(format!("第 {number} 行：未知指令 @{other}")),
            }
            continue;
        }

        let parser = LineParser { number };
        for token in tokenize(line, number)? {
            let Some((mut notes, duration, kind)) = parse_token(&parser, &token)? else {
                continue;
            };
            match kind {
                TokenKind::Extend => {
                    let Some(last) = events.last_mut() else {
                        return Err(format!("第 {number} 行：“-”前面没有可延长的音符"));
                    };
                    last.d_ms = last.d_ms.saturating_add((duration * 1000.0).round() as u32);
                    cursor += duration;
                }
                TokenKind::Rest => {
                    events.push(LyreEvent {
                        t_ms: (cursor * 1000.0).round() as u32,
                        d_ms: (duration * 1000.0).round() as u32,
                        notes: Vec::new(),
                    });
                    cursor += duration;
                }
                TokenKind::Note => {
                    if octave_shift != 0 {
                        for note in &mut notes {
                            note.0 += octave_shift as i8;
                        }
                    }
                    events.push(LyreEvent {
                        t_ms: (cursor * 1000.0).round() as u32,
                        d_ms: (duration * 1000.0).round() as u32,
                        notes,
                    });
                    cursor += duration;
                }
            }
        }
    }

    if events.iter().all(|e| e.notes.is_empty()) {
        return Err("曲谱中没有任何音符".to_string());
    }

    let song = Song {
        schema: SCHEMA_VERSION,
        id: String::new(),
        title,
        source: "text".to_string(),
        source_file: String::new(),
        origin: "import".to_string(),
        tempo,
        stagger_ms,
        warnings: Vec::new(),
        events,
        fingerprint: String::new(),
        created_ms: 0,
    };
    Ok(song.finalize())
}

// ---------------------------------------------------------------------------
// 文件读写
// ---------------------------------------------------------------------------

pub fn song_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

pub fn save_song(dir: &Path, song: &Song) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|err| format!("创建曲库目录失败：{err}"))?;
    let path = song_path(dir, &song.id);
    let text = serde_json::to_string(song).map_err(|err| format!("序列化曲谱失败：{err}"))?;
    std::fs::write(&path, text).map_err(|err| format!("写入曲谱失败：{err}"))?;
    Ok(path)
}

pub fn load_song(path: &Path) -> Result<Song, String> {
    let raw = std::fs::read_to_string(path).map_err(|err| format!("读取失败：{err}"))?;
    let mut song: Song = serde_json::from_str(&raw).map_err(|err| format!("曲谱 JSON 无效：{err}"))?;
    if song.fingerprint.is_empty() {
        song.fingerprint = song.compute_fingerprint();
    }
    Ok(song)
}

/// 归一化标题，用于「同名不同编排」的二次去重。
pub fn normalize_title(title: &str) -> String {
    let lower = title.to_lowercase();
    let mut cleaned = String::with_capacity(lower.len());
    for ch in lower.chars() {
        if ch.is_alphanumeric() {
            cleaned.push(ch);
        }
    }
    for tag in [
        "钢琴", "完整版", "纯音乐", "伴奏", "简单版", "精简版", "cover", "midi", "mid", "原神",
        "琴谱", "谱",
    ] {
        cleaned = cleaned.replace(tag, "");
    }
    cleaned
}

/// 判断一份曲谱是否比另一份「更值得保留」：音符更多 → 更长 → 先导入。
pub fn is_richer(candidate: &Song, incumbent: &Song) -> bool {
    let cand_notes = candidate.note_count();
    let inc_notes = incumbent.note_count();
    if cand_notes != inc_notes {
        return cand_notes > inc_notes;
    }
    let cand_len = candidate.duration_ms();
    let inc_len = incumbent.duration_ms();
    if cand_len != inc_len {
        return cand_len > inc_len;
    }
    candidate.created_ms < incumbent.created_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_notation_layout_and_durations() {
        let song = parse_text_song(
            "@title 测试\n@tempo 120\n1 2 3 4 5 6 7 | <1 >1 0 - | [1 3 5]:2",
            "",
        )
        .expect("parse");
        assert_eq!(song.title, "测试");
        assert_eq!(song.tempo, 120.0);
        assert_eq!(song.note_count(), 12);
        assert_eq!(
            keys_for_notes(&song.events[7].notes, 0).0,
            vec!["Z".to_string()]
        );
        assert_eq!(
            keys_for_notes(&song.events[8].notes, 0).0,
            vec!["Q".to_string()]
        );
        assert!(song.events[9].notes.is_empty());
        assert_eq!(
            keys_for_notes(&song.events[10].notes, 0).0,
            vec!["A".to_string(), "D".to_string(), "G".to_string()]
        );
        // 休止后跟 “-”，时值延长到两拍
        assert_eq!(song.events[9].d_ms, 2000);
        assert_eq!(song.duration_ms(), 13000);
    }

    #[test]
    fn dotted_and_sustain_and_key_letters_work() {
        let song = parse_text_song("Q:0.5 A. Z 1:2", "").expect("parse");
        assert_eq!(
            song.events.iter().map(|e| e.d_ms).collect::<Vec<_>>(),
            vec![500, 1500, 1000, 2000]
        );
    }

    #[test]
    fn rejects_invalid_notes_and_chinese_punctuation() {
        assert!(parse_text_song("8", "").is_err());
        assert!(parse_text_song("1，2", "").is_err());
        assert!(parse_text_song("0 0 0", "").is_err());
    }

    #[test]
    fn transpose_clamps_out_of_range_notes() {
        let song = parse_text_song(">7", "").unwrap();
        let (keys, clamped) = keys_for_notes(&song.events[0].notes, 2);
        assert_eq!(keys, vec!["U".to_string()]);
        assert_eq!(clamped, 1);
    }

    #[test]
    fn fingerprint_ignores_title_and_minor_timing_jitter() {
        let a = parse_text_song("@title A\n1 2 3", "").unwrap();
        let b = parse_text_song("@title B\n1 2 3", "").unwrap();
        assert_eq!(a.fingerprint, b.fingerprint);
        let mut c = a.clone();
        c.events[0].t_ms += 4;
        assert_eq!(a.fingerprint, c.finalize().fingerprint);
    }
}
