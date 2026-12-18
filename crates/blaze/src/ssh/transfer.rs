//! Sending files to a server and getting files from it: `scp`, run in a Blaze terminal so
//! its progress shows and its questions (a password, a new server's key) can be answered.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use blaze_term::TerminalOptions;

use super::command::{Helper, helper_env, pick_tool};
use crate::config::Server;

/// Which way the files go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From this computer to the server.
    Send,
    /// From the server to this computer.
    Get,
}

/// What a path on this computer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    File,
    Folder,
    Missing,
}

/// [`Found`] for a real path.
pub fn look(path: &Path) -> Found {
    if path.is_dir() {
        Found::Folder
    } else if path.exists() {
        Found::File
    } else {
        Found::Missing
    }
}

/// The Send files / Get files form.
pub struct TransferForm {
    /// The server's id.
    pub server: String,
    pub direction: Direction,
    /// Send: the files and folders to send.
    pub items: Vec<PathBuf>,
    /// Send: the folder on the server to put them in (blank is the home folder there).
    /// Get: the file or folder on the server.
    pub remote: String,
    /// Get: the folder on this computer to save into.
    pub into: String,
    pub error: Option<String>,
    /// Put the keyboard in the server-path field on the next frame.
    pub focus_remote: bool,
}

/// A checked transfer, ready to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub direction: Direction,
    /// Send: what to send. Get: the one folder to save into.
    pub local: Vec<PathBuf>,
    /// The path on the server; `.` is the home folder there.
    pub remote: String,
}

impl TransferForm {
    /// `remote` is the folder last sent to on this server, `into` where downloads go.
    pub fn new(server: &str, direction: Direction, remote: &str, into: &str) -> Self {
        Self {
            server: server.to_owned(),
            direction,
            items: Vec::new(),
            remote: match direction {
                Direction::Send => remote.to_owned(),
                Direction::Get => String::new(),
            },
            into: into.to_owned(),
            error: None,
            focus_remote: direction == Direction::Get,
        }
    }

    /// Add picked files or folders, once each.
    pub fn add_items(&mut self, picked: Vec<PathBuf>) {
        for path in picked {
            if !self.items.contains(&path) {
                self.items.push(path);
            }
        }
    }

    /// The transfer to run, or the message to show. `look` says what a local path is and
    /// `home` is the home folder, for a `~` typed in "Save into".
    pub fn check(
        &self,
        look: &dyn Fn(&Path) -> Found,
        home: Option<&Path>,
    ) -> Result<Transfer, String> {
        let remote = remote_path(&self.remote)?;
        match self.direction {
            Direction::Send => {
                if self.items.is_empty() {
                    return Err("Choose the files or folders to send.".into());
                }
                for item in &self.items {
                    if !item.is_absolute() || look(item) == Found::Missing {
                        return Err(format!("{} is no longer there.", item.display()));
                    }
                }
                Ok(Transfer {
                    direction: Direction::Send,
                    local: self.items.clone(),
                    remote: if remote.is_empty() {
                        ".".into()
                    } else {
                        remote
                    },
                })
            }
            Direction::Get => {
                if remote.is_empty() {
                    return Err("Type the file or folder on the server.".into());
                }
                let into = expand_home(self.into.trim(), home);
                if !into.is_absolute() || look(&into) != Found::Folder {
                    return Err("Choose a folder on this computer to save into.".into());
                }
                Ok(Transfer {
                    direction: Direction::Get,
                    local: vec![into],
                    remote,
                })
            }
        }
    }
}

/// A path typed for the server, tidied. A Windows path (`C:\Users\me`) is given forward
/// slashes, which is how its ssh server takes them.
fn remote_path(typed: &str) -> Result<String, String> {
    let path = typed.trim();
    if path.chars().any(char::is_control) {
        return Err("The path on the server can't contain line breaks or tabs.".into());
    }
    let mut chars = path.chars();
    let drive = matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(':'), Some('\\' | '/')) if letter.is_ascii_alphabetic()
    );
    Ok(if drive {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    })
}

