#[path = "src/core/icon_assets.rs"]
#[allow(dead_code)]
mod icon_assets;

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=webui/assets/icon-source.png");
    println!("cargo:rerun-if-changed=webui/assets/icon.ico");
    println!("cargo:rerun-if-changed=WebView2Loader.dll");

    let out_dir = std::env::var("OUT_DIR").ok();
    if let Some(ref out) = out_dir {
        if let Some(target_profile_dir) = Path::new(out)
            .ancestors()
            .find(|p| matches!(p.file_name().and_then(|n| n.to_str()), Some("debug" | "release")))
        {
            if let Some(src_dll) = find_webview2_loader_dll(target_profile_dir) {
                let dst_dll = target_profile_dir.join("WebView2Loader.dll");
                let same_bytes = std::fs::read(&src_dll)
                    .ok()
                    .zip(std::fs::read(&dst_dll).ok())
                    .is_some_and(|(a, b)| a == b);
                if !same_bytes {
                    let _ = std::fs::copy(&src_dll, &dst_dll);
                }
            }
        }
    }

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winres::WindowsResource::new();
        res.set("FileDescription", "SuperFaye Launcher");
        res.set("ProductName", "SuperFaye Launcher");
        let manifest_version = format!("{}.0", env!("CARGO_PKG_VERSION"));
        let release_build = std::env::var("PROFILE").as_deref() == Ok("release");
        let execution_level = if release_build { "requireAdministrator" } else { "asInvoker" };
        let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
        let source_png = Path::new("webui/assets/icon-source.png");
        let fallback_ico = Path::new("webui/assets/icon.ico");

        let selected_ico = out_dir.as_deref().and_then(|out| {
            let out = Path::new(out);
            if source_png.is_file() {
                match icon_assets::ensure_local_icons_from_source(source_png, out) {
                    Ok((ico, _)) => return Some(ico),
                    Err(err) => println!("cargo:warning=生成本地源图标失败，回退默认图标: {err}"),
                }
            }
            if !fallback_ico.is_file() {
                return None;
            }
            let ico = out.join("fallback.ico");
            match std::fs::copy(fallback_ico, &ico) {
                Ok(_) => Some(ico),
                Err(err) => {
                    println!("cargo:warning=复制默认图标失败: {err}");
                    None
                }
            }
        });

        if let Some(ref ico) = selected_ico {
            let resource_path = if gnu {
                Path::new(ico.file_name().expect("generated icon has a file name"))
            } else {
                ico.as_path()
            };
            res.set_icon(&resource_path.to_string_lossy().replace('\\', "/"));
        }

        res.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="SuperFaye.Launcher" type="win32"/>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </asmv3:windowsSettings>
  </asmv3:application>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="__EXECUTION_LEVEL__" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
      <supportedOS Id="{35138b9a-5d96-4fbd-8e2d-a2440225f93a}"/>
    </application>
  </compatibility>
</assembly>"#
                .replace("1.0.0.0", &manifest_version)
                .replace("__EXECUTION_LEVEL__", execution_level)
                .as_str(),
        );

        let result = if gnu {
            let out = Path::new(out_dir.as_deref().expect("Cargo defines OUT_DIR"));
            compile_gnu_resources(&res, out)
        } else {
            res.compile()
        };
        if let Err(err) = result {
            assert!(!release_build, "Cannot build a release without its Windows resources: {err}");
            println!("cargo:warning=winres resource compilation failed: {err}");
        }
    }
}

fn compile_gnu_resources(res: &winres::WindowsResource, out: &Path) -> std::io::Result<()> {
    res.write_resource_file(out.join("resource.rc"))?;
    // Use relative inputs so windres does not pass the Unicode project path to GCC.
    let status = Command::new("windres")
        .current_dir(out)
        .args(["-i", "resource.rc", "-o", "resource.o"])
        .status()?;
    if !status.success() {
        return Err(std::io::Error::other(format!("windres failed: {status}")));
    }

    // GCC can inject default-manifest.o via its endfile specs.
    let script = out.join("application-resources.ld");
    std::fs::write(
        &script,
        "SECTIONS { /DISCARD/ : { *default-manifest.o(.rsrc*) } } INSERT AFTER .rsrc;\n",
    )?;
    println!("cargo:rustc-link-arg-bins={}", out.join("resource.o").display());
    println!("cargo:rustc-link-arg-bins=-Wl,-T");
    println!("cargo:rustc-link-arg-bins=-Xlinker");
    println!("cargo:rustc-link-arg-bins={}", script.display());
    Ok(())
}

fn find_webview2_loader_dll(target_profile_dir: &Path) -> Option<std::path::PathBuf> {
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    let build_dir = target_profile_dir.join("build");
    if let Ok(entries) = std::fs::read_dir(&build_dir) {
        let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("webview2-com-sys") {
                continue;
            }
            let cand = entry.path().join("out").join(arch).join("WebView2Loader.dll");
            if let Ok(meta) = std::fs::metadata(&cand) {
                if meta.is_file() {
                    let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                    if best.as_ref().is_none_or(|(prev, _)| mtime > *prev) {
                        best = Some((mtime, cand));
                    }
                }
            }
        }
        if let Some((_, path)) = best {
            return Some(path);
        }
    }

    let root_dll = Path::new("WebView2Loader.dll");
    if root_dll.is_file() {
        return Some(root_dll.to_path_buf());
    }
    None
}
