use std::path::{Path, PathBuf};

/// Komut satirini argumanlara boler.
/// - `"` her yerde tirnak acar (`--msg="a b"` calisir), icinde `\"` tirnak karakteridir.
/// - `'` yalnizca arguman basinda tirnak acar; `middleware'e` gibi kesme isaretleri korunur.
/// - Ters bolu diger yerlerde aynen kalir (Windows yollari bozulmaz).
pub fn split_command_line(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some(q) => {
                if q == '"' && ch == '\\' && chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else if ch == q {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => {
                if ch == '"' || (ch == '\'' && !has_token) {
                    quote = Some(ch);
                    has_token = true;
                } else if ch.is_whitespace() {
                    if has_token {
                        args.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                } else {
                    current.push(ch);
                    has_token = true;
                }
            }
        }
    }

    if has_token {
        args.push(current);
    }
    args
}

/// Windows'ta programi PATH + PATHEXT ile cozer (`claude` -> `claude.cmd`/`claude.exe`).
/// Bulunamazsa `None` doner; cagiran yerlesik komutlar icin `cmd /C`'ye duser.
pub fn resolve_program(name: &str, cwd: &Path) -> Option<PathBuf> {
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_ascii_lowercase())
        .collect();

    let candidate_with_exts = |base: &Path| -> Option<PathBuf> {
        let has_known_ext = base
            .extension()
            .map(|e| exts.contains(&format!(".{}", e.to_string_lossy().to_ascii_lowercase())))
            .unwrap_or(false);
        if has_known_ext && base.is_file() {
            return Some(base.to_path_buf());
        }
        for ext in &exts {
            let mut os = base.as_os_str().to_owned();
            os.push(ext);
            let p = PathBuf::from(os);
            if p.is_file() {
                return Some(p);
            }
        }
        None
    };

    let as_path = Path::new(name);
    if as_path.components().count() > 1 || as_path.is_absolute() {
        let full = if as_path.is_absolute() {
            as_path.to_path_buf()
        } else {
            cwd.join(as_path)
        };
        return candidate_with_exts(&full);
    }

    // Ciplak ad calisma klasorunde aranmaz: ajanin yazdigi sahte `claude.exe` calismasin.
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .find_map(|d| candidate_with_exts(&d.join(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_quotes_and_keeps_apostrophes() {
        assert_eq!(
            split_command_line(r#"claude -p "Auth middleware'e rate limit ekle""#),
            vec!["claude", "-p", "Auth middleware'e rate limit ekle"]
        );
        assert_eq!(
            split_command_line("echo middleware'e eklendi"),
            vec!["echo", "middleware'e", "eklendi"]
        );
        assert_eq!(split_command_line("a 'b c' d"), vec!["a", "b c", "d"]);
        assert_eq!(split_command_line(r#"--msg="a b""#), vec!["--msg=a b"]);
        assert_eq!(split_command_line(r#"say "he said \"hi\"""#), vec!["say", r#"he said "hi""#]);
        assert_eq!(split_command_line(r#"x "" y"#), vec!["x", "", "y"]);
        assert_eq!(
            split_command_line(r"dir C:\Users\umut"),
            vec!["dir", r"C:\Users\umut"]
        );
        assert!(split_command_line("   ").is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn resolves_windows_programs() {
        let cwd = std::env::current_dir().unwrap();
        let ps = resolve_program("powershell", &cwd).expect("powershell bulunmali");
        assert!(ps.to_string_lossy().to_ascii_lowercase().ends_with(".exe"));
        assert!(resolve_program("kesinlikle-olmayan-program-xyz", &cwd).is_none());
    }

    #[test]
    fn bare_name_is_not_resolved_from_cwd() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sahte-ajan-xyz.exe"), b"x").unwrap();
        assert!(resolve_program("sahte-ajan-xyz", dir.path()).is_none());
        assert!(resolve_program("./sahte-ajan-xyz.exe", dir.path()).is_some());
    }
}
