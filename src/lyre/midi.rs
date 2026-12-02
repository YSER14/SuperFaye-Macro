//! 原神弹琴：标准 MIDI 文件（SMF format 0/1）解析。
//!
//! 行为与参考实现 `midi_song.py` 对齐：
//!
//! - 只支持 format 0 / 1；SMPTE 时间格式与 format 2 返回明确错误。
//! - 支持 running status、VLQ、meta 0x51 tempo（可多次变速）、meta 0x2F 结束、
//!   meta 0x03 轨名；多轨合并。
//! - 同一 `(channel, pitch)` 重触发时先关闭前一个音；轨道结束仍未关闭的音用最后 tick 关闭。
//! - velocity 0 视为 note off。
//! - 跳过 0 基通道 9（MIDI 通道 10，打击乐）。
//! - 轨名依次按 UTF-8 → GB18030 → latin-1 解码，取首个非空轨名。
//!
//! 输出是绝对时间（秒）的音符列表，结尾按 `(start_s, pitch)` 排序。

use std::collections::HashMap;
use std::path::Path;

use encoding_rs::GB18030;

/// 默认速度：120 BPM（每四分音符 500_000 微秒）。
const DEFAULT_USPQ: u32 = 500_000;
/// 0 基通道 9 = MIDI 通道 10 = 打击乐，游戏中不可演奏。
const DRUM_CHANNEL: u8 = 9;
/// 变长数值最多 4 字节（SMF 规定）。
const MAX_VLQ_LEN: usize = 4;

/// 解析后的 MIDI 音符（时间单位：秒）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MidiNote {
    pub start_s: f64,
    pub end_s: f64,
    pub pitch: u8,
}

/// 以 tick 为单位、带通道信息的原始音符；转换阶段才丢弃打击乐。
#[derive(Debug, Clone, Copy)]
struct RawNote {
    start_tick: u32,
    end_tick: u32,
    pitch: u8,
    velocity: u8,
    channel: u8,
}

#[derive(Debug, Clone, Copy)]
struct TempoEvent {
    tick: u32,
    uspq: u32,
}

/// 读取并解析一个 MIDI 文件。
pub fn parse_midi_file(path: &Path) -> Result<(Vec<MidiNote>, String), String> {
    let data = std::fs::read(path)
        .map_err(|err| format!("读取 MIDI 文件失败（{}）：{err}", path.display()))?;
    parse_midi_bytes(&data)
}

