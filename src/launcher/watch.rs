use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;

use super::plugins;

pub(super) const WATCH_INTERVAL: Duration = Duration::from_millis(100);
pub(super) const SETTLE_DELAY: Duration = Duration::from_millis(20);
const MAX_WATCH_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct ConfigRecord {
    stamp: FileStamp,
    hash: [u8; 16],
}

#[derive(Clone, Default, Debug)]
struct WatchedSnapshot {
    initialized: bool,
    plugins_root: PathBuf,
    root_exists: bool,
    dir_stamps: BTreeMap<PathBuf, FileStamp>,
    config_files: BTreeMap<PathBuf, ConfigRecord>,
    dll_states: BTreeMap<PathBuf, Option<FileStamp>>,
    loose_files: BTreeMap<PathBuf, FileStamp>,
    logic_path: Option<PathBuf>,
    logic_exists: bool,
    logic_stamp: Option<FileStamp>,
    logic_hash: Option<[u8; 16]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct WatchDiff {
    pub plugins_changed: bool,
    pub logic_changed: bool,
    pub changed_items: Vec<String>,
}

impl WatchDiff {
    pub(super) fn any(&self) -> bool {
        self.plugins_changed || self.logic_changed
    }

    pub(super) fn summary(&self) -> String {
        if self.changed_items.is_empty() {
            return String::new();
        }
        const MAX_ITEMS: usize = 3;
        if self.changed_items.len() <= MAX_ITEMS {
            self.changed_items.join("、")
        } else {
            format!(
                "{} 等 {} 项",
                self.changed_items[..MAX_ITEMS].join("、"),
                self.changed_items.len()
            )
        }
    }
}

pub(super) struct ConfigWatcher {
    state: Mutex<WatchedSnapshot>,
    started: AtomicBool,
}

impl Default for ConfigWatcher {
    fn default() -> Self {
        Self {
            state: Mutex::new(WatchedSnapshot::default()),
            started: AtomicBool::new(false),
        }
    }
}

fn regular_stamp(path: &Path) -> Option<FileStamp> {
    let meta = plugins::regular_metadata(path)?;
    Some(FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

fn read_md5(path: &Path) -> Result<[u8; 16], ()> {
    let meta = plugins::regular_metadata(path).ok_or(())?;
    if !meta.is_file() || meta.len() > MAX_WATCH_FILE_BYTES {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_WATCH_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| ())?;
    if bytes.len() as u64 > MAX_WATCH_FILE_BYTES {
        return Err(());
    }
    Ok(md5::compute(&bytes).0)
}

fn is_loose_plugin_file(name: &str) -> bool {
    !name.eq_ignore_ascii_case("desktop.ini")
        && [".dll", ".ini", ".config"]
            .iter()
            .any(|ext| name.to_ascii_lowercase().ends_with(ext))
}

fn collect_plugins_into(
    root: &Path,
    previous: Option<&WatchedSnapshot>,
    out: &mut WatchedSnapshot,
) {
    out.plugins_root = root.to_path_buf();
    out.root_exists = !root.as_os_str().is_empty() && root.is_dir();
    out.dir_stamps.clear();
    out.config_files.clear();
    out.dll_states.clear();
    out.loose_files.clear();

    if !out.root_exists {
        return;
    }

    let mut pending = vec![root.to_path_buf()];
    let mut config_paths = Vec::new();
    while let Some(dir) = pending.pop() {
        let Some(dir_meta) = plugins::regular_metadata(&dir) else {
            continue;
        };
        if !dir_meta.is_dir() {
            continue;
        }
        out.dir_stamps.insert(
            dir.clone(),
            FileStamp {
                modified: dir_meta.modified().ok(),
                len: dir_meta.len(),
            },
        );
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(meta) = plugins::regular_metadata(&path) else {
                continue;
            };
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if meta.is_dir() {
                if !name.eq_ignore_ascii_case(plugins::QUARANTINE) {
                    pending.push(path);
                }
            } else if meta.is_file() {
                if dir == root {
                    if is_loose_plugin_file(&name_str) {
                        out.loose_files.insert(
                            path,
                            FileStamp {
                                modified: meta.modified().ok(),
                                len: meta.len(),
                            },
                        );
                    }
                } else if name.eq_ignore_ascii_case("config.ini") {
                    config_paths.push(path);
                }
            }
        }
    }

    config_paths.sort();
    for cfg_path in config_paths {
        let Some(stamp) = regular_stamp(&cfg_path) else {
            continue;
        };
        let prev_record = previous.and_then(|snap| snap.config_files.get(&cfg_path));
        let (effective_stamp, hash) = match prev_record {
            Some(rec) if rec.stamp == stamp => (stamp, rec.hash),
            _ => match read_md5(&cfg_path) {
                Ok(digest) => (stamp, digest),
                Err(()) => match prev_record {
                    Some(rec) => (rec.stamp, rec.hash),
                    None => continue,
                },
            },
        };
        out.config_files.insert(
            cfg_path.clone(),
            ConfigRecord {
                stamp: effective_stamp,
                hash,
            },
        );

        let Ok(rel) = cfg_path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy();
        if let Ok(plugin) = plugins::read_config(root, &rel_str, None)
            && let Some(folder) = cfg_path.parent()
        {
            let file = plugin.file.trim();
            if !file.is_empty()
                && plugins::safe_relative(Path::new(file))
                && Path::new(file).components().count() == 1
                && file.to_ascii_lowercase().ends_with(".dll")
            {
                let dll = folder.join(file);
                let candidates = [
                    dll.clone(),
                    folder.join(format!("{file}.disabled")),
                    dll.with_extension("disabled"),
                ];
                for candidate in candidates {
                    out.dll_states
                        .insert(candidate.clone(), regular_stamp(&candidate));
                }
            }
        }
    }
}

fn collect_logic_into(
    logic_path: Option<&Path>,
    previous: Option<&WatchedSnapshot>,
    out: &mut WatchedSnapshot,
) {
    out.logic_path = logic_path.map(Path::to_path_buf);
    out.logic_exists = false;
    out.logic_stamp = None;
    out.logic_hash = None;

    let Some(path) = logic_path else {
        return;
    };
    let Some(stamp) = regular_stamp(path) else {
        return;
    };
    let same_path = previous.and_then(|snap| snap.logic_path.as_deref()) == Some(path);
    if same_path && let Some(prev) = previous {
        if prev.logic_exists && prev.logic_stamp == Some(stamp) {
            out.logic_exists = true;
            out.logic_stamp = Some(stamp);
            out.logic_hash = prev.logic_hash;
            return;
        }
    }
    match read_md5(path) {
        Ok(hash) => {
            out.logic_exists = true;
            out.logic_stamp = Some(stamp);
            out.logic_hash = Some(hash);
        }
        Err(()) if same_path => {
            if let Some(prev) = previous {
                out.logic_exists = prev.logic_exists;
                out.logic_stamp = prev.logic_stamp;
                out.logic_hash = prev.logic_hash;
            }
        }
        Err(()) => {}
    }
}

fn display_plugin_item(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .ok()
        .and_then(|rel| rel.parent().or(Some(rel)))
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "插件配置".into())
        })
}

