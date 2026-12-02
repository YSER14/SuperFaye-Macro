use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};
use windows::core::PCWSTR;

use super::plugins::{checked_join, safe_relative};
use crate::macro_io::parser::write_text_atomic;

const TRANSACTION_DIR: &str = ".superfaye-server-transaction";

#[derive(Serialize, Deserialize)]
struct Action {
    relative: PathBuf,
    stage: bool,
    existed: bool,
    atomic: bool,
}

#[derive(Serialize, Deserialize)]
struct Journal {
    committed: bool,
    actions: Vec<Action>,
}

pub struct Transaction {
    root: PathBuf,
    directory: PathBuf,
    journal: Journal,
    touched: HashSet<String>,
    lock: Option<File>,
    clean_stage_on_drop: bool,
}

fn replace(source: &Path, target: &Path) -> Result<(), String> {
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let source_w = wide(source);
    let target_w = wide(target);
    unsafe {
        MoveFileExW(
            PCWSTR(source_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|err| {
        format!(
            "无法移动 {} 到 {}：{err}",
            source.display(),
            target.display()
        )
    })
}

fn present(path: &Path) -> Result<bool, String> {
    path.try_exists()
        .map_err(|err| format!("无法检查 {}：{err}", path.display()))
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or("目标路径缺少父目录")?;
    std::fs::create_dir_all(parent).map_err(|err| format!("无法创建 {}：{err}", parent.display()))
}

fn lock(directory: &Path) -> Result<File, String> {
    let path = checked_join(directory, Path::new("transaction.lock"))?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
        .map_err(|err| format!("无法锁定切服事务，可能有另一个启动器正在处理：{err}"))
}

pub fn pending(root: &Path) -> bool {
    !root.as_os_str().is_empty() && std::fs::symlink_metadata(root.join(TRANSACTION_DIR)).is_ok()
}

impl Transaction {
    pub fn new(root: &Path) -> Result<Self, String> {
        let directory = checked_join(root, Path::new(TRANSACTION_DIR))?;
        std::fs::create_dir(&directory).map_err(|err| {
            if err.kind() == std::io::ErrorKind::AlreadyExists {
                "检测到未清理的切服事务，请先执行事务恢复".into()
            } else {
                format!("无法创建游戏目录内的事务暂存区：{err}")
            }
        })?;
        let lock = lock(&directory)?;
        Ok(Self {
            root: root.into(),
            directory,
            journal: Journal {
                committed: false,
                actions: Vec::new(),
            },
            touched: HashSet::new(),
            lock: Some(lock),
            clean_stage_on_drop: true,
        })
    }

    fn validate(relative: &Path) -> Result<(), String> {
        if !safe_relative(relative)
            || relative
                .iter()
                .next()
                .is_some_and(|part| part.eq_ignore_ascii_case(TRANSACTION_DIR))
        {
            return Err(format!("事务路径无效：{}", relative.display()));
        }
        Ok(())
    }

    fn stage_path(directory: &Path, relative: &Path) -> Result<PathBuf, String> {
        checked_join(directory, &Path::new("files").join(relative))
    }

    fn backup_path(directory: &Path, relative: &Path) -> Result<PathBuf, String> {
        checked_join(directory, &Path::new("backup").join(relative))
    }

    pub fn stage(&self, relative: &Path) -> Result<PathBuf, String> {
        Self::validate(relative)?;
        let path = Self::stage_path(&self.directory, relative)?;
        ensure_parent(&path)?;
        Ok(path)
    }

    pub fn registered(&self, relative: &Path) -> bool {
        self.touched
            .contains(&relative.to_string_lossy().replace('/', "\\").to_lowercase())
    }

    pub fn register(&mut self, relative: &Path, stage: bool, atomic: bool) -> Result<(), String> {
        Self::validate(relative)?;
        let dest = checked_join(&self.root, relative)?;
        let existed = present(&dest)?;
        if !stage && !existed {
            return Ok(());
        }
        if existed && !dest.is_file() {
            return Err(format!("目标不是普通文件：{}", dest.display()));
        }
        if !self
            .touched
            .insert(relative.to_string_lossy().replace('/', "\\").to_lowercase())
        {
            return Err(format!("事务目标重复：{}", relative.display()));
        }
        self.journal.actions.push(Action {
            relative: relative.into(),
            stage,
            existed,
            atomic,
        });
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string(&self.journal).map_err(|err| err.to_string())?;
        write_text_atomic(&self.directory.join("journal.json"), &json)
    }

    pub fn commit(
        mut self,
        before_write: impl FnOnce() -> Result<(), String>,
        check: impl Fn() -> Result<(), String>,
        before_finish: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let result = (|| {
            before_write()?;
            for action in &self.journal.actions {
                let destination = checked_join(&self.root, &action.relative)?;
                if present(&destination)? != action.existed
                    || action.stage
                        && !Self::stage_path(&self.directory, &action.relative)?.is_file()
                {
                    return Err(format!(
                        "事务文件在提交前发生变化：{}",
                        action.relative.display()
                    ));
                }
            }
            self.save()?;
            for action in &self.journal.actions {
                check()?;
                let destination = checked_join(&self.root, &action.relative)?;
                if action.existed {
                    let backup = Self::backup_path(&self.directory, &action.relative)?;
                    ensure_parent(&backup)?;
                    if action.atomic {
                        let temp = backup.with_extension("copying");
                        std::fs::copy(&destination, &temp)
                            .map_err(|err| format!("备份配置文件失败：{err}"))?;
                        replace(&temp, &backup)?;
                    } else {
                        replace(&destination, &backup)?;
                    }
                }
                if action.stage {
                    let staged = Self::stage_path(&self.directory, &action.relative)?;
                    ensure_parent(&destination)?;
                    replace(&staged, &destination)?;
                }
            }
            before_finish()?;
            self.journal.committed = true;
            self.save()
        })();
        self.clean_stage_on_drop = false;
        if let Err(error) = result {
            let recovery = rollback(&self.root, &self.directory);
            drop(self.lock.take());
            return match recovery.and_then(|()| clear(&self.directory)) {
                Ok(()) => Err(error),
                Err(recovery) => Err(format!("{error}；回滚失败：{recovery}")),
            };
        }
        // A completed journal is safe to clear later if Windows holds a backup open.
        drop(self.lock.take());
        let _ = clear(&self.directory);
        Ok(())
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        if self.clean_stage_on_drop && !self.directory.join("journal.json").exists() {
            drop(self.lock.take());
            let _ = clear(&self.directory);
        }
    }
}

pub fn recover(root: &Path) -> Result<(), String> {
    let directory = checked_join(root, Path::new(TRANSACTION_DIR))?;
    if !present(&directory)? {
        return Ok(());
    }
    let lock = lock(&directory)?;
    rollback(root, &directory)?;
    drop(lock);
    clear(&directory)
}

fn rollback(root: &Path, directory: &Path) -> Result<(), String> {
    let journal_path = checked_join(directory, Path::new("journal.json"))?;
    match std::fs::read(journal_path) {
        Ok(bytes) => {
            let journal: Journal =
                serde_json::from_slice(&bytes).map_err(|err| format!("事务日志无法读取：{err}"))?;
            if !journal.committed {
                for action in journal.actions.iter().rev() {
                    Transaction::validate(&action.relative)?;
                    let destination = checked_join(root, &action.relative)?;
                    let backup = Transaction::backup_path(directory, &action.relative)?;
                    if present(&backup)? {
                        ensure_parent(&destination)?;
                        replace(&backup, &destination)?;
                    } else if !action.existed
                        && action.stage
                        && !present(&Transaction::stage_path(directory, &action.relative)?)?
                        && present(&destination)?
                    {
                        std::fs::remove_file(&destination).map_err(|err| {
                            format!("无法移除已替换的 {}：{err}", destination.display())
                        })?;
                    }
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(format!("无法读取事务日志：{err}")),
    }
    Ok(())
}

fn clear(directory: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(directory).map_err(|err| format!("无法清理事务目录：{err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_transaction_recovers_after_partial_replacement() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let source = Path::new("original.dll");
        let incoming = Path::new("incoming.dll");
        std::fs::write(root.join(source), b"before").unwrap();
        let mut transaction = Transaction::new(root).unwrap();
        std::fs::write(transaction.stage(incoming).unwrap(), b"new").unwrap();
        transaction.register(source, false, false).unwrap();
        transaction.register(incoming, true, false).unwrap();
        transaction.save().unwrap();
        let backup = Transaction::backup_path(&transaction.directory, source).unwrap();
        ensure_parent(&backup).unwrap();
        replace(&root.join(source), &backup).unwrap();
        replace(&transaction.stage(incoming).unwrap(), &root.join(incoming)).unwrap();
        drop(transaction);
        recover(root).unwrap();
        assert_eq!(std::fs::read(root.join(source)).unwrap(), b"before");
        assert!(!root.join(incoming).exists());
        assert!(!pending(root));
    }

    #[test]
    fn server_transaction_rolls_back_when_canceled_during_commit() {
        use std::cell::Cell;

        let game = tempfile::tempdir().unwrap();
        let root = game.path();
        let config = Path::new("config.ini");
        let added = Path::new("new.dll");
        std::fs::write(root.join(config), b"old settings").unwrap();
        let mut transaction = Transaction::new(root).unwrap();
        std::fs::write(transaction.stage(config).unwrap(), b"new settings").unwrap();
        std::fs::write(transaction.stage(added).unwrap(), b"new file").unwrap();
        transaction.register(config, true, true).unwrap();
        transaction.register(added, true, false).unwrap();
        let checks = Cell::new(0);
        let result = transaction.commit(
            || Ok(()),
            || {
                checks.set(checks.get() + 1);
                if checks.get() == 2 {
                    Err("canceled".into())
                } else {
                    Ok(())
                }
            },
            || Ok(()),
        );
        assert_eq!(result.unwrap_err(), "canceled");
        assert_eq!(std::fs::read(root.join(config)).unwrap(), b"old settings");
        assert!(!root.join(added).exists());
        assert!(!pending(root));
    }
}
