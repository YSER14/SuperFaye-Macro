//! 原神弹琴：MIDI 音符 → 21 键事件序列。
//!
//! 映射规则与参考实现 `midi_song.py` 完全一致：
//!
//! - 白键表 `{0,2,4,5,7,9,11}`，黑键吸附最近的 pc（等距时取较小的 pc）。
//! - 自动移调：中位音高 `med` → `shift = 12 * round((66 - med) / 12)`，夹到 ±24；
//!   再叠加调用方给的 `transpose`。
//! - 折叠进 `[low, high]`：默认 48..83；`range_octaves` 为 1 / 2 / 3 时分别是
//!   60..71 / 60..83 / 48..83。
//! - 起点相差 ≤ `merge_ms`（默认 30ms）的音符合并成一个事件；`melody_only` 只保留最高音；
//!   同一事件按键去重，最多 `max_chord`（默认 8）个。
//! - 事件时值 = 下一个事件起点 - 当前起点（最小 30ms）；最后一个事件用组内最大结束时间。
//! - 开头留白（> 50ms）生成一个休止事件。
//!
//! 输出 `Song`：`tempo = 60`（事件时间即原 MIDI 秒数 ×1000）、`source = "midi"`、
//! `origin = "import"`；构建内置曲库时由 `library` 覆盖 `origin`。

use std::path::Path;

use super::midi::{MidiNote, parse_midi_file};
use super::model::{self, DEFAULT_STAGGER_MS, LyreEvent, MAX_CHORD, Note, SCHEMA_VERSION, Song};

/// 21 键音域下界（C3）。
const LOW: i32 = 48;
/// 21 键音域上界（B5）。
const HIGH: i32 = 83;
/// 自动移调的目标中位音高（F#4）。
const CENTER: i32 = 66;
/// 自动移调的最大幅度（半音）。
const MAX_SHIFT: i32 = 24;
/// 白键的半音位置（pc），下标即行内度数 - 1。
const WHITE_KEYS: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
/// 事件时值下限（秒）。
const MIN_EVENT_SEC: f64 = 0.03;
/// 最后一个事件的时值下限（秒），与参考实现一致。
const MIN_LAST_EVENT_SEC: f64 = 0.1;
/// 开头留白阈值（秒）。
const REST_THRESHOLD_SEC: f64 = 0.05;
/// 单个事件的最小跨度（秒），与参考实现一致。
const MIN_GROUP_SPAN_SEC: f64 = 0.05;

/// MIDI → 21 键的转换参数。
#[derive(Debug, Clone, PartialEq)]
pub struct ConvertOptions {
    /// 单个事件最多保留几个键
    pub max_chord: usize,
    /// 和弦合并窗口（毫秒）
    pub merge_ms: f64,
    /// 在自动移调之上再整体升降的半音数
    pub transpose: i32,
    /// `Some(1|2|3)` 时把音域收窄到 60..71 / 60..83 / 48..83
    pub range_octaves: Option<u8>,
    /// 只保留和弦中的最高音
    pub melody_only: bool,
    /// 过滤低于此音高的音符
    pub min_pitch: Option<u8>,
    /// 过滤高于此音高的音符
    pub max_pitch: Option<u8>,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            max_chord: MAX_CHORD,
            merge_ms: 30.0,
            transpose: 0,
            range_octaves: None,
            melody_only: false,
            min_pitch: None,
            max_pitch: None,
        }
    }
}

/// 合并后的中间事件：起点、组内最大结束时间、已解析成 21 键的音符。
struct Group {
    start_s: f64,
    end_s: f64,
    notes: Vec<Note>,
}