fn compute_diff(old: &WatchedSnapshot, new: &WatchedSnapshot) -> WatchDiff {
    if !old.initialized {
        return WatchDiff::default();
    }
    let mut diff = WatchDiff::default();
    let mut items = BTreeSet::new();

    if old.plugins_root != new.plugins_root || old.root_exists != new.root_exists {
        diff.plugins_changed = true;
        items.insert("插件目录".to_string());
    } else {
        let old_loose: BTreeSet<&PathBuf> = old.loose_files.keys().collect();
        let new_loose: BTreeSet<&PathBuf> = new.loose_files.keys().collect();
        if old_loose != new_loose {
            diff.plugins_changed = true;
            items.insert("根目录散落文件".to_string());
        }

        let all_cfg_paths: BTreeSet<&PathBuf> =
            old.config_files.keys().chain(new.config_files.keys()).collect();
        for path in all_cfg_paths {
            let old_hash = old.config_files.get(path).map(|r| r.hash);
            let new_hash = new.config_files.get(path).map(|r| r.hash);
            if old_hash != new_hash {
                diff.plugins_changed = true;
                items.insert(display_plugin_item(&new.plugins_root, path));
            }
        }

        let all_dll_paths: BTreeSet<&PathBuf> =
            old.dll_states.keys().chain(new.dll_states.keys()).collect();
        for path in all_dll_paths {
            let old_stamp = old.dll_states.get(path).copied().flatten();
            let new_stamp = new.dll_states.get(path).copied().flatten();
            if old_stamp != new_stamp {
                diff.plugins_changed = true;
                items.insert(display_plugin_item(&new.plugins_root, path));
            }
        }
    }

    if old.logic_path != new.logic_path
        || old.logic_exists != new.logic_exists
        || old.logic_hash != new.logic_hash
    {
        diff.logic_changed = true;
    }

    diff.changed_items = items.into_iter().collect();
    diff
}

