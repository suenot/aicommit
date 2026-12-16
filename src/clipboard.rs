//! Copies text to the system clipboard with the platform's own tool:
//! pbcopy on macOS, PowerShell on Windows, wl-copy, xclip or xsel elsewhere.
//! These tools keep the text available after aicommit exits, which a
//! clipboard library linked into a short-lived CLI cannot do on X11.

use std::io::{ErrorKind, Write};
use std::process::{Command, Stdio};

use base64::Engine;

struct Tool {
    program: &'static str,
    args: Vec<String>,
    /// The text goes to stdin; otherwise it is already in `args`.
    stdin: bool,
}

/// Clipboard tools to try, in order, for this OS.
fn tools(os: &str, wayland: bool, text: &str) -> Vec<Tool> {
    let piped = |program: &'static str, args: &[&str]| Tool {
        program,
        args: args.iter().map(|a| a.to_string()).collect(),
        stdin: true,
    };
    match os {
        "macos" => vec![piped("pbcopy", &[])],
        "windows" => {
            // Base64 keeps non-ASCII text intact whatever the console code page is.
            let b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
            let script = format!(
                "Set-Clipboard -Value ([System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{}')))",
                b64
            );
            ["powershell", "pwsh"]
                .into_iter()
                .map(|program| Tool {
                    program,
                    args: vec!["-NoProfile".into(), "-NonInteractive".into(), "-Command".into(), script.clone()],
                    stdin: false,
                })
                .collect()
        }
        _ => {
            let wl = piped("wl-copy", &[]);
            let x = [
                piped("xclip", &["-selection", "clipboard"]),
                piped("xsel", &["--clipboard", "--input"]),
            ];
            if wayland {
                std::iter::once(wl).chain(x).collect()
            } else {
                x.into_iter().chain(std::iter::once(wl)).collect()
            }
        }
    }
}

/// A new file in the temp directory for a tool's stderr, removed on drop. A
/// regular file can stay open in a forked clipboard server without blocking anyone.
struct ErrorLog(Option<(std::path::PathBuf, std::fs::File)>);

impl ErrorLog {
    fn create(program: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("aicommit-{}-{}-{}.err", program, std::process::id(), nanos));
        // create_new: never follow a file or link someone else put there.
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).ok();
        ErrorLog(file.map(|f| (path, f)))
    }

    fn stdio(&self) -> Stdio {
        match self.0.as_ref().and_then(|(_, f)| f.try_clone().ok()) {
            Some(file) => Stdio::from(file),
            None => Stdio::null(),
        }
    }

    fn read(&self) -> String {
        self.0
            .as_ref()
            .and_then(|(path, _)| std::fs::read_to_string(path).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }
}

impl Drop for ErrorLog {
    fn drop(&mut self) {
        if let Some((path, _)) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Copies `text`. Returns the name of the tool that did it.
pub fn copy(text: &str) -> Result<&'static str, String> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let candidates = tools(std::env::consts::OS, wayland, text);
    let mut tried: Vec<&str> = Vec::new();

    for tool in candidates {
        let mut cmd = Command::new(tool.program);
        cmd.args(&tool.args)
            .stdin(if tool.stdin { Stdio::piped() } else { Stdio::null() })
            // xclip and wl-copy fork a child that keeps serving the text; it must
            // not hold a pipe of ours (or of whoever reads our output), or waiting
            // for it would never end. Its errors go to a temporary file instead.
            .stdout(Stdio::null());
        let errors = ErrorLog::create(tool.program);
        cmd.stderr(errors.stdio());
        if tool.program == "pbcopy" {
            // pbcopy reads the locale to decode its input.
            cmd.env("LANG", "en_US.UTF-8");
        }

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                tried.push(tool.program);
                continue;
            }
            Err(e) => return Err(format!("Could not run {}: {}", tool.program, e)),
        };
        if tool.stdin {
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(text.as_bytes())
                    .map_err(|e| format!("Could not write to {}: {}", tool.program, e))?;
            }
        }
        let status = child.wait().map_err(|e| format!("{} failed: {}", tool.program, e))?;
        if status.success() {
            return Ok(tool.program);
        }
        let details = errors.read();
        return Err(if details.is_empty() {
            format!("{} exited with {}", tool.program, status)
        } else {
            format!("{} exited with {}: {}", tool.program, status, details)
        });
    }

    Err(format!(
        "No clipboard tool found (tried {}). On Linux install wl-clipboard, xclip or xsel.",
        tried.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(tools: &[Tool]) -> Vec<&str> {
        tools.iter().map(|t| t.program).collect()
    }

    #[test]
    fn picks_tools_per_platform() {
        assert_eq!(names(&tools("macos", false, "x")), ["pbcopy"]);
        assert_eq!(names(&tools("linux", true, "x")), ["wl-copy", "xclip", "xsel"]);
        assert_eq!(names(&tools("linux", false, "x")), ["xclip", "xsel", "wl-copy"]);
        assert_eq!(names(&tools("freebsd", false, "x")), ["xclip", "xsel", "wl-copy"]);
        assert_eq!(names(&tools("windows", false, "x")), ["powershell", "pwsh"]);
    }

    #[test]
    fn windows_passes_text_as_utf8_base64() {
        let t = &tools("windows", false, "feat: добавить вход")[0];
        assert!(!t.stdin);
        let b64 = base64::engine::general_purpose::STANDARD.encode("feat: добавить вход".as_bytes());
        assert!(t.args.last().unwrap().contains(&format!("FromBase64String('{}')", b64)));
    }
}