/// 把 MIDI 音符转换成可直接落盘的 `Song`。
pub fn notes_to_song(
    notes: &[MidiNote],
    title: &str,
    opts: &ConvertOptions,
) -> Result<Song, String> {
    let mut notes: Vec<MidiNote> = notes.to_vec();
    notes.sort_by(|a, b| {
        a.start_s
            .total_cmp(&b.start_s)
            .then_with(|| a.pitch.cmp(&b.pitch))
    });
    retain_pitch_window(&mut notes, opts.min_pitch, opts.max_pitch);
    if notes.is_empty() {
        return Err("没有可用的音符".to_string());
    }

    let (low, high) = match opts.range_octaves {
        Some(1) => (60, 71),
        Some(2) => (60, 83),
        Some(3) => (48, 83),
        _ => (LOW, HIGH),
    };

    // 自动移调：把中位音高拉到 66 附近；round 采用「四舍六入五成双」。
    let mut pitches: Vec<i32> = notes.iter().map(|note| i32::from(note.pitch)).collect();
    pitches.sort_unstable();
    let median = pitches[pitches.len() / 2];
    let auto_shift = (12.0 * round_half_even(f64::from(CENTER - median) / 12.0)) as i32;
    let auto_shift = auto_shift.clamp(-MAX_SHIFT, MAX_SHIFT);
    let shift = auto_shift.saturating_add(opts.transpose);

    let merge_sec = opts.merge_ms / 1000.0;
    let mut merged: Vec<Group> = Vec::new();
    let mut group: Vec<MidiNote> = Vec::new();
    let mut group_start = 0.0f64;
    for note in &notes {
        if group.is_empty() {
            group.push(*note);
            group_start = note.start_s;
        } else if note.start_s - group_start <= merge_sec {
            group.push(*note);
        } else {
            flush_group(&mut group, group_start, shift, low, high, opts, &mut merged);
            group.push(*note);
            group_start = note.start_s;
        }
    }
    flush_group(&mut group, group_start, shift, low, high, opts, &mut merged);

    // 同一时间点的事件再合并一次（浮点误差内的「同时」）。
    merged.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    let mut events: Vec<Group> = Vec::with_capacity(merged.len());
    for item in merged {
        match events.last_mut() {
            Some(last) if (last.start_s - item.start_s).abs() < 1e-6 => {
                last.end_s = last.end_s.max(item.end_s);
                for note in item.notes {
                    if !last.notes.contains(&note) {
                        last.notes.push(note);
                    }
                }
            }
            _ => events.push(item),
        }
    }

    let mut lyre_events: Vec<LyreEvent> = Vec::with_capacity(events.len() + 1);
    // 开头留白 → 休止事件。
    if let Some(first) = events.first() {
        if first.start_s > REST_THRESHOLD_SEC {
            lyre_events.push(LyreEvent {
                t_ms: 0,
                d_ms: to_ms(first.start_s),
                notes: Vec::new(),
            });
        }
    }
    for (index, event) in events.iter().enumerate() {
        let duration = match events.get(index + 1) {
            Some(next) => (next.start_s - event.start_s).max(MIN_EVENT_SEC),
            None => (event.end_s - event.start_s).max(MIN_LAST_EVENT_SEC),
        };
        lyre_events.push(LyreEvent {
            t_ms: to_ms(event.start_s),
            d_ms: to_ms(duration),
            notes: event.notes.clone(),
        });
    }

    let title = if title.trim().is_empty() {
        "未命名".to_string()
    } else {
        title.trim().to_string()
    };
    let song = Song {
        schema: SCHEMA_VERSION,
        id: String::new(),
        title,
        source: "midi".to_string(),
        source_file: String::new(),
        origin: "import".to_string(),
        tempo: 60.0,
        stagger_ms: DEFAULT_STAGGER_MS,
        warnings: Vec::new(),
        events: lyre_events,
        fingerprint: String::new(),
        created_ms: 0,
    };
    Ok(song.finalize())
}

