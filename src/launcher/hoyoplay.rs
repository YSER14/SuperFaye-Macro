use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::{Url, blocking::Client};
use serde_json::Value;

use super::{
    ini::{self, IniText},
    plugins::safe_relative,
    transaction::Transaction,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Official,
    Bilibili,
    Global,
}

impl Channel {
    pub fn from_id(id: &str) -> Result<Self, String> {
        match id {
            "cn_official" => Ok(Self::Official),
            "bilibili" => Ok(Self::Bilibili),
            "oversea" => Ok(Self::Global),
            _ => Err("目标服务器未知".into()),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Official => "cn_official",
            Self::Bilibili => "bilibili",
            Self::Global => "oversea",
        }
    }

    fn ids(self) -> (&'static str, &'static str) {
        match self {
            Self::Official => ("jGHBHlcOq1", "1Z8W5NHUQb"),
            Self::Bilibili => ("umfgRO5gh5", "T2S0Gz4Dr2"),
            Self::Global => ("VYTpXlbWo8", "gopR6Cufr3"),
        }
    }

    fn codes(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Official => ("1", "1", "mihoyo"),
            Self::Bilibili => ("14", "0", "bilibili"),
            Self::Global => ("1", "0", "mihoyo"),
        }
    }

    pub fn executable(self) -> &'static str {
        if self == Self::Global {
            super::game::GLOBAL_EXE
        } else {
            super::game::CN_EXE
        }
    }

    pub fn data_dir(self) -> &'static str {
        if self == Self::Global {
            "GenshinImpact_Data"
        } else {
            "YuanShen_Data"
        }
    }

    pub fn hyp(
        self,
        client: &Client,
        method: &str,
        include_channel: bool,
    ) -> Result<Value, String> {
        let host = if self == Self::Global {
            "sg-hyp-api.hoyoverse.com"
        } else {
            "hyp-api.mihoyo.com"
        };
        let (launcher, game) = self.ids();
        let mut url = Url::parse(&format!("https://{host}/hyp/hyp-connect/api/{method}"))
            .map_err(|err| err.to_string())?;
        url.query_pairs_mut()
            .append_pair("launcher_id", launcher)
            .append_pair("language", "zh-cn")
            .append_pair("game_ids[]", game);
        if include_channel {
            let (channel, sub_channel, _) = self.codes();
            url.query_pairs_mut()
                .append_pair("channel", channel)
                .append_pair("sub_channel", sub_channel);
        }
        json(client, url, method)
    }

    pub fn game_entry(self, data: &Value, key: &str) -> Result<Option<Value>, String> {
        let list = data[key]
            .as_array()
            .ok_or_else(|| format!("HoYoPlay 响应缺少 {key}"))?;
        Ok(list
            .iter()
            .find(|item| item["game"]["id"] == self.ids().1)
            .cloned())
    }

    pub fn branch(self, client: &Client) -> Result<Value, String> {
        self.game_entry(
            &self.hyp(client, "getGameBranches", false)?,
            "game_branches",
        )?
        .map(|branch| branch["main"].clone())
        .filter(Value::is_object)
        .ok_or_else(|| "未找到目标渠道的正式版本".into())
    }

    pub fn build(self, client: &Client, branch: &Value, version: &str) -> Result<Value, String> {
        let host = if self == Self::Global {
            "sg-downloader-api.hoyoverse.com"
        } else {
            "downloader-api.mihoyo.com"
        };
        let mut url = Url::parse(&format!(
            "https://{host}/downloader/sophon_chunk/api/getBuild"
        ))
        .map_err(|err| err.to_string())?;
        for key in ["package_id", "branch", "password"] {
            url.query_pairs_mut().append_pair(key, string(branch, key)?);
        }
        url.query_pairs_mut().append_pair("tag", version);
        json(client, url, "getBuild")
    }
}

pub fn client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(90))
        .user_agent(concat!("SuperFaye Launcher/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .build()
        .map_err(|err| err.to_string())
}

fn json(client: &Client, url: Url, method: &str) -> Result<Value, String> {
    let response: Value = client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .and_then(reqwest::blocking::Response::json)
        .map_err(|err| format!("HoYoPlay {method} 请求失败：{}", err.without_url()))?;
    if response["retcode"].as_i64() != Some(0) {
        return Err(format!(
            "HoYoPlay {method} 返回错误 {} {}",
            response["retcode"],
            response["message"].as_str().unwrap_or("")
        ));
    }
    response
        .get("data")
        .filter(|data| data.is_object())
        .cloned()
        .ok_or_else(|| format!("HoYoPlay {method} 响应缺少 data"))
}

pub fn string<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    value[field]
        .as_str()
        .ok_or_else(|| format!("HoYoPlay 响应缺少 {field}"))
}

pub fn number(value: &Value, field: &str) -> Result<u64, String> {
    value[field]
        .as_u64()
        .or_else(|| value[field].as_str()?.parse().ok())
        .ok_or_else(|| format!("HoYoPlay 响应的 {field} 无效"))
}

