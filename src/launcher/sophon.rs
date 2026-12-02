use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use prost::Message;
use reqwest::blocking::Client;
use serde_json::Value;

use super::hoyoplay::{self, Channel, md5_valid, number, string};
use super::plugins::{checked_join, safe_relative};
use super::server::ServerJob;
use super::transaction::Transaction;

// Wire field numbers are shared with HoYoPlay's Sophon manifests.
#[derive(Clone, PartialEq, Message)]
struct Manifest {
    #[prost(message, repeated, tag = "1")]
    assets: Vec<Asset>,
}

#[derive(Clone, PartialEq, Message)]
struct Asset {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(message, repeated, tag = "2")]
    chunks: Vec<Chunk>,
    #[prost(int32, tag = "3")]
    kind: i32,
    #[prost(uint64, tag = "4")]
    size: u64,
    #[prost(string, tag = "5")]
    hash: String,
}

#[derive(Clone, PartialEq, Message)]
struct Chunk {
    #[prost(string, tag = "1")]
    name: String,
    #[prost(string, tag = "2")]
    hash: String,
    #[prost(uint64, tag = "3")]
    offset: u64,
    #[prost(uint64, tag = "4")]
    compressed: u64,
    #[prost(uint64, tag = "5")]
    size: u64,
}

struct Transfer {
    base: String,
    suffix: String,
    zipped: bool,
}

impl Transfer {
    fn parse(value: &Value) -> Result<Arc<Self>, String> {
        let zipped = match number(value, "compression")? {
            0 => false,
            1 => true,
            _ => return Err("Sophon 使用了未知压缩格式".into()),
        };
        if number(value, "encryption")? != 0 {
            return Err("Sophon 清单要求不支持的加密格式".into());
        }
        let base = string(value, "url_prefix")?
            .trim_end_matches('/')
            .to_string();
        if !base.starts_with("https://") {
            return Err("Sophon CDN 必须使用 HTTPS".into());
        }
        Ok(Arc::new(Self {
            base,
            suffix: value["url_suffix"].as_str().unwrap_or_default().into(),
            zipped,
        }))
    }

    fn url(&self, name: &str) -> Result<String, String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            || matches!(name, "." | "..")
        {
            return Err("Sophon 清单中的对象名无效".into());
        }
        Ok(format!("{}/{}{}", self.base, name, self.suffix))
    }
}

fn uncompress(data: Vec<u8>, expected: u64, zipped: bool) -> Result<Vec<u8>, String> {
    let bytes = if zipped {
        let mut result = Vec::new();
        let mut decoder = zstd::stream::read::Decoder::new(&data[..])
            .map_err(|err| format!("Sophon zstd 解压失败：{err}"))?;
        decoder.window_log_max(29).map_err(|err| err.to_string())?;
        decoder
            .take(expected + 1)
            .read_to_end(&mut result)
            .map_err(|err| format!("Sophon zstd 解压失败：{err}"))?;
        result
    } else {
        data
    };
    if bytes.len() as u64 != expected {
        return Err("Sophon 解压后的大小与清单不符".into());
    }
    Ok(bytes)
}

fn matches_hash(bytes: &[u8], hash: &str) -> bool {
    format!("{:x}", md5::compute(bytes)).eq_ignore_ascii_case(hash)
}