/// 按扩展名把源文件转成 `Song`：`.mid` / `.midi` → MIDI，`.txt` → 文本简谱。
pub fn song_from_source_file(path: &Path) -> Result<Song, String> {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名".to_string());

    match ext.as_str() {
        "mid" | "midi" => {
            let (notes, track_title) = parse_midi_file(path)?;
            let title = pick_midi_title(&track_title, &stem);
            let mut song = notes_to_song(&notes, &title, &ConvertOptions::default())?;
            song.source_file = file_name;
            Ok(song.finalize())
        }
        "txt" => {
            let raw = std::fs::read(path).map_err(|err| format!("读取失败：{err}"))?;
            let text = decode_text(&raw);
            let mut song = model::parse_text_song(&text, &stem)?;
            song.source_file = file_name;
            if song.origin.is_empty() {
                song.origin = "import".to_string();
            }
            Ok(song.finalize())
        }
        _ => Err(format!(
            "不支持的文件类型：“{}”（仅支持 .mid / .midi / .txt）",
            path.display()
        )),
    }
}

/// 选择曲名：MIDI 轨道名经常是 `Piano` / `Track 1` 这类乐器名或占位名，
/// 直接拿来当标题会把大量不同曲子并成同一首；这种情况下优先用文件名。
/// 轨道名包含中文或本身就是有意义的标题时才采用。
pub(crate) fn pick_midi_title(track_title: &str, stem: &str) -> String {
    let track = track_title.trim();
    let stem = stem.trim();
    if stem.is_empty() {
        return if track.is_empty() {
            "未命名".to_string()
        } else {
            track.to_string()
        };
    }
    if track.is_empty() {
        return stem.to_string();
    }
    let has_cjk = track.chars().any(|ch| {
        matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
    });
    // 去掉空格与标点后再判断占位名：`钢琴,` / `Piano 1` 都应当回退到文件名。
    let track_key: String = track
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    if has_cjk {
        let generic_cjk = matches!(
            track_key.as_str(),
            "钢琴" | "电子琴" | "钢琴曲" | "主旋律" | "旋律" | "伴奏" | "乐器" | "人声" | "未命名"
        );
        return if generic_cjk {
            stem.to_string()
        } else {
            track.to_string()
        };
    }
    let lower = track_key;
    // `P1` / `V2` / `CH3` 这类编号占位名同样不是曲名。
    let short_code = lower.len() <= 3 && lower.chars().all(|ch| ch.is_ascii_alphanumeric());
    let generic = short_code
        || matches!(
        lower.as_str(),
        "piano"
            | "piano1"
            | "piano 1"
            | "grand piano"
            | "acoustic grand piano"
            | "track"
            | "track 1"
            | "track1"
            | "untitled"
            | "new song"
            | "melody"
            | "lead"
            | "instrument"
            | "instrument 1"
            | "right hand"
            | "left hand"
            | "midi"
            | "未命名"
    ) || lower.starts_with("track ")
        || lower.starts_with("instrument ");
    if generic {
        stem.to_string()
    } else {
        track.to_string()
    }
}

/// 过滤超出指定音高范围的音符。
fn retain_pitch_window(notes: &mut Vec<MidiNote>, min_pitch: Option<u8>, max_pitch: Option<u8>) {    if let Some(min) = min_pitch {
        notes.retain(|note| note.pitch >= min);
    }
    if let Some(max) = max_pitch {
        notes.retain(|note| note.pitch <= max);
    }
}

/// 收口一个和弦组：选音、吸白键、去重、截断。
fn flush_group(
    group: &mut Vec<MidiNote>,
    group_start: f64,
    shift: i32,
    low: i32,
    high: i32,
    opts: &ConvertOptions,
    out: &mut Vec<Group>,
) {
    if group.is_empty() {
        return;
    }
    let mut members: Vec<MidiNote> = if opts.melody_only {
        group
            .iter()
            .max_by_key(|note| note.pitch)
            .copied()
            .into_iter()
            .collect()
    } else {
        group.clone()
    };
    members.sort_by_key(|note| note.pitch);

    let mut notes: Vec<Note> = Vec::with_capacity(members.len());
    for member in &members {
        let note = pitch_to_note(i32::from(member.pitch).saturating_add(shift), low, high);
        if !notes.contains(&note) {
            notes.push(note);
        }
    }
    notes.truncate(opts.max_chord);

    let end_s = group
        .iter()
        .map(|note| note.end_s)
        .fold(f64::NEG_INFINITY, f64::max);
    out.push(Group {
        start_s: group_start,
        end_s: end_s.max(group_start + MIN_GROUP_SPAN_SEC),
        notes,
    });
    group.clear();
}