/// 解析内存中的 MIDI 字节。返回 `(音符列表, 轨名/标题)`。
pub fn parse_midi_bytes(data: &[u8]) -> Result<(Vec<MidiNote>, String), String> {
    if data.len() < 14 || !data.starts_with(b"MThd") {
        return Err("不是标准 MIDI 文件（缺少 MThd 头）".to_string());
    }
    let header_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    if header_len < 6 {
        return Err("MIDI 头长度异常（应 ≥ 6 字节）".to_string());
    }
    let format = u16::from_be_bytes([data[8], data[9]]);
    let track_count = u16::from_be_bytes([data[10], data[11]]) as usize;
    let division = u16::from_be_bytes([data[12], data[13]]);

    if division & 0x8000 != 0 {
        return Err("不支持 SMPTE 时间格式的 MIDI（division 高位为 1）".to_string());
    }
    if division == 0 {
        return Err("MIDI 时间分辨率（division）不能为 0".to_string());
    }
    if format == 2 {
        return Err("不支持 MIDI format 2（只支持 format 0/1）".to_string());
    }
    if format != 0 && format != 1 {
        return Err(format!("不支持 MIDI format {format}（只支持 format 0/1）"));
    }

    let mut pos = 8 + header_len;
    if pos > data.len() {
        return Err("MIDI 头长度超出文件大小".to_string());
    }

    let mut tempos: Vec<TempoEvent> = Vec::new();
    let mut raw_notes: Vec<RawNote> = Vec::new();
    let mut title = String::new();
    let mut parsed_tracks = 0usize;

    for _ in 0..track_count {
        if pos + 8 > data.len() {
            break;
        }
        let chunk_id = &data[pos..pos + 4];
        let chunk_len =
            u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
                as usize;
        pos += 8;
        // 尾部被截断的轨道按可用长度解析，避免整个文件失败。
        let end = pos.saturating_add(chunk_len).min(data.len());
        let payload = &data[pos..end];
        pos = end;
        if chunk_id != b"MTrk" {
            continue;
        }
        parsed_tracks += 1;
        let (mut notes, name) = parse_track(payload, &mut tempos)?;
        raw_notes.append(&mut notes);
        if title.is_empty() && !name.is_empty() {
            title = name;
        }
    }

    if parsed_tracks == 0 {
        return Err("MIDI 里没有任何 MTrk 轨道".to_string());
    }
    if raw_notes.is_empty() {
        return Err("MIDI 里没有音符".to_string());
    }

    if tempos.is_empty() {
        tempos.push(TempoEvent {
            tick: 0,
            uspq: DEFAULT_USPQ,
        });
    }
    // 稳定排序：同一 tick 上的多个 tempo 保留文件中的先后顺序（后者覆盖前者）。
    tempos.sort_by_key(|tempo| tempo.tick);
    if tempos[0].tick != 0 {
        tempos.insert(
            0,
            TempoEvent {
                tick: 0,
                uspq: DEFAULT_USPQ,
            },
        );
    }

    // 预先算出每个 tempo 段的起始秒数，之后按 tick 二分查表。
    let mut seg_tick: Vec<u32> = Vec::with_capacity(tempos.len());
    let mut seg_sec: Vec<f64> = Vec::with_capacity(tempos.len());
    let mut seg_uspq: Vec<u32> = Vec::with_capacity(tempos.len());
    let mut sec = 0.0f64;
    let mut cursor_tick = 0u32;
    let mut cursor_uspq = DEFAULT_USPQ;
    for tempo in &tempos {
        sec += f64::from(tempo.tick.saturating_sub(cursor_tick)) * f64::from(cursor_uspq)
            / 1_000_000.0
            / f64::from(division);
        seg_tick.push(tempo.tick);
        seg_sec.push(sec);
        seg_uspq.push(tempo.uspq);
        cursor_tick = tempo.tick;
        cursor_uspq = tempo.uspq;
    }

    let tick_to_sec = |tick: u32| -> f64 {
        let index = seg_tick
            .partition_point(|&start| start <= tick)
            .saturating_sub(1);
        seg_sec[index]
            + f64::from(tick - seg_tick[index]) * f64::from(seg_uspq[index])
                / 1_000_000.0
                / f64::from(division)
    };

    let min_ticks = u32::from(division / 8).max(1);
    let mut notes: Vec<MidiNote> = Vec::with_capacity(raw_notes.len());
    for raw in raw_notes {
        if raw.channel == DRUM_CHANNEL || raw.velocity == 0 {
            continue;
        }
        let mut end_tick = raw.end_tick;
        if end_tick <= raw.start_tick {
            end_tick = raw.start_tick.saturating_add(min_ticks);
        }
        notes.push(MidiNote {
            start_s: tick_to_sec(raw.start_tick),
            end_s: tick_to_sec(end_tick),
            pitch: raw.pitch,
        });
    }
    if notes.is_empty() {
        return Err("MIDI 里没有可用的旋律音符（可能只有打击乐）".to_string());
    }
    notes.sort_by(|a, b| {
        a.start_s
            .total_cmp(&b.start_s)
            .then_with(|| a.end_s.total_cmp(&b.end_s))
            .then_with(|| a.pitch.cmp(&b.pitch))
    });

    Ok((notes, title))
}

