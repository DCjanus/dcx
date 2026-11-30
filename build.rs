use std::env;
use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    if output.status.success() {
        String::from_utf8(output.stdout).ok()
    } else {
        None
    }
}

fn watch_git_path(name: &str) {
    if let Some(path) = git(&["rev-parse", "--git-path", name]) {
        println!("cargo:rerun-if-changed={}", path.trim_end());
    }
}

fn git_metadata() -> (String, &'static str) {
    if !Path::new(".git").exists() {
        return ("unknown".into(), "unknown");
    }
    watch_git_path("HEAD");
    watch_git_path("index");
    if let Some(reference) = git(&["symbolic-ref", "--quiet", "HEAD"]) {
        let reference = reference.trim_end();
        if git(&["rev-parse", "--git-path", reference])
            .is_some_and(|path| Path::new(path.trim_end()).is_file())
        {
            watch_git_path(reference);
        } else {
            watch_git_path("packed-refs");
        }
    }
    if let Some(files) = git(&["ls-files", "-z"]) {
        for file in files.split_terminator('\0') {
            let path = Path::new(file);
            if path.exists() {
                println!("cargo:rerun-if-changed={file}");
            } else if let Some(parent) = path.parent().filter(|path| path.is_dir()) {
                println!("cargo:rerun-if-changed={}", parent.display());
            }
        }
    }

    let commit = git(&["rev-parse", "--verify", "HEAD"])
        .map_or_else(|| "unknown".into(), |commit| commit.trim_end().to_owned());
    let dirty = match git(&["status", "--porcelain", "--untracked-files=no"]) {
        Some(status) if status.is_empty() => "false",
        Some(_) => "true",
        None => "unknown",
    };
    (commit, dirty)
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let timestamp = match env::var("SOURCE_DATE_EPOCH") {
        Ok(value) => jiff::Timestamp::from_second(
            value.parse().expect("SOURCE_DATE_EPOCH must be an integer"),
        )
        .expect("SOURCE_DATE_EPOCH must be within the supported timestamp range"),
        Err(_) => jiff::Timestamp::now(),
    };
    let timestamp = timestamp.display_with_offset(jiff::tz::offset(8));
    let (commit, dirty) = git_metadata();
    println!("cargo:rustc-env=DCX_BUILD_TIME={timestamp}");
    println!("cargo:rustc-env=DCX_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=DCX_BUILD_DIRTY={dirty}");
}
