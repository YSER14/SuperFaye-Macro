//! 曲库管理：扫描、导入、内容级去重与内置曲库构建。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lyre::convert;
use crate::lyre::model::{
    Song, SongMeta, is_richer, load_song, normalize_title, save_song, song_path,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkippedFile {
    pub file: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportOutcome {
    pub imported: Vec<SongMeta>,
    pub skipped: Vec<SkippedFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeGroup {
    pub keep: SongMeta,
    pub duplicates: Vec<SongMeta>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupeReport {
    pub groups: Vec<DedupeGroup>,
    pub scanned: usize,
    pub removable: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildReport {
    pub total: usize,
    pub kept: Vec<SongMeta>,
    pub skipped: Vec<SkippedFile>,
    pub errors: Vec<SkippedFile>,
    pub output_dir: String,
}

pub fn supported_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("mid") | Some("midi") | Some("txt")
    )
}

fn display_path(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// 列出曲库目录下的曲谱文件（按文件名排序，保证确定性）。
pub fn song_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    files
}

pub fn load_all(dir: &Path) -> Vec<Song> {
    let mut songs: Vec<Song> = song_files(dir)
        .into_iter()
        .filter_map(|path| load_song(&path).ok())
        .collect();
    songs.sort_by(|a, b| a.id.cmp(&b.id));
    songs
}

pub fn scan_metas(dir: &Path) -> Vec<SongMeta> {
    let mut metas: Vec<SongMeta> = load_all(dir).iter().map(Song::meta).collect();
    metas.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    metas
}

pub fn find_song(dir: &Path, id: &str) -> Option<Song> {
    let id = sanitize_id(id)?;
    let path = song_path(dir, &id);
    if !path.is_file() {
        return None;
    }
    load_song(&path).ok()
}

pub fn sanitize_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return None;
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn same_content(candidate: &Song, existing: &Song) -> bool {
    !candidate.fingerprint.is_empty() && candidate.fingerprint == existing.fingerprint
}

/// 导入单个文件：解析 → 判重 → 落盘。返回导入结果或跳过原因。
pub fn import_path(dir: &Path, path: &Path, existing: &[Song]) -> Result<ImportOutcome, String> {
    if !path.is_file() {
        return Err(format!("文件不存在：{}", path.to_string_lossy()));
    }
    if !supported_extension(path) {
        return Err(format!(
            "不支持的文件类型：{}（支持 .mid / .midi / .txt）",
            display_path(path)
        ));
    }
    let size = std::fs::metadata(path)
        .map(|meta| meta.len())
        .unwrap_or(0);
    if size == 0 {
        return Err(format!("文件为空：{}", display_path(path)));
    }
    if size > 16 * 1024 * 1024 {
        return Err(format!("文件过大（>16MB）：{}", display_path(path)));
    }

    let mut song = convert::song_from_source_file(path)?;
    song.origin = "import".to_string();
    song.source_file = display_path(path);
    if song.title.trim().is_empty() {
        song.title = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("未命名")
            .to_string();
    }
    import_song_value(dir, song, existing)
}

/// 导入一份已经解析好的曲谱（供粘贴文本与文件导入共用判重逻辑）。
pub fn import_song_value(
    dir: &Path,
    song: Song,
    existing: &[Song],
    ) -> Result<ImportOutcome, String> {
    let song = song.finalize();
    let file_label = if song.source_file.is_empty() {
        song.title.clone()
    } else {
        song.source_file.clone()
    };

    for old in existing {
        if same_content(&song, old) {
            return Ok(ImportOutcome {
                imported: Vec::new(),
                skipped: vec![SkippedFile {
                    file: file_label,
                    reason: format!(
                        "内容与《{}》重复（指纹 {}），已跳过",
                        old.title,
                        &old.fingerprint[..8.min(old.fingerprint.len())]
                    ),
                }],
            });
        }
    }

    let title_key = normalize_title(&song.title);
    if !title_key.is_empty() {
        if let Some(old) = existing
            .iter()
            .find(|old| normalize_title(&old.title) == title_key)
        {
            if !is_richer(&song, old) {
                return Ok(ImportOutcome {
                    imported: Vec::new(),
                    skipped: vec![SkippedFile {
                        file: file_label,
                        reason: format!(
                            "同名曲目《{}》已存在且更完整（{} 音符 / {:.0}s）；如需替换请先删除旧曲目",
                            old.title,
                            old.note_count(),
                            old.duration_secs_at(old.tempo)
                        ),
                    }],
                });
            }
            // 新版本更完整：替换旧文件，保持曲库干净。
            let _ = std::fs::remove_file(song_path(dir, &old.id));
        }
    }

    save_song(dir, &song)?;
    Ok(ImportOutcome {
        imported: vec![song.meta()],
        skipped: Vec::new(),
    })
}

/// 逻辑去重：相同指纹 / 归一化同名，保留更完整的一份。
pub fn dedupe_plans(songs: &[Song]) -> Vec<(Song, Vec<Song>, String)> {
    let mut consumed: HashMap<String, bool> = HashMap::new();
    let mut plans: Vec<(Song, Vec<Song>, String)> = Vec::new();

    let mut by_fingerprint: HashMap<&str, Vec<&Song>> = HashMap::new();
    for song in songs {
        if !song.fingerprint.is_empty() {
            by_fingerprint
                .entry(song.fingerprint.as_str())
                .or_default()
                .push(song);
        }
    }
    let mut fingerprints: Vec<&str> = by_fingerprint.keys().copied().collect();
    fingerprints.sort_unstable();
    for fingerprint in fingerprints {
        let group = &by_fingerprint[fingerprint];
        if group.len() < 2 {
            continue;
        }
        let mut ordered: Vec<&Song> = group.clone();
        ordered.sort_by(|a, b| a.id.cmp(&b.id));
        let keep = ordered
            .iter()
            .copied()
            .reduce(|best, item| if is_richer(item, best) { item } else { best })
            .unwrap();
        let drops: Vec<Song> = ordered
            .into_iter()
            .filter(|song| song.id != keep.id)
            .cloned()
            .collect();
        for song in &drops {
            consumed.insert(song.id.clone(), true);
        }
        if !drops.is_empty() {
            plans.push((keep.clone(), drops, "相同内容指纹".to_string()));
        }
    }

    let mut by_title: HashMap<String, Vec<&Song>> = HashMap::new();
    for song in songs {
        if consumed.contains_key(&song.id) {
            continue;
        }
        let key = normalize_title(&song.title);
        if key.is_empty() {
            continue;
        }
        by_title.entry(key).or_default().push(song);
    }
    let mut titles: Vec<&str> = by_title.keys().map(String::as_str).collect();
    titles.sort_unstable();
    for key in titles {
        let group = &by_title[key];
        if group.len() < 2 {
            continue;
        }
        let mut ordered: Vec<&Song> = group.clone();
        ordered.sort_by(|a, b| a.id.cmp(&b.id));
        let keep = ordered
            .iter()
            .copied()
            .reduce(|best, item| if is_richer(item, best) { item } else { best })
            .unwrap();
        let drops: Vec<Song> = ordered
            .into_iter()
            .filter(|song| song.id != keep.id)
            .cloned()
            .collect();
        if !drops.is_empty() {
            plans.push((keep.clone(), drops, "同名曲目（归一化标题）".to_string()));
        }
    }

    plans
}

pub fn dedupe_report(dir: &Path) -> Result<DedupeReport, String> {
    let songs = load_all(dir);
    let plans = dedupe_plans(&songs);
    let groups: Vec<DedupeGroup> = plans
        .iter()
        .map(|(keep, drops, reason)| DedupeGroup {
            keep: keep.meta(),
            duplicates: drops.iter().map(Song::meta).collect(),
            reason: reason.clone(),
        })
        .collect();
    Ok(DedupeReport {
        scanned: songs.len(),
        removable: groups.iter().map(|g| g.duplicates.len()).sum(),
        groups,
    })
}

/// 执行去重，删除重复文件，返回 (保留列表, 删除列表)。
pub fn dedupe_apply(dir: &Path) -> Result<(Vec<SongMeta>, Vec<SongMeta>), String> {
    let songs = load_all(dir);
    let plans = dedupe_plans(&songs);
    let mut kept: Vec<SongMeta> = Vec::new();
    let mut removed: Vec<SongMeta> = Vec::new();
    for (keep, drops, _) in plans {
        for song in drops {
            let path = song_path(dir, &song.id);
            if path.is_file() {
                std::fs::remove_file(&path).map_err(|err| {
                    format!("删除重复曲目失败（{}）：{err}", display_path(&path))
                })?;
            }
            removed.push(song.meta());
        }
        kept.push(keep.meta());
    }
    Ok((kept, removed))
}

fn collect_source_files(root: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(root)
        .map_err(|err| format!("读取目录失败（{}）：{err}", root.to_string_lossy()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('_') || name.starts_with('.') {
                continue;
            }
            collect_source_files(&path, out)?;
        } else if supported_extension(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// 从源目录构建曲库：解析全部文件 → 去重 → 写入目标目录。
pub fn build_library(src: &Path, dst: &Path) -> Result<BuildReport, String> {
    let mut files = Vec::new();
    collect_source_files(src, &mut files)?;
    files.sort();

    let mut errors: Vec<SkippedFile> = Vec::new();
    let mut songs: Vec<Song> = Vec::new();
    for path in &files {
        match convert::song_from_source_file(path) {
            Ok(mut song) => {
                song.origin = "builtin".to_string();
                song.source_file = display_path(path);
                if song.source.is_empty() {
                    song.source = if supported_midi(path) {
                        "midi".to_string()
                    } else {
                        "text".to_string()
                    };
                }
                songs.push(song.finalize());
            }
            Err(err) => errors.push(SkippedFile {
                file: display_path(path),
                reason: err,
            }),
        }
    }

    let plans = dedupe_plans(&songs);
    let mut skipped: Vec<SkippedFile> = Vec::new();
    let mut drop_ids: HashMap<String, bool> = HashMap::new();
    for (keep, drops, reason) in &plans {
        for song in drops {
            drop_ids.insert(song.id.clone(), true);
            skipped.push(SkippedFile {
                file: song.source_file.clone(),
                reason: format!("{reason}：保留《{}》", keep.title),
            });
        }
    }

    std::fs::create_dir_all(dst).map_err(|err| format!("创建曲库目录失败：{err}"))?;
    for path in song_files(dst) {
        let _ = std::fs::remove_file(path);
    }

    let mut kept_metas: Vec<SongMeta> = Vec::new();
    for song in &songs {
        if drop_ids.contains_key(&song.id) {
            continue;
        }
        save_song(dst, song)?;
        kept_metas.push(song.meta());
    }
    kept_metas.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));

    Ok(BuildReport {
        total: files.len(),
        kept: kept_metas,
        skipped,
        errors,
        output_dir: dst.to_string_lossy().to_string(),
    })
}

fn supported_midi(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("mid") | Some("midi")
    )
}

/// 供 UI 使用：曲库统计。
pub fn library_stats(dir: &Path) -> (usize, u32) {
    let songs = load_all(dir);
    let notes = songs.iter().map(Song::note_count).sum();
    (songs.len(), notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyre::model::{SCHEMA_VERSION, LyreEvent};

    fn sample(id: &str, title: &str, notes: &[(u32, Vec<(i8, u8)>)]) -> Song {
        let events = notes
            .iter()
            .map(|(t, n)| LyreEvent {
                t_ms: *t,
                d_ms: 250,
                notes: n.clone(),
            })
            .collect();
        Song {
            schema: SCHEMA_VERSION,
            id: id.to_string(),
            title: title.to_string(),
            source: "text".to_string(),
            source_file: id.to_string(),
            origin: "import".to_string(),
            tempo: 100.0,
            stagger_ms: 4,
            warnings: Vec::new(),
            events,
            fingerprint: String::new(),
            created_ms: 1,
        }
        .finalize()
    }

    #[test]
    fn fingerprint_dedupe_keeps_richest() {
        let a = sample("a", "小星星", &[(0, vec![(1, 1)]), (500, vec![(1, 5)])]);
        let b = sample(
            "b",
            "小星星（完整版）",
            &[(0, vec![(1, 1)]), (500, vec![(1, 5)]), (1000, vec![(1, 6)])],
        );
        let plans = dedupe_plans(&[a, b]);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].0.id, "b");
        assert_eq!(plans[0].1.len(), 1);
    }

    #[test]
    fn title_dedupe_ignores_suffix_tags() {
        let a = sample("a", "晴天", &[(0, vec![(1, 1)])]);
        let b = sample("b", "晴天-钢琴", &[(0, vec![(1, 2)]), (400, vec![(1, 3)])]);
        let plans = dedupe_plans(&[a, b]);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].0.id, "b");
    }

    #[test]
    fn imports_midi_then_skips_the_duplicate() {
        let input = tempfile::tempdir().expect("tempdir");
        let source = crate::lyre::midi::write_test_midi(input.path());
        let dir = tempfile::tempdir().expect("tempdir");
        let first = import_path(dir.path(), &source, &[]).expect("first import");
        assert_eq!(first.imported.len(), 1, "first import should succeed");
        let existing = load_all(dir.path());
        let second = import_path(dir.path(), &source, &existing).expect("second import");
        assert!(second.imported.is_empty());
        assert_eq!(second.skipped.len(), 1);
        assert!(second.skipped[0].reason.contains("重复"));
        assert_eq!(song_files(dir.path()).len(), 1);
        let report = dedupe_report(dir.path()).expect("report");
        assert_eq!(report.removable, 0);
    }

    #[test]
    fn rejects_escaping_ids() {
        assert!(sanitize_id("../evil").is_none());
        assert!(sanitize_id("a/b").is_none());
        assert!(sanitize_id("song-0123abcd").is_some());
    }
}