/// 解析单条 MTrk 轨道：返回以 tick 计的音符与该轨的轨名。
///
/// `tempos` 是跨轨共享的 tempo 列表，文件里所有轨道的 tempo 事件都会被收集。
fn parse_track(
    data: &[u8],
    tempos: &mut Vec<TempoEvent>,
) -> Result<(Vec<RawNote>, String), String> {
    let mut pos = 0usize;
    let mut tick = 0u32;
    let mut running: Option<u8> = None;
    let mut active: HashMap<(u8, u8), (u32, u8)> = HashMap::new();
    let mut notes: Vec<RawNote> = Vec::new();
    let mut name = String::new();

    while pos < data.len() {
        let (delta, next) = read_vlq(data, pos)?;
        pos = next;
        tick = tick.saturating_add(delta);
        if pos >= data.len() {
            break;
        }
        let byte = data[pos];

        if byte == 0xFF {
            pos += 1;
            if pos >= data.len() {
                break;
            }
            let meta_type = data[pos];
            pos += 1;
            let (len, next) = read_vlq(data, pos)?;
            let len = len as usize;
            pos = next;
            if pos + len > data.len() {
                break;
            }
            let payload = &data[pos..pos + len];
            pos += len;
            match meta_type {
                0x51 if len == 3 => {
                    let uspq = (u32::from(payload[0]) << 16)
                        | (u32::from(payload[1]) << 8)
                        | u32::from(payload[2]);
                    if uspq > 0 {
                        tempos.push(TempoEvent { tick, uspq });
                    }
                }
                0x03 if name.is_empty() && !payload.is_empty() => {
                    name = decode_track_name(payload);
                }
                0x2F => break,
                _ => {}
            }
            // 系统 / 元事件之后必须重新给出状态字节。
            running = None;
            continue;
        }

        if byte == 0xF0 || byte == 0xF7 {
            pos += 1;
            let (len, next) = read_vlq(data, pos)?;
            let len = len as usize;
            pos = next;
            if pos + len > data.len() {
                break;
            }
            pos += len;
            running = None;
            continue;
        }

        if byte & 0x80 != 0 {
            running = Some(byte);
            pos += 1;
        } else if running.is_none() {
            return Err(format!(
                "MIDI running status 缺少上一个状态字节（偏移 {pos}）"
            ));
        }

        let Some(status) = running else {
            return Err("MIDI 通道事件缺少状态字节".to_string());
        };
        let kind = status & 0xF0;
        let channel = status & 0x0F;
        // 0xC0 program change / 0xD0 channel pressure 只有 1 个数据字节。
        let data_len = if kind == 0xC0 || kind == 0xD0 { 1 } else { 2 };
        if pos + data_len > data.len() {
            break;
        }
        let d1 = data[pos];
        let d2 = if data_len == 2 { data[pos + 1] } else { 0 };
        pos += data_len;
        if d1 > 0x7F {
            continue;
        }

        let key = (channel, d1);
        if kind == 0x90 && d2 > 0 {
            // 同 channel + pitch 重触发：先关闭上一个音。
            if let Some((start, velocity)) = active.remove(&key) {
                notes.push(RawNote {
                    start_tick: start,
                    end_tick: tick,
                    pitch: d1,
                    velocity,
                    channel,
                });
            }
            active.insert(key, (tick, d2));
        } else if kind == 0x80 || (kind == 0x90 && d2 == 0) {
            if let Some((start, velocity)) = active.remove(&key) {
                notes.push(RawNote {
                    start_tick: start,
                    end_tick: tick,
                    pitch: d1,
                    velocity,
                    channel,
                });
            }
        }
    }

    // 轨道结束仍未关闭的音：用最后 tick 关闭。
    for ((channel, pitch), (start, velocity)) in active {
        notes.push(RawNote {
            start_tick: start,
            end_tick: tick,
            pitch,
            velocity,
            channel,
        });
    }

    Ok((notes, name))
}

/// 读取 SMF 变长数值，返回 `(值, 下一个偏移)`。
fn read_vlq(data: &[u8], start: usize) -> Result<(u32, usize), String> {
    let mut value = 0u32;
    let mut pos = start;
    for _ in 0..MAX_VLQ_LEN {
        let Some(&byte) = data.get(pos) else {
            return Err("MIDI 文件在变长数值处截断".to_string());
        };
        pos += 1;
        value = (value << 7) | u32::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Ok((value, pos));
        }
    }
    Err("MIDI 变长数值超过 4 字节".to_string())
}