struct Resource {
    relative: PathBuf,
    asset: Asset,
    transfer: Arc<Transfer>,
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn validate(asset: &mut Asset) -> Result<(), String> {
    let invalid = || format!("Sophon 文件清单无效：{}", asset.name);
    if !md5_valid(&asset.hash) {
        return Err(invalid());
    }
    asset.chunks.sort_by_key(|chunk| chunk.offset);
    let mut end: u64 = 0;
    for chunk in &asset.chunks {
        if chunk.offset != end
            || !md5_valid(&chunk.hash)
            || !(1..=64 * 1024 * 1024).contains(&chunk.size)
            || !(1..=64 * 1024 * 1024).contains(&chunk.compressed)
        {
            return Err(invalid());
        }
        end = end.checked_add(chunk.size).ok_or_else(invalid)?;
    }
    if end != asset.size {
        return Err(invalid());
    }
    Ok(())
}

fn manifests(
    client: &Client,
    channel: Channel,
    root: &Path,
    version: &str,
    job: &ServerJob,
) -> Result<HashMap<String, Arc<Resource>>, String> {
    job.check()?;
    let branch = channel.branch(client)?;
    let build = channel.build(client, &branch, version)?;
    let entries = build["manifests"]
        .as_array()
        .ok_or("getBuild 响应缺少 manifests")?;
    let languages = [
        ("zh-cn", "Chinese"),
        ("en-us", "English"),
        ("ja-jp", "Japanese"),
        ("ko-kr", "Korean"),
    ];
    let required = std::iter::once("game")
        .chain(languages.into_iter().filter_map(|(field, voice)| {
            root.join(format!("Audio_{voice}_pkg_version"))
                .is_file()
                .then_some(field)
        }))
        .collect::<Vec<_>>();
    let mut resources = HashMap::<String, Arc<Resource>>::new();
    for category in required {
        job.check()?;
        let entry = entries
            .iter()
            .find(|entry| entry["matching_field"] == category)
            .ok_or_else(|| format!("渠道版本 {version} 未提供 Sophon 清单 {category}"))?;
        let manifest = &entry["manifest"];
        let transfer = Transfer::parse(&entry["manifest_download"])?;
        let size = number(manifest, "compressed_size")?;
        let uncompressed = number(manifest, "uncompressed_size")?;
        let hash = string(manifest, "checksum")?;
        if size > 128 * 1024 * 1024 || uncompressed > 128 * 1024 * 1024 || !md5_valid(hash) {
            return Err("Sophon 清单大小或 MD5 字段无效".into());
        }
        let url = transfer.url(string(manifest, "id")?)?;
        let mut bytes = Vec::new();
        hoyoplay::download(client, &url, size, &mut bytes, |_| job.check())?;
        let bytes = uncompress(bytes, uncompressed, transfer.zipped)?;
        if !matches_hash(&bytes, hash) {
            return Err("Sophon 清单 MD5 不匹配".into());
        }
        let manifest = Manifest::decode(&bytes[..])
            .map_err(|err| format!("无法解析 Sophon Protobuf：{err}"))?;
        let transfer = Transfer::parse(&entry["chunk_download"])?;
        for mut asset in manifest.assets {
            if asset.kind != 0 {
                continue;
            }
            let relative = PathBuf::from(asset.name.replace('/', "\\"));
            if !safe_relative(&relative) || path_key(&relative) == "config.ini" {
                return Err(format!("Sophon 文件路径无效：{}", asset.name));
            }
            validate(&mut asset)?;
            let key = path_key(&relative);
            if let Some(previous) = resources.get(&key) {
                if previous.asset.hash != asset.hash {
                    return Err(format!(
                        "多个 Sophon 清单对同一文件给出不同的内容：{}",
                        asset.name
                    ));
                }
            } else {
                resources.insert(
                    key,
                    Arc::new(Resource {
                        relative,
                        asset,
                        transfer: transfer.clone(),
                    }),
                );
            }
        }
    }
    if !resources.contains_key(&channel.executable().to_ascii_lowercase()) {
        return Err("Sophon 清单缺少目标端游戏可执行文件".into());
    }
    Ok(resources)
}

struct LocalAsset {
    path: PathBuf,
    resource: Arc<Resource>,
}

struct PlannedFile {
    target: Arc<Resource>,
    local: Option<LocalAsset>,
    whole: bool,
    offsets: Vec<Option<u64>>,
}

pub struct Plan {
    files: Vec<PlannedFile>,
    removals: Vec<PathBuf>,
    target_paths: HashSet<String>,
    pub download_bytes: u64,
    pub total_chunks: u64,
    pub stage_bytes: u64,
}

fn corresponding_path(relative: &Path, source: Channel, target: Channel) -> PathBuf {
    if relative == Path::new(target.executable()) {
        PathBuf::from(source.executable())
    } else if let Ok(rest) = relative.strip_prefix(target.data_dir()) {
        Path::new(source.data_dir()).join(rest)
    } else {
        relative.to_path_buf()
    }
}

pub fn plan(
    root: &Path,
    source: Channel,
    target: Channel,
    version: &str,
    job: &ServerJob,
) -> Result<Plan, String> {
    let client = hoyoplay::client()?;
    let (previous, desired) = std::thread::scope(|scope| {
        let source_job = scope.spawn(|| manifests(&client, source, root, version, job));
        let desired = manifests(&client, target, root, version, job);
        let source = source_job
            .join()
            .map_err(|_| "源端清单读取异常".to_string())?;
        Ok::<_, String>((source?, desired?))
    })?;
    job.phase("planning");
    let target_paths = desired.keys().cloned().collect::<HashSet<_>>();
    let mut plan = Plan {
        files: Vec::with_capacity(desired.len()),
        removals: Vec::new(),
        target_paths,
        download_bytes: 0,
        total_chunks: 0,
        stage_bytes: 0,
    };
    for (key, resource) in desired {
        job.check()?;
        let _ = checked_join(root, &resource.relative)?;
        let mapped = path_key(&corresponding_path(&resource.relative, source, target));
        let mut local = None;
        for previous in [previous.get(&mapped), previous.get(&key)]
            .into_iter()
            .flatten()
        {
            let path = checked_join(root, &previous.relative)?;
            if path
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() == previous.asset.size)
            {
                local = Some(LocalAsset {
                    path,
                    resource: previous.clone(),
                });
                break;
            }
        }
        let whole = local.as_ref().is_some_and(|local| {
            local
                .resource
                .asset
                .hash
                .eq_ignore_ascii_case(&resource.asset.hash)
        });
        let reusable = local.as_ref().map(|local| {
            local
                .resource
                .asset
                .chunks
                .iter()
                .map(|chunk| ((chunk.hash.as_str(), chunk.size), chunk.offset))
                .collect::<HashMap<_, _>>()
        });
        let offsets = resource
            .asset
            .chunks
            .iter()
            .map(|chunk| {
                if whole {
                    return Some(chunk.offset);
                }
                let offset = reusable
                    .as_ref()
                    .and_then(|map| map.get(&(chunk.hash.as_str(), chunk.size)))
                    .copied();
                if offset.is_none() {
                    plan.download_bytes += chunk.compressed;
                }
                offset
            })
            .collect();
        if !whole {
            plan.stage_bytes += resource.asset.size;
        }
        plan.total_chunks += resource.asset.chunks.len() as u64;
        plan.files.push(PlannedFile {
            target: resource,
            whole,
            local,
            offsets,
        });
    }
    plan.removals
        .extend(previous.into_iter().filter_map(|(key, resource)| {
            (!plan.target_paths.contains(&key)).then(|| resource.relative.clone())
        }));
    plan.files
        .sort_by_key(|file| std::cmp::Reverse(file.target.asset.size));
    plan.removals.sort();
    Ok(plan)
}

