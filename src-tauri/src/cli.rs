use std::path::{Path, PathBuf};

pub const USAGE: &str = "\
usage: view [-f|--foreground] [PATH]

Open a live file viewer rooted at PATH (default: the current directory).
If PATH is a file, its directory becomes the root and the file is opened.

  -f, --foreground  stay attached to the terminal
  -h, --help        show this help
  -V, --version     show the version
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Run(Launch),
    Help,
    Version,
}

#[derive(Debug, PartialEq)]
pub struct Launch {
    /// Canonical directory shown as the tree root.
    pub root: PathBuf,
    /// File to open on startup, when PATH named a file.
    pub initial: Option<PathBuf>,
    pub foreground: bool,
}

impl Launch {
    /// The path to hand to a detached child so it resolves to the same launch.
    pub fn target(&self) -> &Path {
        self.initial.as_deref().unwrap_or(&self.root)
    }
}

pub fn parse<I: IntoIterator<Item = String>>(args: I, cwd: &Path) -> Result<Command, String> {
    let mut foreground = false;
    let mut target: Option<String> = None;
    let mut positional_only = false;

    for arg in args {
        if !positional_only && arg.starts_with('-') && arg != "-" {
            match arg.as_str() {
                "--" => positional_only = true,
                "-f" | "--foreground" => foreground = true,
                "-h" | "--help" => return Ok(Command::Help),
                "-V" | "--version" => return Ok(Command::Version),
                _ => return Err(format!("unknown option: {arg}")),
            }
        } else if target.is_none() {
            target = Some(arg);
        } else {
            return Err("expected at most one PATH".into());
        }
    }

    let path = match target {
        Some(t) => cwd.join(t),
        None => cwd.to_path_buf(),
    };
    let path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;

    if path.is_dir() {
        return Ok(Command::Run(Launch { root: path, initial: None, foreground }));
    }
    let root = path
        .parent()
        .ok_or_else(|| format!("{}: has no parent directory", path.display()))?
        .to_path_buf();
    Ok(Command::Run(Launch { root, initial: Some(path), foreground }))
}

pub fn reopen(root: &Path, picked: Option<&Path>) -> std::io::Result<Option<std::process::Command>> {
    let Some(path) = picked else { return Ok(None) };
    let dir = path.canonicalize()?;
    if dir == root {
        return Ok(None);
    }
    // Check readability before replacing the current session.
    std::fs::read_dir(&dir)?;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(["--foreground", "--"]).arg(dir);
    Ok(Some(cmd))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn directory_picker_starts_a_fresh_session_only_for_a_new_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let next = root.join("-new folder");
        std::fs::create_dir(&next).unwrap();
        let file = root.join("old.md");
        std::fs::write(&file, "old").unwrap();
        assert!(reopen(&root, None).unwrap().is_none());
        assert!(reopen(&root, Some(&next.join(".."))).unwrap().is_none());
        assert!(reopen(&root, Some(&file)).is_err());
        let cmd = reopen(&root, Some(&next)).unwrap().unwrap();
        assert!(cmd.get_current_dir().is_none());
        assert!(!cmd.get_envs().any(|(key, _)| key == "PWD"));
        let args: Vec<_> = cmd
            .get_args()
            .map(|s| s.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(args, ["--foreground", "--", next.to_str().unwrap()]);
        let cwd = Path::new("/");
        assert_eq!(
            parse(args.clone(), cwd).unwrap(),
            Command::Run(Launch {
                root: next.clone(),
                initial: None,
                foreground: true
            })
        );
        std::fs::remove_dir(&next).unwrap();
        assert!(parse(args, cwd).is_err());
    }

    #[test]
    fn defaults_to_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cmd = parse(args(&[]), &root).unwrap();
        assert_eq!(cmd, Command::Run(Launch { root, initial: None, foreground: false }));
    }

    #[test]
    fn file_argument_opens_parent_with_selection() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("a.md"), "# hi").unwrap();
        let cmd = parse(args(&["-f", "a.md"]), &root).unwrap();
        assert_eq!(
            cmd,
            Command::Run(Launch { root: root.clone(), initial: Some(root.join("a.md")), foreground: true })
        );
    }

    #[test]
    fn double_dash_allows_dash_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("-odd")).unwrap();
        let cmd = parse(args(&["--", "-odd"]), &root).unwrap();
        assert_eq!(cmd, Command::Run(Launch { root: root.join("-odd"), initial: None, foreground: false }));
    }

    #[test]
    fn rejects_missing_paths_and_unknown_flags() {
        let dir = tempfile::tempdir().unwrap();
        assert!(parse(args(&["nope"]), dir.path()).is_err());
        assert!(parse(args(&["--bogus"]), dir.path()).is_err());
        assert!(parse(args(&["a", "b"]), dir.path()).is_err());
        assert_eq!(parse(args(&["-h"]), dir.path()).unwrap(), Command::Help);
    }
}