/// 轨名解码：UTF-8 → GB18030 → latin-1（与参考实现一致）。
fn decode_track_name(payload: &[u8]) -> String {
    let bytes = payload.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(payload);
    if let Ok(text) = std::str::from_utf8(bytes) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let (decoded, _, had_errors) = GB18030.decode(bytes);
    if !had_errors {
        let trimmed = decoded.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    // latin-1 永远不会失败：逐字节映射到同码位。
    bytes
        .iter()
        .map(|&byte| char::from(byte))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
pub(super) fn write_test_midi(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("example.mid");
    // Format 0, 96 ticks per quarter note, two consecutive quarter notes.
    std::fs::write(
        &path,
        b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60\
          MTrk\x00\x00\x00\x14\
          \x00\x90\x3c\x40\x60\x80\x3c\x00\x00\x90\x3e\x40\x60\x80\x3e\x00\
          \x00\xff\x2f\x00",
    )
    .expect("write MIDI fixture");
    path
}

#[cfg(test)]
mod tests {

    use super::*;

    // -----------------------------------------------------------------------
    // 合成 SMF 构造工具
    // -----------------------------------------------------------------------

    fn vlq(mut value: u32) -> Vec<u8> {
        let mut out = vec![(value & 0x7F) as u8];
        value >>= 7;
        while value > 0 {
            out.insert(0, ((value & 0x7F) as u8) | 0x80);
            value >>= 7;
        }
        out
    }

    fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(id);
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn smf(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
        let mut header = Vec::new();
        header.extend_from_slice(&format.to_be_bytes());
        header.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        header.extend_from_slice(&division.to_be_bytes());
        let mut out = chunk(b"MThd", &header);
        for track in tracks {
            out.extend_from_slice(&chunk(b"MTrk", track));
        }
        out
    }

    fn push(track: &mut Vec<u8>, delta: u32, bytes: &[u8]) {
        track.extend(vlq(delta));
        track.extend_from_slice(bytes);
    }

    fn push_meta(track: &mut Vec<u8>, delta: u32, meta_type: u8, payload: &[u8]) {
        track.extend(vlq(delta));
        track.push(0xFF);
        track.push(meta_type);
        track.extend(vlq(payload.len() as u32));
        track.extend_from_slice(payload);
    }

    #[test]
    fn running_status_and_retrigger_are_handled() {
        let mut track = Vec::new();
        push(&mut track, 0, &[0x90, 0x3C, 0x40]); // C4 on
        push(&mut track, 48, &[0x3C, 0x50]); // running status：C4 重触发
        push(&mut track, 0, &[0x3E, 0x40]); // running status：D4 on
        push(&mut track, 48, &[0x3C, 0x00]); // C4 off（velocity 0）
        push(&mut track, 0, &[0x3E, 0x00]); // D4 off
        push_meta(&mut track, 96, 0x2F, &[]);
        let (notes, title) = parse_midi_bytes(&smf(0, 96, &[track])).expect("parse");
        assert!(title.is_empty());
        assert_eq!(notes.len(), 3);
        // division = 96、120 BPM：96 tick = 0.5 秒
        assert!((notes[0].start_s - 0.0).abs() < 1e-9);
        assert!((notes[0].end_s - 0.25).abs() < 1e-9);
        assert_eq!(notes[0].pitch, 60);
        assert!((notes[1].start_s - 0.25).abs() < 1e-9);
        assert!((notes[1].end_s - 0.5).abs() < 1e-9);
        assert_eq!(notes[1].pitch, 60);
        assert!((notes[2].start_s - 0.25).abs() < 1e-9);
        assert!((notes[2].end_s - 0.5).abs() < 1e-9);
        assert_eq!(notes[2].pitch, 62);
    }

    #[test]
    fn tempo_changes_are_applied_per_segment() {
        let mut track = Vec::new();
        push_meta(&mut track, 0, 0x51, &[0x0F, 0x42, 0x40]); // 1_000_000 μs/拍 = 60 BPM
        push(&mut track, 0, &[0x90, 0x3C, 0x40]);
        push(&mut track, 96, &[0x3C, 0x00]); // tick 96 → 1.0 秒
        push_meta(&mut track, 0, 0x51, &[0x07, 0xA1, 0x20]); // 500_000 μs/拍 = 120 BPM
        push(&mut track, 0, &[0x90, 0x3E, 0x40]);
        push(&mut track, 96, &[0x3E, 0x00]); // tick 192 → 1.0 + 0.5 秒
        push_meta(&mut track, 0, 0x2F, &[]);
        let (notes, _) = parse_midi_bytes(&smf(1, 96, &[track])).expect("parse");
        assert_eq!(notes.len(), 2);
        assert!((notes[0].start_s - 0.0).abs() < 1e-9);
        assert!((notes[0].end_s - 1.0).abs() < 1e-9);
        assert!((notes[1].start_s - 1.0).abs() < 1e-9);
        assert!((notes[1].end_s - 1.5).abs() < 1e-9);
    }

    #[test]
    fn drum_channel_and_velocity_zero_are_skipped() {
        let mut track = Vec::new();
        push(&mut track, 0, &[0x99, 0x26, 0x64]); // 通道 10（0 基 9）打击乐
        push(&mut track, 0, &[0x90, 0x3C, 0x40]);
        push(&mut track, 96, &[0x99, 0x26, 0x00]);
        push(&mut track, 0, &[0x90, 0x3C, 0x00]);
        push_meta(&mut track, 0, 0x2F, &[]);
        let (notes, _) = parse_midi_bytes(&smf(0, 96, &[track])).expect("parse");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].pitch, 60);

        // 只有打击乐 → 明确报错
        let mut drums = Vec::new();
        push(&mut drums, 0, &[0x99, 0x26, 0x64]);
        push(&mut drums, 96, &[0x99, 0x26, 0x00]);
        push_meta(&mut drums, 0, 0x2F, &[]);
        let err = parse_midi_bytes(&smf(0, 96, &[drums])).expect_err("只有打击乐应报错");
        assert!(err.contains("没有可用的旋律音符"), "unexpected: {err}");
    }

    #[test]
    fn open_notes_are_closed_at_last_tick() {
        let mut track = Vec::new();
        push(&mut track, 0, &[0x90, 0x3C, 0x40]);
        push(&mut track, 192, &[0xB0, 0x07, 0x64]); // 只推进时间，不关音
        push_meta(&mut track, 0, 0x2F, &[]);
        let (notes, _) = parse_midi_bytes(&smf(0, 96, &[track])).expect("parse");
        assert_eq!(notes.len(), 1);
        assert!((notes[0].end_s - 1.0).abs() < 1e-9);
    }

    #[test]
    fn track_names_are_decoded_in_order() {
        // UTF-8 轨名（字节同时是合法 GB18030，必须优先按 UTF-8 解）
        let mut utf8_track = Vec::new();
        push_meta(&mut utf8_track, 0, 0x03, "七子之歌".as_bytes());
        push(&mut utf8_track, 0, &[0x90, 0x3C, 0x40]);
        push(&mut utf8_track, 96, &[0x90, 0x3C, 0x00]);
        push_meta(&mut utf8_track, 0, 0x2F, &[]);
        let (_, title) = parse_midi_bytes(&smf(1, 96, &[utf8_track])).expect("parse");
        assert_eq!(title, "七子之歌");

        // GB18030 轨名
        let (gbk_bytes, _, had_errors) = GB18030.encode("原神主题曲");
        assert!(!had_errors);
        let mut gbk_track = Vec::new();
        push_meta(&mut gbk_track, 0, 0x03, gbk_bytes.as_ref());
        push(&mut gbk_track, 0, &[0x90, 0x3C, 0x40]);
        push(&mut gbk_track, 96, &[0x90, 0x3C, 0x00]);
        push_meta(&mut gbk_track, 0, 0x2F, &[]);
        let (_, title) = parse_midi_bytes(&smf(1, 96, &[gbk_track])).expect("parse");
        assert_eq!(title, "原神主题曲");

        // 多轨：取首个非空轨名
        let mut unnamed = Vec::new();
        push_meta(&mut unnamed, 0, 0x03, &[]);
        push(&mut unnamed, 0, &[0x90, 0x3C, 0x40]);
        push(&mut unnamed, 96, &[0x90, 0x3C, 0x00]);
        let mut named = Vec::new();
        push_meta(&mut named, 0, 0x03, "第二轨".as_bytes());
        push(&mut named, 0, &[0x90, 0x3E, 0x40]);
        push(&mut named, 96, &[0x90, 0x3E, 0x00]);
        let (_, title) = parse_midi_bytes(&smf(1, 96, &[unnamed, named])).expect("parse");
        assert_eq!(title, "第二轨");
    }

    #[test]
    fn format_and_timing_errors_are_explicit() {
        let track = vec![0x00, 0xFF, 0x2F, 0x00];

        let err = parse_midi_bytes(&smf(0, 0xE7_28, &[track.clone()])).expect_err("SMPTE 应报错");
        assert!(err.contains("SMPTE"), "unexpected: {err}");

        let err = parse_midi_bytes(&smf(2, 96, &[track.clone()])).expect_err("format 2 应报错");
        assert!(err.contains("format 2"), "unexpected: {err}");

        let err = parse_midi_bytes(b"RIFF????").expect_err("非 MIDI 应报错");
        assert!(err.contains("MThd"), "unexpected: {err}");

        // 变长数值被截断
        let mut truncated = vec![0x00, 0x90, 0x3C, 0x40];
        truncated.extend_from_slice(&[0x81, 0x80]); // 未结束的 VLQ
        let err = parse_midi_bytes(&smf(0, 96, &[truncated])).expect_err("截断 VLQ 应报错");
        assert!(err.contains("变长数值"), "unexpected: {err}");
    }
}