fn local_chunk(file: &mut File, offset: u64, chunk: &Chunk) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut data = vec![0; chunk.size as usize];
    file.read_exact(&mut data).ok()?;
    matches_hash(&data, &chunk.hash).then_some(data)
}

fn fetch_chunk(
    client: &Client,
    transfer: &Transfer,
    chunk: &Chunk,
    job: &ServerJob,
) -> Result<Vec<u8>, String> {
    let url = transfer.url(&chunk.name)?;
    let mut error = String::new();
    for _ in 0..3 {
        job.check()?;
        let mut compressed = Vec::with_capacity(chunk.compressed as usize);
        let result = hoyoplay::download(client, &url, chunk.compressed, &mut compressed, |count| {
            job.check()?;
            job.advance(count, 0);
            Ok(())
        })
        .and_then(|_| uncompress(compressed, chunk.size, transfer.zipped));
        match result {
            Ok(data) if matches_hash(&data, &chunk.hash) => return Ok(data),
            Ok(_) => error = "Sophon 下载块 MD5 不匹配".into(),
            Err(err) => error = err,
        }
    }
    Err(error)
}

fn stage_file(
    client: &Client,
    file: &PlannedFile,
    staged: &Path,
    job: &ServerJob,
) -> Result<bool, String> {
    job.check()?;
    if file.whole
        && let Some(local) = &file.local
    {
        let hash = hoyoplay::file_hash(&local.path, || job.check());
        if hash.is_ok_and(|hash| hash.eq_ignore_ascii_case(&file.target.asset.hash)) {
            let already_present =
                path_key(&file.target.relative) == path_key(&local.resource.relative);
            if !already_present {
                if fs::hard_link(&local.path, staged).is_err() {
                    let mut input = File::open(&local.path).map_err(|err| err.to_string())?;
                    let mut output = File::create(staged).map_err(|err| err.to_string())?;
                    let mut buffer = vec![0; 1024 * 1024];
                    loop {
                        job.check()?;
                        let size = input.read(&mut buffer).map_err(|err| err.to_string())?;
                        if size == 0 {
                            break;
                        }
                        output
                            .write_all(&buffer[..size])
                            .map_err(|err| err.to_string())?;
                    }
                    output.sync_all().map_err(|err| err.to_string())?;
                }
            }
            job.advance(0, file.target.asset.chunks.len() as u64);
            return Ok(!already_present);
        }
    }
    job.check()?;
    let mut local = file
        .local
        .as_ref()
        .and_then(|local| File::open(&local.path).ok());
    let mut output = File::create(staged)
        .map_err(|err| format!("无法暂存 {}：{err}", file.target.asset.name))?;
    let mut hash = md5::Context::new();
    for (chunk, offset) in file.target.asset.chunks.iter().zip(&file.offsets) {
        job.check()?;
        let data = match offset.and_then(|offset| local_chunk(local.as_mut()?, offset, chunk)) {
            Some(data) => data,
            None => {
                if offset.is_some() {
                    job.add_download_estimate(chunk.compressed);
                }
                fetch_chunk(client, &file.target.transfer, chunk, job)?
            }
        };
        output
            .write_all(&data)
            .map_err(|err| format!("写入 Sophon 文件失败：{err}"))?;
        hash.consume(&data);
        job.advance(0, 1);
    }
    if !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&file.target.asset.hash) {
        return Err(format!(
            "Sophon 重组后文件 MD5 不匹配：{}",
            file.target.asset.name
        ));
    }
    output
        .sync_all()
        .map_err(|err| format!("保存 Sophon 文件失败：{err}"))?;
    Ok(true)
}