impl ConfigWatcher {
    pub(super) fn mark_started(&self) -> bool {
        self.started.swap(true, Ordering::AcqRel)
    }

    pub(super) fn clear_started(&self) {
        self.started.store(false, Ordering::Release);
    }

    /// Cheap metadata-only check suitable for the 100ms timer tick.
    pub(super) fn needs_rescan(&self, root: &Path, logic_path: Option<&Path>) -> bool {
        let state = self.state.lock();
        if !state.initialized {
            return true;
        }

        let plugins_dirty = if state.plugins_root != root {
            true
        } else {
            let root_exists = !root.as_os_str().is_empty() && root.is_dir();
            if root_exists != state.root_exists {
                true
            } else if root_exists {
                state
                    .dir_stamps
                    .iter()
                    .any(|(dir, stamp)| regular_stamp(dir) != Some(*stamp))
                    || state
                        .config_files
                        .iter()
                        .any(|(path, rec)| regular_stamp(path) != Some(rec.stamp))
                    || state
                        .dll_states
                        .iter()
                        .any(|(path, stamp)| regular_stamp(path) != *stamp)
            } else {
                false
            }
        };

        let logic_dirty = if state.logic_path.as_deref() != logic_path {
            true
        } else if let Some(lp) = logic_path {
            let stamp = regular_stamp(lp);
            stamp != state.logic_stamp || stamp.is_some() != state.logic_exists
        } else {
            state.logic_exists
        };

        plugins_dirty || logic_dirty
    }

    /// Updates the watched baseline silently (used after UI-initiated or internal synced writes).
    pub(super) fn sync_baseline(&self, root: &Path, logic_path: Option<&Path>) {
        let mut next = WatchedSnapshot {
            initialized: true,
            ..WatchedSnapshot::default()
        };
        let mut guard = self.state.lock();
        let prev = guard.initialized.then_some(&*guard);
        collect_plugins_into(root, prev, &mut next);
        collect_logic_into(logic_path, prev, &mut next);
        *guard = next;
    }

    /// Updates only a single plugin `config.ini` entry so concurrent edits to other files are never masked.
    pub(super) fn sync_config_file(&self, root: &Path, cfg_path: &Path, logic_path: Option<&Path>) {
        let mut guard = self.state.lock();
        if !guard.initialized || guard.plugins_root != root {
            let mut next = WatchedSnapshot {
                initialized: true,
                ..WatchedSnapshot::default()
            };
            collect_plugins_into(root, None, &mut next);
            collect_logic_into(logic_path, None, &mut next);
            *guard = next;
            return;
        }
        if let (Some(stamp), Ok(hash)) = (regular_stamp(cfg_path), read_md5(cfg_path)) {
            guard
                .config_files
                .insert(cfg_path.to_path_buf(), ConfigRecord { stamp, hash });
        }
        if let Some(parent) = cfg_path.parent()
            && let Some(dir_stamp) = regular_stamp(parent)
            && guard.dir_stamps.contains_key(parent)
        {
            guard.dir_stamps.insert(parent.to_path_buf(), dir_stamp);
        }
    }