/// 音高 → `(octave, degree)`。
///
/// 先吸白键，再把整八度折叠到 `[low, high]`，最后按 `< 60 / < 72` 选低音/中音/高音行。
fn pitch_to_note(pitch: i32, low: i32, high: i32) -> Note {
    let pc = pitch.rem_euclid(12);
    let pc = snap_white(pc);
    let mut base = pitch.div_euclid(12) * 12 + pc;
    while base < low {
        base += 12;
    }
    while base > high {
        base -= 12;
    }
    base = base.clamp(low, high);
    let row = if base < 60 {
        0
    } else if base < 72 {
        1
    } else {
        2
    };
    let degree = WHITE_KEYS
        .iter()
        .position(|&key| key == base.rem_euclid(12))
        .unwrap_or(0) as u8
        + 1;
    (row as i8, degree)
}

/// 黑键吸附最近的 pc；与参考实现的 `min` 选择一致 —— 等距时取较小的 pc。
fn snap_white(pc: i32) -> i32 {
    if WHITE_KEYS.contains(&pc) {
        return pc;
    }
    let mut best = WHITE_KEYS[0];
    let mut best_distance = i32::MAX;
    for &candidate in WHITE_KEYS.iter() {
        let distance = (pc - candidate)
            .rem_euclid(12)
            .min((candidate - pc).rem_euclid(12));
        if distance < best_distance {
            best_distance = distance;
            best = candidate;
        }
    }
    best
}

/// Python `round()` 的「四舍六入五成双」，与参考实现保持一致。
fn round_half_even(value: f64) -> f64 {
    let floor = value.floor();
    if (value - floor - 0.5).abs() < 1e-9 {
        if (floor as i64) % 2 == 0 {
            floor
        } else {
            floor + 1.0
        }
    } else {
        value.round()
    }
}

/// 秒 → 毫秒（四舍五入，负数与 NaN 归零）。
fn to_ms(seconds: f64) -> u32 {
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis <= 0.0 {
        0
    } else {
        millis.min(f64::from(u32::MAX)) as u32
    }
}

