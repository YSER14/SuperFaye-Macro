use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::plugins::{self, Settings};
use crate::macro_io::parser::write_text_atomic;

#[derive(Serialize, Deserialize)]
struct Preset {
    name: String,
    root: String,
    plugins: BTreeMap<String, Settings>,
}

#[derive(Default, Serialize, Deserialize)]
struct ActiveState {
    by_root: BTreeMap<String, String>,
}

pub struct Presets<'a> {
    dir: &'a Path,
    root: &'a Path,
    root_key: String,
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|err| format!("{} 格式无效：{err}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("无法读取 {}：{err}", path.display())),
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|err| err.to_string())?;
    write_text_atomic(path, &format!("{text}\n"))
}

fn valid_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("预设名称须为 1–80 个可显示字符".into());
    }
    Ok(name)
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl<'a> Presets<'a> {
    pub fn new(dir: &'a Path, root: &'a Path) -> Result<Self, String> {
        let canonical = root
            .canonicalize()
            .map_err(|err| format!("无法访问插件目录：{err}"))?;
        let root_key = canonical.to_string_lossy().to_lowercase();
        Ok(Self {
            dir,
            root,
            root_key,
        })
    }

    fn active_path(&self) -> PathBuf {
        self.dir.join("active_state.json")
    }

    fn active_state(&self) -> Result<ActiveState, String> {
        Ok(read_json(&self.active_path())?.unwrap_or_default())
    }

    fn preset_path(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err("预设 ID 无效".into());
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    fn load(&self, id: &str) -> Result<(PathBuf, Preset), String> {
        let path = self.preset_path(id)?;
        let preset: Preset = read_json(&path)?.ok_or("预设不存在")?;
        if preset.root != self.root_key {
            return Err("预设属于其他插件目录".into());
        }
        Ok((path, preset))
    }

    pub fn list(&self) -> Result<Value, String> {
        let mut entries = Vec::new();
        let files = match std::fs::read_dir(self.dir) {
            Ok(files) => files,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(json!({ "items": [] }));
            }
            Err(err) => return Err(format!("无法读取预设目录：{err}")),
        };
        for file in files {
            let path = file.map_err(|err| err.to_string())?.path();
            let Some(id) = path
                .file_stem()
                .and_then(|name| name.to_str())
                .filter(|name| valid_id(name))
            else {
                continue;
            };
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            if let Some(preset) = read_json::<Preset>(&path)?
                && preset.root == self.root_key
            {
                entries.push((id.to_string(), preset.name));
            }
        }
        entries.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let active = self
            .active_state()?
            .by_root
            .remove(&self.root_key)
            .filter(|id| entries.iter().any(|(entry_id, _)| entry_id == id));
        Ok(json!({
            "items": entries.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
            "active": active,
        }))
    }

    pub fn create(&self, name: &str) -> Result<(), String> {
        let name = valid_name(name)?.into();
        let id = format!("{:032x}", rand::random::<u128>());
        let path = self.preset_path(&id)?;
        let mut active = self.active_state()?;
        active.by_root.insert(self.root_key.clone(), id);
        let preset = Preset {
            name,
            root: self.root_key.clone(),
            plugins: plugins::capture(self.root)?,
        };
        write_json(&path, &preset)?;
        if let Err(error) = write_json(&self.active_path(), &active) {
            let _ = std::fs::remove_file(path);
            return Err(error);
        }
        Ok(())
    }

    pub fn update(&self, id: &str, name: Option<&str>) -> Result<(), String> {
        let (path, mut preset) = self.load(id)?;
        if let Some(name) = name {
            preset.name = valid_name(name)?.into();
        } else {
            preset.plugins = plugins::capture(self.root)?;
        }
        write_json(&path, &preset)
    }

    pub fn apply(&self, id: Option<&str>) -> Result<Vec<String>, String> {
        let mut active = self.active_state()?;
        let id = id
            .map(str::to_owned)
            .or_else(|| active.by_root.get(&self.root_key).cloned())
            .ok_or("当前没有活动预设")?;
        let (_, preset) = self.load(&id)?;
        active.by_root.insert(self.root_key.clone(), id);
        let mut plans = Vec::new();
        let mut skipped = Vec::new();
        for (plugin, settings) in preset.plugins {
            let path = plugins::checked_join(self.root, Path::new(&plugin))?;
            if !path.try_exists().map_err(|err| err.to_string())? {
                skipped.push(plugin);
                continue;
            }
            if let Some(plan) = plugins::plan_edit(self.root, &plugin, &settings, true)
                .map_err(|err| format!("{plugin}：{err}"))?
            {
                plans.push(plan);
            }
        }
        plugins::apply_edits(&plans, || write_json(&self.active_path(), &active))?;
        Ok(skipped)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let (path, preset) = self.load(id)?;
        let mut active = self.active_state()?;
        std::fs::remove_file(&path).map_err(|err| format!("无法删除预设：{err}"))?;
        if active
            .by_root
            .get(&self.root_key)
            .is_some_and(|current| current == id)
        {
            active.by_root.remove(&self.root_key);
            if let Err(err) = write_json(&self.active_path(), &active) {
                write_json(&path, &preset)
                    .map_err(|restore| format!("{err}；恢复预设失败：{restore}"))?;
                return Err(err);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_presets_apply_rename_reset_and_delete() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Plugins");
        let plugin = root.join("example");
        std::fs::create_dir_all(&plugin).unwrap();
        let ini = plugin.join("config.ini");
        let base = "[General]\nName=Example\nFile=example.dll\n[Option]\nType=bool\nValue=";
        std::fs::write(&ini, format!("{base}1\n")).unwrap();
        let store = temp.path().join("presets");
        let presets = Presets::new(&store, &root).unwrap();
        presets.create("First").unwrap();
        let a = presets.list().unwrap()["active"]
            .as_str()
            .unwrap()
            .to_owned();
        std::fs::write(&ini, format!("{base}0\n")).unwrap();
        presets.create("Second").unwrap();
        let b = presets.list().unwrap()["active"]
            .as_str()
            .unwrap()
            .to_owned();
        presets.apply(Some(&a)).unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), format!("{base}1\n"));
        presets.update(&b, Some("Renamed")).unwrap();
        presets.apply(Some(&b)).unwrap();
        std::fs::write(&ini, format!("{base}1\n")).unwrap();
        presets.apply(None).unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), format!("{base}0\n"));
        presets.delete(&b).unwrap();
        assert!(presets.list().unwrap()["active"].is_null());
        assert!(store.join("active_state.json").is_file());
    }
}