    /// Updates only the `LogicFrame.ini` slice so plugin `config.ini` changes are never masked.
    pub(super) fn sync_logic_file(&self, root: &Path, logic_path: Option<&Path>) {
        let mut guard = self.state.lock();
        if !guard.initialized {
            let mut next = WatchedSnapshot {
                initialized: true,
                ..WatchedSnapshot::default()
            };
            collect_plugins_into(root, None, &mut next);
            collect_logic_into(logic_path, None, &mut next);
            *guard = next;
            return;
        }
        let mut next = guard.clone();
        collect_logic_into(logic_path, Some(&guard), &mut next);
        if let Some(parent) = logic_path.and_then(Path::parent)
            && let Some(dir_stamp) = regular_stamp(parent)
            && next.dir_stamps.contains_key(parent)
        {
            next.dir_stamps.insert(parent.to_path_buf(), dir_stamp);
        }
        *guard = next;
    }

    /// Re-snapshots disk state and returns semantic differences since the previous snapshot.
    pub(super) fn refresh(&self, root: &Path, logic_path: Option<&Path>) -> WatchDiff {
        let mut next = WatchedSnapshot {
            initialized: true,
            ..WatchedSnapshot::default()
        };
        let mut guard = self.state.lock();
        let prev = guard.initialized.then_some(&*guard);
        collect_plugins_into(root, prev, &mut next);
        collect_logic_into(logic_path, prev, &mut next);
        let diff = compute_diff(&guard, &next);
        *guard = next;
        diff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_detects_ini_edits_dll_toggles_and_logic_frame_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Plugins");
        let plugin = root.join("FPS");
        std::fs::create_dir_all(&plugin).unwrap();
        let ini = plugin.join("config.ini");
        let dll = plugin.join("FPS.dll");
        let disabled = plugin.join("FPS.dll.disabled");
        let base_ini = "[General]\nName=帧数显示\nFile=FPS.dll\n[ShowFPS]\nType=bool\nValue=0\n";
        std::fs::write(&ini, base_ini).unwrap();
        std::fs::write(&disabled, [0u8; 64]).unwrap();

        let logic = dir.path().join("LogicFrame.ini");
        std::fs::write(&logic, "[LogicalFps]\nValue=60\n").unwrap();

        let watcher = ConfigWatcher::default();
        watcher.sync_baseline(&root, Some(&logic));
        assert!(!watcher.needs_rescan(&root, Some(&logic)));

        // Non-config log file inside plugin dir must not trigger plugins_changed.
        std::fs::write(plugin.join("runtime.log"), "ok\n").unwrap();
        assert!(watcher.needs_rescan(&root, Some(&logic)));
        let log_diff = watcher.refresh(&root, Some(&logic));
        assert!(!log_diff.plugins_changed);
        assert!(!log_diff.logic_changed);
        assert!(!watcher.needs_rescan(&root, Some(&logic)));

        // External config.ini edit triggers plugins_changed.
        std::fs::write(&ini, base_ini.replace("Value=0", "Value=1")).unwrap();
        assert!(watcher.needs_rescan(&root, Some(&logic)));
        let cfg_diff = watcher.refresh(&root, Some(&logic));
        assert!(cfg_diff.plugins_changed);
        assert!(!cfg_diff.logic_changed);
        assert_eq!(cfg_diff.changed_items, vec!["FPS"]);

        // External DLL enable rename triggers plugins_changed.
        std::fs::rename(&disabled, &dll).unwrap();
        assert!(watcher.needs_rescan(&root, Some(&logic)));
        let dll_diff = watcher.refresh(&root, Some(&logic));
        assert!(dll_diff.plugins_changed);
        assert!(!dll_diff.logic_changed);

        // External LogicFrame.ini edit triggers logic_changed.
        std::fs::write(&logic, "[LogicalFps]\nValue=220\n").unwrap();
        assert!(watcher.needs_rescan(&root, Some(&logic)));
        let logic_diff = watcher.refresh(&root, Some(&logic));
        assert!(!logic_diff.plugins_changed);
        assert!(logic_diff.logic_changed);

        // Syncing baseline suppresses duplicate notifications for UI-initiated saves.
        std::fs::write(&ini, base_ini).unwrap();
        std::fs::write(&logic, "[LogicalFps]\nValue=144\n").unwrap();
        watcher.sync_baseline(&root, Some(&logic));
        assert!(!watcher.needs_rescan(&root, Some(&logic)));
    }
}
