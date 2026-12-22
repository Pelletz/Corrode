//! Finding `codex` when Corrode is opened from Finder.
//!
//! An app started from the Dock or Finder does not get the `PATH` of the
//! user's shell, only `/usr/bin:/bin:/usr/sbin:/sbin`. Homebrew
//! (`/opt/homebrew/bin`) and npm installs are not in there, and an npm
//! install of Codex also needs `node` from the `PATH`. So we ask the user's
//! login shell for its `PATH`, add the usual install folders, and look for
//! `codex` in all of them. The same `PATH` goes to the app-server.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where Codex is, and the `PATH` to start it with.
pub struct Codex {
    pub program: PathBuf,
    pub path: OsString,
}

/// What to tell the user when Codex isn't there.
pub const NOT_FOUND: &str = "Corrode couldn't find Codex. Install it with \
`brew install codex` or `npm install -g @openai/codex`, then restart Corrode. \
(Or set CORRODE_CODEX to the full path of the codex program.)";

pub fn find() -> Result<Codex, String> {
    let path = search_path();
    if let Some(program) = std::env::var_os("CORRODE_CODEX") {
        return Ok(Codex {
            program: program.into(),
            path,
        });
    }
    match find_in(&path, "codex") {
        Some(program) => Ok(Codex { program, path }),
        None => Err(NOT_FOUND.to_string()),
    }
}

/// The login shell's `PATH`, then ours, then the usual install folders.
fn search_path() -> OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(shell) = login_shell_path() {
        dirs.extend(std::env::split_paths(&shell));
    }
    if let Some(own) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&own));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for d in [
            ".local/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
        ] {
            dirs.push(home.join(d));
        }
    }
    // Keep the first of each folder, so the shell's order wins.
    let mut seen = Vec::new();
    dirs.retain(|d| {
        let new = !seen.contains(d);
        seen.push(d.clone());
        new
    });
    std::env::join_paths(dirs).unwrap_or_default()
}

/// The first executable `name` in the folders of `path`.
fn find_in(path: &OsString, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|file| is_executable(file))
}

fn is_executable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        file.is_file()
    }
}

const MARK: &str = "__CORRODE_PATH__";

/// Ask the user's shell (as a login, interactive shell, so it reads
/// `.zprofile` and `.zshrc`) for its `PATH`. Gives up after a few seconds.
fn login_shell_path() -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                return None;
            }
        }
    }
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
    between_marks(&out).map(String::from)
}

/// The text between the two marks. Shell start-up files may print things
/// before or after; the marks tell us what's ours.
fn between_marks(output: &str) -> Option<&str> {
    let start = output.find(MARK)? + MARK.len();
    let len = output[start..].find(MARK)?;
    Some(&output[start..start + len]).filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_path_between_the_marks() {
        let out = format!("Welcome!\n{MARK}/opt/homebrew/bin:/usr/bin{MARK}bye");
        assert_eq!(between_marks(&out), Some("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(between_marks("no marks here"), None);
        assert_eq!(between_marks(&format!("{MARK}{MARK}")), None);
    }

    #[test]
    fn finds_an_executable_in_the_path() {
        let dir = std::env::temp_dir().join(format!("corrode-test-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let file = bin.join("codex");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = std::env::join_paths([dir.join("empty"), bin.clone()]).unwrap();
        assert_eq!(find_in(&path, "codex"), Some(file));
        assert_eq!(find_in(&path, "nothing"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
