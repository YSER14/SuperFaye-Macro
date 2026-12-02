use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use super::{
    config::LauncherConfigStore,
    game,
    hoyoplay::{self, Channel},
    plugins::checked_join,
    sophon,
    transaction::{self, Transaction},
    win,
};

const CANCELED: &str = "切服操作已取消";

pub struct Request {
    root: PathBuf,
    source: Channel,
    target: Channel,
    version: String,
    before: Vec<u8>,
    custom: String,
}

impl Request {
    pub fn new(root: &Path, custom: &str, target: Channel) -> Result<Self, String> {
        if !root.is_dir() {
            return Err("请先配置游戏目录".into());
        }
        let root = std::path::absolute(root).map_err(|err| format!("游戏路径无效：{err}"))?;
        if transaction::pending(&root) {
            return Err("检测到未清理的切服事务，请先恢复".into());
        }
        let client = game::inspect(&root, custom);
        let source = Channel::from_id(client.server.ok_or("无法识别当前客户端渠道")?)?;
        if target == source {
            return Err("当前客户端已经是目标服务器".into());
        }
        if !root.join(source.executable()).is_file() {
            return Err("当前客户端缺少标准游戏可执行文件".into());
        }
        let version = client.game_version.ok_or("游戏 config.ini 缺少有效版本")?;
        ensure_stopped(&root, custom)?;
        let before = std::fs::read(checked_join(&root, Path::new("config.ini"))?)
            .map_err(|err| format!("无法读取 config.ini：{err}"))?;
        Ok(Self {
            root,
            version,
            source,
            target,
            before,
            custom: custom.into(),
        })
    }

    fn cross(&self) -> bool {
        (self.source == Channel::Global) != (self.target == Channel::Global)
    }

    fn pre_commit(&self) -> Result<(), String> {
        ensure_stopped(&self.root, &self.custom)?;
        let current = std::fs::read(checked_join(&self.root, Path::new("config.ini"))?)
            .map_err(|err| format!("无法重新检查 config.ini：{err}"))?;
        if current != self.before {
            return Err("游戏 config.ini 在准备期间发生变化，请刷新后重试".into());
        }
        Ok(())
    }
}

fn ensure_stopped(root: &Path, custom: &str) -> Result<(), String> {
    let path = (!custom.is_empty()).then(|| root.join(custom));
    let running =
        win::game_processes(path.as_deref()).map_err(|err| format!("无法读取游戏进程：{err}"))?;
    if !running.is_empty() {
        return Err("请先关闭 YuanShen.exe / GenshinImpact.exe 后再操作".into());
    }
    Ok(())
}

#[derive(Clone, Default, Serialize)]
struct Progress {
    phase: &'static str,
    source: Option<&'static str>,
    target: Option<&'static str>,
    version: Option<String>,
    estimate_bytes: u64,
    stage_bytes: u64,
    downloaded_bytes: u64,
    total_chunks: u64,
    completed_chunks: u64,
    bytes_per_second: u64,
    cancel_requested: bool,
    message: Option<String>,
}

struct Ready {
    request: Request,
    plan: sophon::Plan,
}

enum Outcome {
    Planned,
    Completed(Option<String>),
}

#[derive(Default)]
struct State {
    progress: Progress,
    ready: Option<Ready>,
    download_started: Option<Instant>,
}

#[derive(Default)]
pub struct ServerJob {
    state: Mutex<State>,
    canceled: AtomicBool,
}

fn busy(phase: &str) -> bool {
    matches!(
        phase,
        "manifest" | "planning" | "ready" | "downloading" | "sdk" | "committing" | "finalizing"
    )
}

impl ServerJob {
    pub fn busy(&self) -> bool {
        busy(self.state.lock().progress.phase)
    }

    pub fn status(&self) -> Value {
        let state = self.state.lock();
        let mut progress = state.progress.clone();
        if progress.phase.is_empty() {
            progress.phase = "idle";
        }
        if progress.phase == "downloading"
            && let Some(started) = state.download_started
        {
            progress.bytes_per_second = (progress.downloaded_bytes as f64
                / started.elapsed().as_secs_f64().max(0.1))
                as u64;
        }
        serde_json::to_value(progress).unwrap_or_default()
    }

    pub fn check(&self) -> Result<(), String> {
        if self.canceled.load(Ordering::Relaxed) {
            Err(CANCELED.into())
        } else {
            Ok(())
        }
    }

    pub fn phase(&self, phase: &'static str) {
        self.state.lock().progress.phase = phase;
    }

