use std::path::{Path, PathBuf};
use std::process::Command;

fn parse_version_key(name: &str) -> Vec<u32> {
    name.split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0))
        .collect()
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(output) = Command::new("where").arg("rc.exe").output() {
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let candidate = PathBuf::from(line);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let entries = std::fs::read_dir(kits_bin).ok()?;
    let mut candidates: Vec<(Vec<u32>, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let rc_path = entry.path().join("x64").join("rc.exe");
            if rc_path.is_file() {
                Some((parse_version_key(&dir_name), dir_name, rc_path))
            } else {
                None
            }
        })
        .collect();

    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    candidates.pop().map(|(_, _, path)| path)
}

fn embed_windows_icon(manifest_dir: &Path) {
    let icon_path = manifest_dir.join("assets").join("ferox.ico");
    if !icon_path.exists() {
        return;
    }

    let Some(rc_exe) = find_rc_exe() else {
        println!(
            "cargo:warning=rc.exe not found on PATH or Windows Kits 10; skipping ferox.ico resource embedding"
        );
        return;
    };

    let Ok(out_dir_str) = std::env::var("OUT_DIR") else {
        println!("cargo:warning=OUT_DIR is not set; skipping ferox.ico resource embedding");
        return;
    };
    let out_dir = PathBuf::from(out_dir_str);
    let rc_path = out_dir.join("ferox_icon.rc");
    let res_path = out_dir.join("ferox_icon.res");

    let icon_forward = icon_path.to_string_lossy().replace('\\', "/");
    let pkg_ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.2.1".to_string());
    let parts: Vec<u16> = pkg_ver
        .split('.')
        .map(|p| {
            p.split('-')
                .next()
                .and_then(|n| n.parse::<u16>().ok())
                .unwrap_or(0)
        })
        .collect();
    let major = *parts.first().unwrap_or(&1);
    let minor = *parts.get(1).unwrap_or(&0);
    let patch = *parts.get(2).unwrap_or(&0);
    let build = *parts.get(3).unwrap_or(&0);
    let ver_csv = format!("{major},{minor},{patch},{build}");
    let ver_str = format!("{major}.{minor}.{patch}.{build}");

    let rc_content = format!(
        "1 ICON \"{icon_forward}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {ver_csv}\n\
         PRODUCTVERSION {ver_csv}\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x0L\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"Ferox Browser\"\n\
               VALUE \"FileDescription\", \"Ferox Browser\"\n\
               VALUE \"FileVersion\", \"{ver_str}\"\n\
               VALUE \"InternalName\", \"ferox-browser\"\n\
               VALUE \"OriginalFilename\", \"ferox-browser.exe\"\n\
               VALUE \"ProductName\", \"Ferox Browser\"\n\
               VALUE \"ProductVersion\", \"{pkg_ver}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x0409, 1200\n\
           END\n\
         END\n"
    );
    if let Err(err) = std::fs::write(&rc_path, rc_content) {
        println!("cargo:warning=Failed to write {}: {err}", rc_path.display());
        return;
    }

    match Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .output()
    {
        Ok(output) if output.status.success() => {
            println!("cargo:rustc-link-arg={}", res_path.display());
        }
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            println!(
                "cargo:warning=rc.exe failed with status {}: {} {}",
                output.status,
                stdout.trim(),
                stderr.trim()
            );
        }
        Err(err) => {
            println!(
                "cargo:warning=Failed to execute {}: {err}",
                rc_exe.display()
            );
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/ferox.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let manifest_path = manifest_dir.join("app.manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
        embed_windows_icon(&manifest_dir);
    }
}
