use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;
use tempfile::{Builder, NamedTempFile};

use super::simplify_tool::format_compact_macro;

struct StagedOutput<'a> {
    target: &'a Path,
    replacement: NamedTempFile,
    backup: Option<NamedTempFile>,
}

impl<'a> StagedOutput<'a> {
    fn prepare(target: &'a Path, rows: &[Value]) -> io::Result<Self> {
        let parent = target.parent().expect("recording output has a parent");
        fs::create_dir_all(parent)?;
        let backup = match fs::symlink_metadata(target) {
            Ok(metadata) if metadata.is_file() => {
                let mut backup = Builder::new().prefix(".recording-backup-").tempfile_in(parent)?;
                io::copy(&mut File::open(target)?, backup.as_file_mut())?;
                backup.as_file().sync_all()?;
                Some(backup)
            }
            Ok(_) => return Err(io::Error::other("目标不是普通文件")),
            Err(err) if err.kind() == io::ErrorKind::NotFound => None,
            Err(err) => return Err(err),
        };
        let mut replacement = Builder::new().prefix(".recording-new-").tempfile_in(parent)?;
        replacement.write_all(format_compact_macro(rows).as_bytes())?;
        replacement.as_file().sync_all()?;
        Ok(Self { target, replacement, backup })
    }
}

/// Stage every export and its rollback copy before replacing any destination.
pub(super) fn write_recording_set(
    targets: &[(&str, PathBuf); 3],
    rows: [&[Value]; 3],
) -> Result<(), String> {
    let mut names = std::collections::HashSet::new();
    for (_, target) in targets {
        let name = target.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !names.insert(name) {
            return Err(format!("录制输出文件名重复：{}", target.display()));
        }
    }

    let staged = targets.iter().zip(rows).map(|((_, target), rows)| {
        StagedOutput::prepare(target, rows)
            .map_err(|err| format!("准备录制输出失败 ({}): {err}", target.display()))
    }).collect::<Result<Vec<_>, _>>()?;

    let mut committed = Vec::with_capacity(staged.len());
    for StagedOutput { target, replacement, backup } in staged {
        if let Err(err) = replacement.persist(target) {
            let mut message = format!("写入录制输出失败 ({}): {}", target.display(), err.error);
            for (previous, backup) in committed.into_iter().rev() {
                if let Err(err) = restore_output(previous, backup) {
                    message.push_str(&format!("\n恢复 {} 失败：{err}", previous.display()));
                }
            }
            return Err(message);
        }
        committed.push((target, backup));
    }
    Ok(())
}

fn restore_output(target: &Path, backup: Option<NamedTempFile>) -> Result<(), String> {
    let Some(backup) = backup else {
        return match fs::remove_file(target) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        };
    };
    backup.persist(target).map(|_| ()).map_err(|err| {
        match err.file.keep() {
            Ok((_, path)) => format!("{}，原文件保留于 {}", err.error, path.display()),
            Err(keep) => format!("{}，另存恢复文件失败：{}", err.error, keep.error),
        }
    })
}