pub fn md5_valid(hash: &str) -> bool {
    hash.len() == 32 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn hash_reader(
    mut reader: impl Read,
    mut check: impl FnMut() -> Result<(), String>,
) -> Result<String, String> {
    let mut hash = md5::Context::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        check()?;
        let n = reader
            .read(&mut buffer)
            .map_err(|err| format!("读取文件校验失败：{err}"))?;
        if n == 0 {
            break;
        }
        hash.consume(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn file_hash(path: &Path, check: impl FnMut() -> Result<(), String>) -> Result<String, String> {
    hash_reader(
        File::open(path).map_err(|err| format!("无法打开 {}：{err}", path.display()))?,
        check,
    )
}

pub fn download(
    client: &Client,
    url: &str,
    size: u64,
    mut write: impl Write,
    mut chunk_received: impl FnMut(u64) -> Result<(), String>,
) -> Result<String, String> {
    chunk_received(0)?;
    let mut input = client
        .get(url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|err| format!("HoYoPlay 下载失败：{}", err.without_url()))?;
    if input.content_length().is_some_and(|length| length != size) {
        return Err("下载响应的长度与清单不符".into());
    }
    let mut count = 0;
    let mut buffer = vec![0; 256 * 1024];
    let mut hash = md5::Context::new();
    loop {
        let length = input
            .read(&mut buffer)
            .map_err(|err| format!("下载读取失败：{err}"))?;
        if length == 0 {
            break;
        }
        let bytes = &buffer[..length];
        count += length as u64;
        if count > size {
            return Err("下载超出发布清单中的大小".into());
        }
        chunk_received(length as u64)?;
        hash.consume(bytes);
        write
            .write_all(bytes)
            .map_err(|err| format!("写入下载文件失败：{err}"))?;
    }
    if count != size {
        return Err("实际下载大小与清单不符".into());
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn sdk_archive(
    client: &Client,
    channel: Channel,
    cache: &Path,
    check: impl Fn() -> Result<(), String>,
) -> Result<Option<PathBuf>, String> {
    let data = channel.hyp(client, "getGameChannelSDKs", true)?;
    let Some(entry) = channel.game_entry(&data, "game_channel_sdks")? else {
        return if channel == Channel::Bilibili {
            Err("HoYoPlay 未提供 B 服渠道 SDK".into())
        } else {
            Ok(None)
        };
    };
    let package = &entry["channel_sdk_pkg"];
    let expected = string(package, "md5")?;
    let size = number(package, "size")?;
    let url = string(package, "url")?;
    if !md5_valid(expected) || !(1..=2_000_000_000).contains(&size) {
        return Err("渠道 SDK 元数据校验失败".into());
    }
    fs::create_dir_all(cache).map_err(|err| format!("无法创建 SDK 缓存目录：{err}"))?;
    let path = cache.join(format!("sdk-{}.zip", expected.to_ascii_lowercase()));
    if path.metadata().is_ok_and(|meta| meta.len() == size)
        && file_hash(&path, &check)?.eq_ignore_ascii_case(expected)
    {
        return Ok(Some(path));
    }
    let mut temp = tempfile::NamedTempFile::new_in(cache)
        .map_err(|err| format!("无法创建 SDK 下载文件：{err}"))?;
    let hash = download(client, url, size, temp.as_file_mut(), |_| check())?;
    if !hash.eq_ignore_ascii_case(expected) {
        return Err("渠道 SDK MD5 不匹配".into());
    }
    temp.as_file()
        .sync_all()
        .map_err(|err| format!("无法保存 SDK：{err}"))?;
    temp.persist(&path)
        .map_err(|err| format!("无法提交 SDK 缓存：{err}"))?;
    Ok(Some(path))
}

pub fn sdk_paths(
    archive_path: &Path,
    mut extract: impl FnMut(&Path, &mut dyn Read) -> Result<(), String>,
) -> Result<(), String> {
    let file = File::open(archive_path).map_err(|err| format!("无法打开渠道 SDK：{err}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|err| format!("渠道 SDK ZIP 无效：{err}"))?;
    let mut total = 0u64;
    for index in 0..zip.len() {
        let mut file = zip
            .by_index(index)
            .map_err(|err| format!("无法读取渠道 SDK 条目：{err}"))?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .name()
            .map_err(|err| format!("渠道 SDK 文件名无效：{err}"))?;
        let relative = PathBuf::from(name.replace('/', "\\"));
        if !safe_relative(&relative) || file.is_symlink() || name.eq_ignore_ascii_case("config.ini")
        {
            return Err(format!("渠道 SDK 包含无效路径：{name}"));
        }
        total = total.saturating_add(file.size());
        if total > 2_000_000_000 {
            return Err("渠道 SDK 解压大小超出限制".into());
        }
        extract(&relative, &mut file)?;
    }
    Ok(())
}

pub fn stage_sdk(
    tx: &mut Transaction,
    path: &Path,
    check: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    sdk_paths(path, |relative, input| {
        check()?;
        let output = tx.stage(relative)?;
        let mut file =
            File::create(&output).map_err(|err| format!("无法暂存渠道 SDK 文件：{err}"))?;
        std::io::copy(input, &mut file).map_err(|err| format!("解压渠道 SDK 失败：{err}"))?;
        file.sync_all()
            .map_err(|err| format!("无法保存渠道 SDK：{err}"))?;
        tx.register(relative, true, false)
    })
}

pub fn deprecated(client: &Client, target: Channel) -> Result<Vec<PathBuf>, String> {
    let data = target.hyp(client, "getGameDeprecatedFileConfigs", true)?;
    let Some(entry) = target.game_entry(&data, "deprecated_file_configs")? else {
        return Ok(Vec::new());
    };
    let files = entry["deprecated_files"]
        .as_array()
        .ok_or("HoYoPlay 响应缺少 deprecated_files")?;
    files
        .iter()
        .map(|file| string(file, "name").map(|name| PathBuf::from(name.replace('/', "\\"))))
        .collect()
}

pub fn replaced_ini(
    before: &[u8],
    target: Channel,
    version: &str,
    cross_region: bool,
) -> Result<Vec<u8>, String> {
    let ini = IniText::decode(before)?;
    let newline = if ini.text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let (channel, sub, cps) = target.codes();
    let standard = [
        ("channel", channel),
        ("sub_channel", sub),
        ("cps", cps),
        ("game_version", version),
    ];
    let mut fields = BTreeMap::new();
    let mut output = String::new();
    let mut lines = Vec::new();
    let mut general = false;
    let mut general_position = None;
    for line in ini.text.split_inclusive('\n') {
        if let Some(name) = ini::section(line) {
            general = name.eq_ignore_ascii_case("general");
            if general {
                general_position.get_or_insert(output.len());
                continue;
            }
        }
        if general {
            let Some((key, _)) = ini::assignment(line) else {
                lines.push(line.trim_end_matches(['\r', '\n']));
                continue;
            };
            let key = key.to_ascii_lowercase();
            if standard.iter().any(|(name, _)| *name == key)
                || cross_region
                    && ["uapc", "wpf_version", "downloading_mode"].contains(&key.as_str())
            {
                continue;
            }
            if let Some(index) = fields.insert(key, lines.len()) {
                lines[index] = "";
            }
            lines.push(line.trim_end_matches(['\r', '\n']));
        } else {
            output.push_str(line);
        }
    }
    let mut block = format!("[General]{newline}");
    for (name, value) in standard {
        block.push_str(&format!("{name}={value}{newline}"));
    }
    for line in lines {
        block.push_str(line);
        block.push_str(newline);
    }
    output.insert_str(general_position.unwrap_or(0), &block);
    ini.encode(&output)
}

pub fn stage_ini(
    tx: &mut Transaction,
    before: &[u8],
    target: Channel,
    version: &str,
    cross_region: bool,
) -> Result<(), String> {
    let relative = Path::new("config.ini");
    let data = replaced_ini(before, target, version, cross_region)?;
    let staged = tx.stage(relative)?;
    let mut file = File::create(staged).map_err(|err| format!("无法暂存 config.ini：{err}"))?;
    file.write_all(&data)
        .and_then(|()| file.sync_all())
        .map_err(|err| format!("无法保存 config.ini：{err}"))?;
    tx.register(relative, true, true)
}

pub fn stage_channel_files(
    tx: &mut Transaction,
    client: &Client,
    source: Channel,
    target: Channel,
    cache: &Path,
    already_used: impl Fn(&Path) -> bool,
    check: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let target_sdk = sdk_archive(client, target, cache, &check)?;
    if let Some(path) = target_sdk {
        stage_sdk(tx, &path, &check)?;
    }
    let mut obsolete = deprecated(client, target)?;
    if source == Channel::Bilibili && target != Channel::Bilibili {
        let archive = sdk_archive(client, source, cache, &check)?
            .ok_or("无法确认 B 服旧渠道 SDK 中的文件")?;
        sdk_paths(&archive, |relative, _| {
            obsolete.push(relative.to_path_buf());
            Ok(())
        })?;
        obsolete.push(PathBuf::from("sdk_pkg_version"));
        obsolete.push(PathBuf::from(format!(
            "{}\\Plugins\\PCGameSDK.dll",
            source.data_dir()
        )));
    }
    let mut dedup = std::collections::HashSet::new();
    for relative in obsolete {
        check()?;
        let key = relative.to_string_lossy().to_lowercase();
        if dedup.insert(key) && !tx.registered(&relative) && !already_used(&relative) {
            tx.register(&relative, false, false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_switch_normalizes_channel_fields_and_preserves_other_sections() {
        let input = b"\xef\xbb\xbf[General]\r\ngame_version=7.0.0\r\ncps=mihoyo\r\n[General]\r\ngame_version=7.2.0\r\nkeep=yes\r\n[Other]\r\nexample=4\r\n";
        let output = replaced_ini(input, Channel::Bilibili, "7.2.0", false).unwrap();
        assert_eq!(output, b"\xef\xbb\xbf[General]\r\nchannel=14\r\nsub_channel=0\r\ncps=bilibili\r\ngame_version=7.2.0\r\nkeep=yes\r\n[Other]\r\nexample=4\r\n");
    }
}