    pub fn advance(&self, bytes: u64, chunks: u64) {
        let mut state = self.state.lock();
        state.progress.downloaded_bytes += bytes;
        state.progress.completed_chunks += chunks;
    }

    pub fn add_download_estimate(&self, bytes: u64) {
        self.state.lock().progress.estimate_bytes += bytes;
    }

    pub fn cancel(&self) -> Result<(), String> {
        let mut state = self.state.lock();
        if !busy(state.progress.phase) || state.progress.phase == "finalizing" {
            return Err("当前没有可取消的切服任务".into());
        }
        self.canceled.store(true, Ordering::Relaxed);
        if state.ready.take().is_some() {
            state.progress.phase = "canceled";
            state.progress.message = Some(CANCELED.into());
        } else {
            state.progress.cancel_requested = true;
        }
        Ok(())
    }

    fn before_finish(&self) -> Result<(), String> {
        let mut state = self.state.lock();
        self.check()?;
        state.progress.phase = "finalizing";
        Ok(())
    }

    fn finish(&self, result: Result<Option<String>, String>) {
        let mut state = self.state.lock();
        match result {
            Ok(message) => {
                state.progress.phase = "completed";
                state.progress.message = message;
            }
            Err(error) => {
                state.progress.phase = if error.ends_with(CANCELED) {
                    "canceled"
                } else {
                    "failed"
                };
                state.progress.message = Some(error);
            }
        }
        state.progress.cancel_requested = false;
    }

    fn spawn(
        self: &Arc<Self>,
        task: impl FnOnce(&ServerJob) -> Result<Outcome, String> + Send + 'static,
    ) -> Result<(), String> {
        let job = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("LauncherServerChange".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(&job)))
                    .unwrap_or_else(|_| Err("切服工作线程异常，请检查事务状态".into()));
                match result {
                    Ok(Outcome::Planned) => {}
                    Ok(Outcome::Completed(message)) => job.finish(Ok(message)),
                    Err(error) => job.finish(Err(error)),
                }
            });
        if let Err(err) = spawned {
            let error = format!("无法启动切服工作线程：{err}");
            self.finish(Err(error.clone()));
            return Err(error);
        }
        Ok(())
    }

    pub fn start(
        self: &Arc<Self>,
        request: Request,
        cache: PathBuf,
        operation: Arc<Mutex<()>>,
    ) -> Result<(), String> {
        let cross = request.cross();
        {
            let mut state = self.state.lock();
            if busy(state.progress.phase) {
                return Err("已有切服任务".into());
            }
            self.canceled.store(false, Ordering::Relaxed);
            state.download_started = None;
            state.progress = Progress {
                phase: if cross { "manifest" } else { "sdk" },
                source: Some(request.source.id()),
                target: Some(request.target.id()),
                version: Some(request.version.clone()),
                ..Progress::default()
            };
        }
        self.spawn(move |job| {
            let _guard = operation.lock();
            job.check()?;
            if cross {
                let plan = sophon::plan(
                    &request.root,
                    request.source,
                    request.target,
                    &request.version,
                    job,
                )?;
                let mut state = job.state.lock();
                job.check()?;
                state.progress.estimate_bytes = plan.download_bytes;
                state.progress.total_chunks = plan.total_chunks;
                state.progress.stage_bytes = plan.stage_bytes;
                state.progress.phase = "ready";
                state.ready = Some(Ready { request, plan });
                return Ok(Outcome::Planned);
            }
            execute(job, request, None, &cache)?;
            Ok(Outcome::Completed(None))
        })
    }

    pub fn apply(
        self: &Arc<Self>,
        cache: PathBuf,
        operation: Arc<Mutex<()>>,
        config: Arc<LauncherConfigStore>,
    ) -> Result<(), String> {
        let ready = {
            let mut state = self.state.lock();
            let ready = state.ready.take().ok_or("请先完成跨端转换预估")?;
            state.progress.phase = "downloading";
            state.download_started = Some(Instant::now());
            ready
        };
        self.spawn(move |job| {
            let _guard = operation.lock();
            let reset_executable = !ready.request.custom.is_empty();
            execute(job, ready.request, Some(ready.plan), &cache)?;
            if reset_executable
                && let Err(err) = config.apply_patch(&serde_json::json!({ "custom_game_exe": "" }))
            {
                return Ok(Outcome::Completed(Some(format!(
                    "转换已完成。自定义可执行文件设置保存失败：{err}"
                ))));
            }
            Ok(Outcome::Completed(None))
        })
    }
}

