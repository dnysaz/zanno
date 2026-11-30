//! Self-update support for `zanno update` / `zn update`.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const REPO: &str = "dnysaz/zanno";

pub fn run() -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    let json = http_get(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    ))?;
    let tag = json_string(&json, "tag_name")
        .ok_or_else(|| "could not read the latest release from GitHub".to_string())?;
    let latest = version(&tag).ok_or_else(|| format!("unexpected version tag: {tag}"))?;
    let current_version =
        version(current).ok_or_else(|| format!("unexpected current version: {current}"))?;

    if current_version >= latest {
        println!("zanno {current} is up to date (latest: {tag})");
        return Ok(());
    }

    let dir = env::temp_dir().join(format!("zanno-update-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;

    let result = (|| -> Result<(), String> {
        let new_bin = match platform_asset() {
            Ok((asset, bin)) => {
                let url = format!("https://github.com/{REPO}/releases/download/{tag}/{asset}");
                let archive = dir.join(asset);
                println!("Downloading {tag}...");
                http_download(&url, &archive)?;
                extract(&archive, &dir)?;
                let new_bin = dir.join(bin);
                if !new_bin.is_file() {
                    return Err(format!("archive did not contain {bin}"));
                }
                new_bin
            }
            Err(_) => {
                println!(
                    "No prebuilt binary for {}-{}; building from source with cargo...",
                    env::consts::OS,
                    env::consts::ARCH
                );
                build_from_source(&tag, &dir)?;
                let bin = if cfg!(windows) { "zanno.exe" } else { "zanno" };
                let new_bin = dir.join("bin").join(bin);
                if !new_bin.is_file() {
                    return Err(format!("cargo did not produce {bin}"));
                }
                new_bin
            }
        };

        install(&new_bin)?;
        println!("Updated zanno {current} -> {tag}. Restart zanno to use the new version.");
        Ok(())
    })();

    let _ = fs::remove_dir_all(&dir);
    result
}

fn platform_asset() -> Result<(&'static str, &'static str), String> {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64") => Ok(("zanno-macos-arm64.tar.gz", "zanno")),
        ("macos", "x86_64") => Ok(("zanno-macos-x86_64.tar.gz", "zanno")),
        ("linux", "x86_64") => Ok(("zanno-linux-x86_64.tar.gz", "zanno")),
        ("windows", "x86_64") => Ok(("zanno-windows-x86_64.zip", "zanno.exe")),
        (os, arch) => Err(format!(
            "no prebuilt binary for {os}-{arch}; build from source instead"
        )),
    }
}

fn build_from_source(tag: &str, root: &Path) -> Result<(), String> {
    let repo = format!("https://github.com/{REPO}.git");
    let out = Command::new("cargo")
        .args(["install", "--git", &repo, "--tag", tag, "--force", "--root"])
        .arg(root)
        .status()
        .map_err(|e| format!("cargo is required to build from source: {e}"))?;
    if out.success() {
        Ok(())
    } else {
        Err(format!("cargo install for {tag} failed"))
    }
}

fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

fn json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = json.find(&needle)? + needle.len();
    let rest = &json[start..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let end = rest[1..].find('"')? + 1;
    Some(rest[1..end].to_string())
}

fn http_get(url: &str) -> Result<String, String> {
    if cfg!(windows) {
        let script = format!("(Invoke-WebRequest -UseBasicParsing -Uri '{url}').Content");
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .map_err(|e| format!("cannot run powershell: {e}"))?;
        if out.status.success() {
            return String::from_utf8(out.stdout).map_err(|e| e.to_string());
        }
    } else {
        if let Ok(out) = Command::new("curl").args(["-fsSL", url]).output() {
            if out.status.success() {
                return String::from_utf8(out.stdout).map_err(|e| e.to_string());
            }
        }
        if let Ok(out) = Command::new("wget").args(["-qO-", url]).output() {
            if out.status.success() {
                return String::from_utf8(out.stdout).map_err(|e| e.to_string());
            }
        }
    }
    Err("curl or wget is required to check for updates".to_string())
}