/// `~` and `~/x` as paths under `home`; anything else as typed.
fn expand_home(typed: &str, home: Option<&Path>) -> PathBuf {
    match (typed.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => PathBuf::from(typed),
    }
}

/// A path with the home folder written as `~`, for showing.
pub fn shown_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// Windows' own scp (`%SystemRoot%\System32\OpenSSH\scp.exe`), else `scp` on PATH.
pub fn scp_program() -> String {
    pick_scp(std::env::var_os("SystemRoot").as_deref(), &|p| p.is_file())
}

/// [`scp_program`] with the lookups passed in.
pub fn pick_scp(system_root: Option<&OsStr>, exists: &dyn Fn(&Path) -> bool) -> String {
    pick_tool("scp", system_root, exists)
}

/// `user@host:path` as scp wants it. An IPv6 address goes in brackets, or its colons
/// would be read as the end of the host.
fn on_server(server: &Server, path: &str) -> String {
    let host = &server.host;
    if host.contains(':') && !host.starts_with('[') {
        format!("{}@[{host}]:{path}", server.user)
    } else {
        format!("{}@{host}:{path}", server.user)
    }
}

/// The terminal running scp for `transfer`.
///
/// `--` ends the options and every local path is absolute (the form checked), so no path
/// can be read as an option; the host and user were checked by the server form. scp
/// speaks SFTP to the server, so the server path is not handed to a shell there.
pub fn scp_options(
    program: String,
    server: &Server,
    transfer: &Transfer,
    helper: Option<&Helper>,
) -> TerminalOptions {
    let mut args: Vec<String> = [
        "-P",
        &server.port.to_string(),
        // Folders too, and keep each file's modified time.
        "-r",
        "-p",
        // Notice a dropped connection in about a minute and a half instead of freezing.
        "-o",
        "ServerAliveInterval=30",
        "-o",
        "ServerAliveCountMax=3",
        "--",
    ]
    .map(str::to_owned)
    .to_vec();
    let local = transfer
        .local
        .iter()
        .map(|p| p.to_string_lossy().into_owned());
    let remote = on_server(server, &transfer.remote);
    match transfer.direction {
        Direction::Send => {
            args.extend(local);
            args.push(remote);
        }
        Direction::Get => {
            args.push(remote);
            args.extend(local);
        }
    }
    TerminalOptions {
        program: Some(program),
        args,
        cwd: dirs::home_dir(),
        env: helper_env(server, helper),
        ..Default::default()
    }
}

/// One line saying what a transfer does, e.g. "Sending 3 items to web-01 (Documents)".
pub fn summary(transfer: &Transfer, server: &str, home: Option<&Path>) -> String {
    match transfer.direction {
        Direction::Send => {
            let what = match transfer.local.as_slice() {
                [one] => one
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| one.display().to_string()),
                many => format!("{} items", many.len()),
            };
            let folder = if transfer.remote == "." {
                "its home folder"
            } else {
                &transfer.remote
            };
            format!("Sending {what} to {server} ({folder})")
        }
        Direction::Get => {
            let into = transfer
                .local
                .first()
                .map(|p| shown_path(p, home))
                .unwrap_or_default();
            format!("Getting {} from {server} into {into}", transfer.remote)
        }
    }
}

/// How a transfer stands, from its terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Running,
    Done,
    Failed(i32),
    /// Ended, and the exit code isn't known (it sometimes isn't on Windows).
    Ended,
}

pub fn outcome(running: bool, exit_code: Option<i32>) -> Outcome {
    match (running, exit_code) {
        (true, _) => Outcome::Running,
        (false, Some(0)) => Outcome::Done,
        (false, Some(code)) => Outcome::Failed(code),
        (false, None) => Outcome::Ended,
    }
}