impl Plan {
    pub fn contains(&self, relative: &Path) -> bool {
        self.target_paths.contains(&path_key(relative))
    }

    #[cfg(test)]
    pub fn smoke_stage_one(&self, job: &ServerJob) -> Result<(), String> {
        let file = self
            .files
            .iter()
            .filter(|file| file.offsets.iter().any(Option::is_none))
            .min_by_key(|file| file.target.asset.size)
            .ok_or("没有需要下载块的实测文件")?;
        let dir = tempfile::tempdir().map_err(|err| err.to_string())?;
        let path = dir.path().join("asset.bin");
        assert!(stage_file(&hoyoplay::client()?, file, &path, job)?);
        assert_eq!(
            path.metadata().map_err(|err| err.to_string())?.len(),
            file.target.asset.size
        );
        assert!(
            hoyoplay::file_hash(&path, || job.check())?
                .eq_ignore_ascii_case(&file.target.asset.hash)
        );
        Ok(())
    }

    pub fn stage(
        &self,
        tx: &mut Transaction,
        client: &Client,
        job: &ServerJob,
    ) -> Result<(), String> {
        let staging = self
            .files
            .iter()
            .map(|file| tx.stage(&file.target.relative))
            .collect::<Result<Vec<_>, _>>()?;
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let results = std::thread::scope(|scope| {
            let handles = (0..self.files.len().min(6))
                .map(|_| {
                    scope.spawn(|| {
                        let mut installed = Vec::new();
                        while !failed.load(Ordering::Relaxed) {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            let Some(file) = self.files.get(index) else {
                                break;
                            };
                            match stage_file(client, file, &staging[index], job) {
                                Ok(true) => installed.push(index),
                                Ok(false) => {}
                                Err(err) => {
                                    failed.store(true, Ordering::Relaxed);
                                    return Err(format!("{}：{err}", file.target.asset.name));
                                }
                            }
                        }
                        Ok(installed)
                    })
                })
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .map_err(|_| "Sophon 下载线程异常".to_string())?
                })
                .collect::<Result<Vec<_>, _>>()
        })?;
        job.check()?;
        for index in results.into_iter().flatten() {
            tx.register(&self.files[index].target.relative, true, false)?;
        }
        for relative in &self.removals {
            tx.register(relative, false, false)?;
        }
        Ok(())
    }
}