fn http_download(url: &str, path: &Path) -> Result<(), String> {
    if cfg!(windows) {
        let script = format!(
            "Invoke-WebRequest -UseBasicParsing -Uri '{url}' -OutFile '{}'",
            path.display()
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .map_err(|e| format!("cannot run powershell: {e}"))?;
        if out.success() {
            return Ok(());
        }
    } else {
        let out = Command::new("curl")
            .args(["-fsSL", "--retry", "3", "-o"])
            .arg(path)
            .arg(url)
            .status();
        if out.map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
        let out = Command::new("wget")
            .args(["-q", "-O"])
            .arg(path)
            .arg(url)
            .status();
        if out.map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
    }
    Err(format!("failed to download {url}"))
}

fn extract(archive: &Path, dir: &Path) -> Result<(), String> {
    if cfg!(windows) {
        let script = format!(
            "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
            archive.display(),
            dir.display()
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .map_err(|e| format!("cannot run powershell: {e}"))?;
        if out.success() {
            return Ok(());
        }
    } else {
        let out = Command::new("tar")
            .args(["-xzf"])
            .arg(archive)
            .arg("-C")
            .arg(dir)
            .status();
        if out.map(|s| s.success()).unwrap_or(false) {
            return Ok(());
        }
    }
    Err(format!("failed to extract {}", archive.display()))
}

fn install(new_bin: &Path) -> Result<(), String> {
    let exe = env::current_exe()
        .map_err(|e| format!("cannot find the running executable: {e}"))?
        .canonicalize()
        .map_err(|e| format!("cannot resolve the running executable: {e}"))?;
    let parent = exe
        .parent()
        .ok_or_else(|| "cannot find the install directory".to_string())?;

    let mut targets = vec![exe.clone()];
    for name in ["zanno", "zn", "zanno.exe", "zn.exe"] {
        let path = parent.join(name);
        if path == exe || !path.is_file() {
            continue;
        }
        // A symlink already follows the real binary; replacing the link itself
        // would turn `zn` into a stale copy.
        let is_symlink = fs::symlink_metadata(&path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false);
        if !is_symlink && !targets.contains(&path) {
            targets.push(path);
        }
    }

    for (index, target) in targets.iter().enumerate() {
        let staged = parent.join(format!(
            ".zanno-update-{}-{index}{}",
            std::process::id(),
            exe.extension().map_or("", |e| e.to_str().unwrap_or(""))
        ));
        let result = if cfg!(windows) {
            replace_windows(new_bin, target, &staged)
        } else {
            replace_unix(new_bin, target, &staged)
        };
        if let Err(err) = result {
            let _ = fs::remove_file(&staged);
            return Err(format!("cannot replace {}: {err}", target.display()));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn replace_unix(new_bin: &Path, target: &Path, staged: &Path) -> Result<(), String> {
    fs::copy(new_bin, staged).map_err(|e| e.to_string())?;
    fs::set_permissions(staged, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    fs::rename(staged, target).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn replace_windows(new_bin: &Path, target: &Path, _staged: &Path) -> Result<(), String> {
    let old = target.with_extension("old");
    let _ = fs::remove_file(&old);
    if target.exists() {
        fs::rename(target, &old).map_err(|e| e.to_string())?;
    }
    fs::copy(new_bin, target).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(&old);
    Ok(())
}

#[cfg(not(unix))]
fn replace_unix(_new_bin: &Path, _target: &Path, _staged: &Path) -> Result<(), String> {
    Err("unsupported platform".to_string())
}

#[cfg(not(windows))]
fn replace_windows(_new_bin: &Path, _target: &Path, _staged: &Path) -> Result<(), String> {
    Err("unsupported platform".to_string())
}