impl Outcome {
    pub fn text(self) -> String {
        match self {
            Outcome::Running => "Running".to_owned(),
            Outcome::Done => "Done".to_owned(),
            Outcome::Failed(code) => format!("Failed (exit code {code}): see why below"),
            Outcome::Ended => "Ended: check the text below".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> Server {
        Server {
            id: "s1".into(),
            name: "Windows PC".into(),
            host: "192.0.2.7".into(),
            port: 22,
            user: "me".into(),
        }
    }

    /// An absolute path on the computer running the tests.
    fn abs(rest: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:\\{}", rest.replace('/', "\\")))
        } else {
            PathBuf::from(format!("/{rest}"))
        }
    }

    fn all_there(path: &Path) -> Found {
        if path.extension().is_some() {
            Found::File
        } else {
            Found::Folder
        }
    }

    fn send(items: &[&str], remote: &str) -> TransferForm {
        let mut form = TransferForm::new("s1", Direction::Send, remote, "");
        form.add_items(items.iter().map(|i| abs(i)).collect());
        form
    }

    #[test]
    fn sending_puts_the_local_paths_first_and_the_server_folder_last() {
        let form = send(&["Users/me/a b.docx", "Users/me/MOH"], "Documents/MOH");
        let transfer = form.check(&all_there, None).unwrap();
        let o = scp_options("scp".into(), &pc(), &transfer, None);
        assert_eq!(o.program.as_deref(), Some("scp"));
        let expected = [
            "-P",
            "22",
            "-r",
            "-p",
            "-o",
            "ServerAliveInterval=30",
            "-o",
            "ServerAliveCountMax=3",
            "--",
        ]
        .map(str::to_owned)
        .into_iter()
        .chain([
            abs("Users/me/a b.docx").to_string_lossy().into_owned(),
            abs("Users/me/MOH").to_string_lossy().into_owned(),
            "me@192.0.2.7:Documents/MOH".to_owned(),
        ])
        .collect::<Vec<_>>();
        assert_eq!(o.args, expected);
        assert!(o.env.is_empty());
    }

    #[test]
    fn getting_puts_the_server_path_first_and_the_local_folder_last() {
        let mut form = TransferForm::new("s1", Direction::Get, "ignored", "");
        assert!(
            form.remote.is_empty(),
            "the last sent-to folder isn't a file to get"
        );
        form.remote = " Documents/report.docx ".into();
        form.into = abs("Users/me/Downloads").to_string_lossy().into_owned();
        let transfer = form.check(&all_there, None).unwrap();
        let o = scp_options("scp".into(), &pc(), &transfer, None);
        assert_eq!(
            o.args[9..],
            [
                "me@192.0.2.7:Documents/report.docx".to_owned(),
                abs("Users/me/Downloads").to_string_lossy().into_owned()
            ]
        );
    }

    #[test]
    fn a_blank_server_folder_is_the_home_folder_there() {
        let transfer = send(&["a.txt"], "  ").check(&all_there, None).unwrap();
        assert_eq!(transfer.remote, ".");
        let o = scp_options("scp".into(), &pc(), &transfer, None);
        assert_eq!(o.args.last().unwrap(), "me@192.0.2.7:.");
    }

    #[test]
    fn the_form_refuses_what_scp_could_not_run() {
        let nothing = send(&[], "Documents");
        assert!(
            nothing
                .check(&all_there, None)
                .unwrap_err()
                .contains("Choose the files")
        );

        let gone = send(&["a.txt"], "Documents");
        let err = gone.check(&|_| Found::Missing, None).unwrap_err();
        assert!(err.contains("no longer there"), "{err}");

        // A path that isn't absolute could start with `-` or look like `host:path`.
        let mut relative = send(&[], "Documents");
        relative.items.push(PathBuf::from("-oProxyCommand=x"));
        assert!(relative.check(&all_there, None).is_err());

        let broken = send(&["a.txt"], "Docu\nments");
        assert!(
            broken
                .check(&all_there, None)
                .unwrap_err()
                .contains("line breaks")
        );

        let mut get = TransferForm::new("s1", Direction::Get, "", "");
        get.into = abs("Users/me/Downloads").to_string_lossy().into_owned();
        assert!(
            get.check(&all_there, None)
                .unwrap_err()
                .contains("on the server")
        );
        get.remote = "x.txt".into();
        assert!(get.check(&all_there, None).is_ok());
        // "Save into" has to be a folder that is there.
        assert!(get.check(&|_| Found::File, None).is_err());
        get.into = "Downloads".into();
        assert!(get.check(&all_there, None).is_err());
    }

    #[test]
    fn a_tilde_in_save_into_is_the_home_folder() {
        let home = abs("Users/me");
        let mut get = TransferForm::new("s1", Direction::Get, "", "~/Downloads");
        get.remote = "x.txt".into();
        let transfer = get.check(&all_there, Some(&home)).unwrap();
        assert_eq!(transfer.local, [home.join("Downloads")]);
        assert_eq!(expand_home("~", Some(&home)), home);
        assert_eq!(expand_home("~x", Some(&home)), PathBuf::from("~x"));
    }

    #[test]
    fn a_windows_path_on_the_server_gets_forward_slashes() {
        assert_eq!(
            remote_path(r"C:\Users\me\Documents").unwrap(),
            "C:/Users/me/Documents"
        );
        assert_eq!(remote_path("C:/Users/me").unwrap(), "C:/Users/me");
        // Not a drive: a backslash is an ordinary character in a name elsewhere.
        assert_eq!(remote_path(r"notes\2026").unwrap(), r"notes\2026");
        assert_eq!(remote_path("Documents/MOH").unwrap(), "Documents/MOH");
    }

    #[test]
    fn an_ipv6_host_goes_in_brackets() {
        let mut server = pc();
        server.host = "2001:db8::7".into();
        assert_eq!(on_server(&server, "x"), "me@[2001:db8::7]:x");
        server.host = "[2001:db8::7]".into();
        assert_eq!(on_server(&server, "x"), "me@[2001:db8::7]:x");
    }

    #[test]
    fn picked_items_are_added_once() {
        let mut form = send(&["a.txt"], "");
        form.add_items(vec![abs("a.txt"), abs("b.txt")]);
        assert_eq!(form.items, [abs("a.txt"), abs("b.txt")]);
    }

    #[test]
    fn the_summary_says_what_goes_where() {
        let one = send(&["Users/me/report.docx"], "Documents").check(&all_there, None);
        assert_eq!(
            summary(&one.unwrap(), "Windows PC", None),
            "Sending report.docx to Windows PC (Documents)"
        );
        let many = send(&["a.txt", "b.txt", "MOH"], "").check(&all_there, None);
        assert_eq!(
            summary(&many.unwrap(), "Windows PC", None),
            "Sending 3 items to Windows PC (its home folder)"
        );
        let home = abs("Users/me");
        let get = Transfer {
            direction: Direction::Get,
            local: vec![home.join("Downloads")],
            remote: "Documents/x.docx".into(),
        };
        let text = summary(&get, "Windows PC", Some(&home));
        assert!(
            text.starts_with("Getting Documents/x.docx from Windows PC into ~"),
            "{text}"
        );
        assert_eq!(shown_path(&home, Some(&home)), "~");
        assert_eq!(
            shown_path(&abs("tmp/x"), Some(&home)),
            abs("tmp/x").display().to_string()
        );
    }

    #[test]
    fn the_outcome_reads_the_exit_code() {
        assert_eq!(outcome(true, None), Outcome::Running);
        assert_eq!(outcome(false, Some(0)), Outcome::Done);
        assert_eq!(outcome(false, Some(1)), Outcome::Failed(1));
        assert_eq!(outcome(false, None), Outcome::Ended);
        assert!(Outcome::Failed(1).text().contains("exit code 1"));
    }

    #[test]
    fn scp_is_windows_own_copy_when_it_is_there() {
        let root = OsStr::new(r"C:\Windows");
        let picked = pick_scp(Some(root), &|_| true);
        if cfg!(windows) {
            assert_eq!(picked, r"C:\Windows\System32\OpenSSH\scp.exe");
        } else {
            assert_eq!(picked, "scp");
        }
        assert_eq!(pick_scp(Some(root), &|_| false), "scp");
        assert_eq!(pick_scp(None, &|_| true), "scp");
    }
}
