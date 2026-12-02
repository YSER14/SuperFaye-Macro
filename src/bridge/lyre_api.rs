//! 原神弹琴：`window.pywebview.api.lyre_*` 命令分发。
//!
//! 约定：
//! - 只有 `lyre_` 前缀的命令归本模块处理；其余（含未知的 `lyre_*`）返回 `None`，
//!   交回 `AppState::dispatch` 的统一兜底，避免两处各自维护「未实现接口」逻辑。
//! - 参数解析容错：缺省值取 `""` / `null` / 空列表，不 panic、不提前报错；
//!   语义校验由 `LyreService` 负责，保证错误信息只有一处来源。
//! - `lyre_play` 的 `opts` 原样透传给 `LyreService::play`，本层不改写任何字段。

use std::path::PathBuf;

use serde_json::Value;

use crate::bridge::{AppState, arg_str};

/// 是否是本模块负责的命令。
pub fn owns(method: &str) -> bool {
    method.starts_with("lyre_")
}

/// 分发一条 `lyre_*` 命令；不属于本模块时返回 `None`。
pub fn dispatch(state: &AppState, method: &str, args: &[Value]) -> Option<Value> {
    if !owns(method) {
        return None;
    }
    let service = &state.lyre;

    let result = match method {
        "lyre_list_songs" => service.list_songs(),
        "lyre_get_song" => service.get_song(arg_str(args, 0, "")),
        "lyre_import_files" => service.import_files(parse_paths(args.first())),
        "lyre_import_text" => service.import_text(arg_str(args, 0, ""), arg_str(args, 1, "")),
        "lyre_delete_song" => service.delete_song(arg_str(args, 0, "")),
        "lyre_scan_duplicates" => service.scan_duplicates(),
        "lyre_dedupe" => service.dedupe(),
        // 设置对象整体透传：缺省（含非对象值）交给 service 报错。
        "lyre_play" => service.play(args.first().cloned().unwrap_or(Value::Null)),
        "lyre_stop" => service.stop(),
        "lyre_status" => service.status(),
        "lyre_get_settings" => service.get_settings(),
        "lyre_save_settings" => service.save_settings(args.first().cloned().unwrap_or(Value::Null)),
        "lyre_open_songs_dir" => service.open_songs_dir(),
        "lyre_reveal_song" => service.reveal_song(arg_str(args, 0, "")),
        _ => return None,
    };

    Some(result)
}

/// 解析 `lyre_import_files` 的路径参数：
/// `null` / 缺失 → `None`（由 service 弹文件对话框）；
/// 字符串数组或单个字符串 → `Some(paths)`；`{"paths": [...]}` 也接受。
pub(crate) fn parse_paths(value: Option<&Value>) -> Option<Vec<PathBuf>> {
    const MAX_PATHS: usize = 256;

    match value? {
        Value::Null => None,
        Value::String(single) => {
            let trimmed = single.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(vec![PathBuf::from(trimmed)])
            }
        }
        Value::Array(items) => {
            let paths: Vec<PathBuf> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .take(MAX_PATHS)
                .map(PathBuf::from)
                .collect();
            if paths.is_empty() { None } else { Some(paths) }
        }
        Value::Object(map) => parse_paths(map.get("paths")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn owns_only_lyre_prefixed_methods() {
        assert!(owns("lyre_play"));
        assert!(owns("lyre_"));
        assert!(!owns("overlay_status"));
        assert!(!owns("Lyre_play"));
        assert!(!owns(""));
    }

    #[test]
    fn parse_paths_tolerates_missing_and_blank_input() {
        assert_eq!(parse_paths(None), None);
        assert_eq!(parse_paths(Some(&Value::Null)), None);
        assert_eq!(parse_paths(Some(&json!(""))), None);
        assert_eq!(parse_paths(Some(&json!("   "))), None);
        assert_eq!(parse_paths(Some(&json!([]))), None);
        assert_eq!(parse_paths(Some(&json!([1, null, ""]))), None);
        assert_eq!(parse_paths(Some(&json!(42))), None);
    }

    #[test]
    fn parse_paths_normalizes_arrays_strings_and_objects() {
        assert_eq!(
            parse_paths(Some(&json!([" a.mid ", "", "b.txt"]))),
            Some(vec![PathBuf::from("a.mid"), PathBuf::from("b.txt")])
        );
        assert_eq!(
            parse_paths(Some(&json!("song.mid"))),
            Some(vec![PathBuf::from("song.mid")])
        );
        assert_eq!(
            parse_paths(Some(&json!({ "paths": ["x.mid"] }))),
            Some(vec![PathBuf::from("x.mid")])
        );
        assert_eq!(parse_paths(Some(&json!({ "other": ["x.mid"] }))), None);
    }

    #[test]
    fn parse_paths_caps_the_batch_size() {
        let items: Vec<String> = (0..300).map(|i| format!("s{i}.mid")).collect();
        let paths = parse_paths(Some(&json!(items))).expect("paths");
        assert_eq!(paths.len(), 256);
        assert_eq!(paths.first(), Some(&PathBuf::from("s0.mid")));
        assert_eq!(paths.last(), Some(&PathBuf::from("s255.mid")));
    }
}