/// 文本曲谱解码：UTF-16 BOM → UTF-8（含 BOM）→ GB18030。
///
/// 后两种是 Windows 记事本写中文 txt 的常见编码。
fn decode_text(raw: &[u8]) -> String {
    if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE
            .decode_without_bom_handling(rest)
            .0
            .into_owned();
    }
    if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE
            .decode_without_bom_handling(rest)
            .0
            .into_owned();
    }
    let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GB18030.decode(bytes).0.into_owned(),
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn note(start_s: f64, end_s: f64, pitch: u8) -> MidiNote {
        MidiNote {
            start_s,
            end_s,
            pitch,
        }
    }

    fn keys_of(song: &Song, index: usize) -> Vec<String> {
        model::keys_for_notes(&song.events[index].notes, 0).0
    }

    // -----------------------------------------------------------------------
    // 音高映射
    // -----------------------------------------------------------------------

    #[test]
    fn black_keys_snap_to_nearest_white_key() {
        // C#4 → C4（等距时取较小的 pc）
        assert_eq!(pitch_to_note(61, LOW, HIGH), (1, 1));
        // D#4 → D4
        assert_eq!(pitch_to_note(63, LOW, HIGH), (1, 2));
        // F#4 → F4
        assert_eq!(pitch_to_note(66, LOW, HIGH), (1, 4));
        // A#3 → A3
        assert_eq!(pitch_to_note(58, LOW, HIGH), (0, 6));
        // 白键原样保留
        assert_eq!(pitch_to_note(60, LOW, HIGH), (1, 1));
        assert_eq!(pitch_to_note(71, LOW, HIGH), (1, 7));
    }

    #[test]
    fn out_of_range_pitches_fold_into_window() {
        assert_eq!(pitch_to_note(84, LOW, HIGH), (2, 1)); // C6 → C5
        assert_eq!(pitch_to_note(36, LOW, HIGH), (0, 1)); // C2 → C3
        // range_octaves = 1：60..71，全部落在中音行
        assert_eq!(pitch_to_note(48, 60, 71), (1, 1));
        assert_eq!(pitch_to_note(84, 60, 71), (1, 1));
    }

    // -----------------------------------------------------------------------
    // 事件合并
    // -----------------------------------------------------------------------

    #[test]
    fn merges_nearby_notes_into_one_chord() {
        let notes = vec![
            note(0.0, 0.5, 60),
            note(0.01, 0.5, 64),
            note(0.02, 0.5, 67),
            note(0.4, 0.9, 72),
        ];
        let song = notes_to_song(&notes, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.tempo, 60.0);
        assert_eq!(song.source, "midi");
        assert_eq!(song.origin, "import");
        assert_eq!(song.stagger_ms, 4);
        assert_eq!(song.events.len(), 2);
        assert_eq!(song.events[0].t_ms, 0);
        assert_eq!(song.events[0].notes.len(), 3);
        assert_eq!(song.events[0].d_ms, 400);
        assert_eq!(song.events[1].t_ms, 400);
        assert_eq!(song.events[1].d_ms, 500);
        assert_eq!(keys_of(&song, 0).len(), 3);
    }

    #[test]
    fn melody_only_keeps_the_highest_note() {
        let notes = vec![note(0.0, 0.5, 60), note(0.01, 0.5, 67), note(0.02, 0.5, 64)];
        let opts = ConvertOptions {
            melody_only: true,
            ..ConvertOptions::default()
        };
        let song = notes_to_song(&notes, "测试", &opts).expect("convert");
        assert_eq!(song.events.len(), 1);
        assert_eq!(song.events[0].notes.len(), 1);
        // 最高音 67（G4）→ 中音行 sol
        assert_eq!(song.events[0].notes, vec![(1, 5)]);
    }

    #[test]
    fn auto_transpose_targets_center_with_bankers_rounding() {
        // 中位音高 60 → (66-60)/12 = 0.5 → Python round → 0（不是 12）
        let notes = vec![note(0.0, 0.5, 60), note(0.5, 1.0, 60)];
        let song = notes_to_song(&notes, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.events[0].notes, vec![(1, 1)]);

        // 中位音高 54 → 整一个八度：54 + 12 = 66 → F#4 吸到 F4
        let low_notes = vec![note(0.0, 0.5, 54)];
        let song = notes_to_song(&low_notes, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.events[0].notes, vec![(1, 4)]);

        // transpose 叠加在自动移调之上
        let opts = ConvertOptions {
            transpose: 12,
            ..ConvertOptions::default()
        };
        let song = notes_to_song(&notes, "测试", &opts).expect("convert");
        assert_eq!(song.events[0].notes, vec![(2, 1)]);
    }

    #[test]
    fn leading_silence_becomes_a_rest_event() {
        let notes = vec![note(0.5, 1.0, 60)];
        let song = notes_to_song(&notes, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.events.len(), 2);
        assert_eq!(song.events[0].t_ms, 0);
        assert_eq!(song.events[0].d_ms, 500);
        assert!(song.events[0].is_rest());
        assert_eq!(song.events[1].t_ms, 500);

        // 留白 ≤ 50ms 不生成休止，避免碎片事件
        let tight = vec![note(0.04, 1.0, 60)];
        let song = notes_to_song(&tight, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.events.len(), 1);
        assert_eq!(song.events[0].t_ms, 40);
    }

    #[test]
    fn empty_input_is_an_error() {
        let err = notes_to_song(&[], "测试", &ConvertOptions::default()).expect_err("空输入应报错");
        assert!(err.contains("没有可用的音符"), "unexpected: {err}");

        let filtered = vec![note(0.0, 0.5, 30)];
        let opts = ConvertOptions {
            min_pitch: Some(60),
            ..ConvertOptions::default()
        };
        assert!(notes_to_song(&filtered, "测试", &opts).is_err());
    }

    #[test]
    fn max_chord_truncates_and_dedupes() {
        // 60/64/67 都在 30ms 内，但 max_chord = 2 → 只保留最低的两个
        let notes = vec![note(0.0, 1.0, 60), note(0.01, 1.0, 64), note(0.02, 1.0, 67)];
        let opts = ConvertOptions {
            max_chord: 2,
            ..ConvertOptions::default()
        };
        let song = notes_to_song(&notes, "测试", &opts).expect("convert");
        assert_eq!(song.events[0].notes.len(), 2);

        // 不同音高吸到同一个白键时去重
        let same = vec![note(0.0, 1.0, 61), note(0.0, 1.0, 60)];
        let song = notes_to_song(&same, "测试", &ConvertOptions::default()).expect("convert");
        assert_eq!(song.events[0].notes, vec![(1, 1)]);
    }

    // -----------------------------------------------------------------------
    // 文件分派
    // -----------------------------------------------------------------------

    #[test]
    fn converts_a_midi_file_from_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = crate::lyre::midi::write_test_midi(dir.path());
        let song = song_from_source_file(&path).expect("convert");
        assert_eq!(song.source, "midi");
        assert_eq!(song.origin, "import");
        assert_eq!(song.tempo, 60.0);
        assert!(song.source_file.ends_with(".mid"));
        assert!(!song.events.is_empty());
        assert!(
            song.events.iter().all(|event| event.d_ms >= 30),
            "事件时值不应小于 30ms"
        );
        assert!(
            song.events
                .windows(2)
                .all(|pair| pair[0].t_ms <= pair[1].t_ms),
            "事件时间必须单调"
        );
        assert!(song.note_count() > 0);
        assert!(!song.id.is_empty() && !song.fingerprint.is_empty());
    }

    #[test]
    fn dispatches_txt_and_rejects_unknown_extensions() {
        let dir = std::env::temp_dir();
        let tag = std::process::id();
        let txt = dir.join(format!("lyre-convert-{tag}.txt"));
        std::fs::write(&txt, "1 2 3 4").expect("write txt");
        let song = song_from_source_file(&txt).expect("txt");
        assert_eq!(song.source, "text");
        assert_eq!(song.note_count(), 4);
        assert_eq!(song.source_file, txt.file_name().unwrap().to_string_lossy());
        let _ = std::fs::remove_file(&txt);

        let unsupported = dir.join(format!("lyre-convert-{tag}.xml"));
        let err = song_from_source_file(&unsupported).expect_err("不支持的扩展名应报错");
        assert!(err.contains("不支持"), "unexpected: {err}");
    }

    #[test]
    fn text_files_with_bom_or_gbk_are_decoded() {
        let dir = std::env::temp_dir();
        let tag = std::process::id();

        let utf16 = dir.join(format!("lyre-convert-{tag}-u16.txt"));
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "1 2 3".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(&utf16, &bytes).expect("write utf16 txt");
        let song = song_from_source_file(&utf16).expect("utf16 txt");
        assert_eq!(song.note_count(), 3);
        let _ = std::fs::remove_file(&utf16);

        let gbk = dir.join(format!("lyre-convert-{tag}-gbk.txt"));
        let (encoded, _, had_errors) = encoding_rs::GB18030.encode("@title 中文\n1 2");
        assert!(!had_errors);
        std::fs::write(&gbk, encoded.as_ref()).expect("write gbk txt");
        let song = song_from_source_file(&gbk).expect("gbk txt");
        assert_eq!(song.title, "中文");
        assert_eq!(song.note_count(), 2);
        let _ = std::fs::remove_file(&gbk);
    }
}