fn execute(
    job: &ServerJob,
    request: Request,
    plan: Option<sophon::Plan>,
    cache: &Path,
) -> Result<(), String> {
    job.check()?;
    request.pre_commit()?;
    let client = hoyoplay::client()?;
    if let Some(plan) = &plan {
        let available = win::available_bytes(&request.root)?;
        if available < plan.stage_bytes {
            return Err(format!(
                "游戏磁盘剩余空间不足：需要约 {:.2} GiB，当前可用 {:.2} GiB",
                plan.stage_bytes as f64 / 1024_f64.powi(3),
                available as f64 / 1024_f64.powi(3)
            ));
        }
    } else {
        let branch = request.target.branch(&client)?;
        if hoyoplay::string(&branch, "tag")? != request.version {
            return Err(format!(
                "当前客户端为 {}，HoYoPlay 提供的目标渠道版本为 {}，请先更新游戏",
                request.version, branch["tag"]
            ));
        }
    }
    let mut tx = Transaction::new(&request.root)?;
    if let Some(plan) = &plan {
        plan.stage(&mut tx, &client, job)?;
    }
    job.phase("sdk");
    hoyoplay::stage_channel_files(
        &mut tx,
        &client,
        request.source,
        request.target,
        cache,
        |relative| plan.as_ref().is_some_and(|plan| plan.contains(relative)),
        || job.check(),
    )?;
    hoyoplay::stage_ini(
        &mut tx,
        &request.before,
        request.target,
        &request.version,
        request.cross(),
    )?;
    job.phase("committing");
    tx.commit(
        || request.pre_commit(),
        || job.check(),
        || job.before_finish(),
    )
}

pub fn recover(root: &Path, custom: &str) -> Result<(), String> {
    if !root.is_dir() {
        return Err("请先配置游戏目录".into());
    }
    ensure_stopped(root, custom)?;
    transaction::recover(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "downloads the official SDK and stages it in a temporary game directory"]
    fn launcher_live_cn_channel_round_trip() {
        let client = hoyoplay::client().unwrap();
        let branch = Channel::Official.branch(&client).unwrap();
        let version = hoyoplay::string(&branch, "tag").unwrap();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("game");
        let cache = temp.path().join("server_cache");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join(game::CN_EXE), b"fixture").unwrap();
        std::fs::write(root.join("config.ini"), format!(
            "[General]\r\nchannel=1\r\nsub_channel=1\r\ncps=mihoyo\r\ngame_version=7.0.0\r\n[General]\r\ngame_version={version}\r\n[Local]\r\nkeep=1\r\n"
        )).unwrap();
        let job = ServerJob::default();
        execute(
            &job,
            Request::new(&root, "", Channel::Bilibili).unwrap(),
            None,
            &cache,
        )
        .unwrap();
        let sdk_path = root.join("YuanShen_Data/Plugins/PCGameSDK.dll");
        assert!(sdk_path.is_file());
        assert!(root.join("sdk_pkg_version").is_file());
        let bilibili = game::inspect(&root, "");
        assert_eq!(bilibili.server, Some("bilibili"));
        assert_eq!(bilibili.general_sections, 1);
        execute(
            &job,
            Request::new(&root, "", Channel::Official).unwrap(),
            None,
            &cache,
        )
        .unwrap();
        assert_eq!(game::inspect(&root, "").server, Some("cn_official"));
        assert!(!sdk_path.exists());
        assert!(!root.join("sdk_pkg_version").exists());
        assert!(
            std::fs::read_to_string(root.join("config.ini"))
                .unwrap()
                .contains("[Local]\r\nkeep=1")
        );
        assert!(!transaction::pending(&root));
    }

    #[test]
    #[ignore = "retrieves live Sophon manifests and only reads the installed game"]
    fn launcher_live_sophon_plan() {
        let installed = game::scan("")
            .into_iter()
            .find(|(_, client)| client.server == Some("cn_official"))
            .expect("requires a registered CN installation");
        let root = installed.0;
        let version = installed
            .1
            .game_version
            .expect("requires an installed game version");
        let job = ServerJob::default();
        let plan = sophon::plan(&root, Channel::Official, Channel::Global, &version, &job).unwrap();
        assert!(plan.contains(Path::new(game::GLOBAL_EXE)));
        assert!(plan.total_chunks > 0);
        plan.smoke_stage_one(&job).unwrap();
        println!(
            "Sophon {version}: {} chunks, {} estimated download bytes, {} staging bytes",
            plan.total_chunks, plan.download_bytes, plan.stage_bytes
        );
    }
}
