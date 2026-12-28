//! Which file has the settings, what counts of it, and `moot config`, which shows that. docs/design/settings.md, sections 3 to 6.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgMatches, Command};
use moot_api::ErrorCode;
use moot_server::log::{Own, tell};
use moot_server::settings::{self, ALL, Config, Lines, Setting, Shown, Source, Sources, quoted, variable};

use crate::cli::Failure;
use crate::help;
use crate::project::{Project, Where, server_in};
use crate::show::plain;

/// The data folder of the OS, from the home folder.
const DATA: &str = if cfg!(target_os = "macos") { "Library/Application Support/moot" } else { ".local/share/moot" };
/// The one of whoever runs moot, from the home folder.
const OWN: &str = ".config/moot/config.toml";
const OF_THE_MACHINE: &str = "/etc/moot/config.toml";

/// The one for everybody on the machine. A test cannot write there, so in a debug build it can name another.
fn of_the_machine() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(file) = env("MOOT_TEST_ETC") {
        return file.into();
    }
    OF_THE_MACHINE.into()
}

/// What a command needs of the settings.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    /// All of them.
    Serve,
    /// All of them, to look at.
    Show,
    /// Where the server is.
    Link,
    /// Where the log is, without opening any secret.
    Logs,
    /// Which data folder to read, without opening any secret.
    Status,
}

/// The settings that `setup-link` and `sign-in-link` need.
const OF_A_LINK: [&str; 3] = ["addr", "data", "url"];

pub fn command() -> Command {
    let command = Command::new("config").about("Show the settings that count, and where each came from");
    let details = "It is about a server that you start from here. It prints a file that says the same, and says what is wrong in yours. \
                   It starts nothing and writes nothing. For the one that runs: moot server check.";
    let command = command.args(options(|setting| setting.name == "data"));
    help::page(command, details, &["moot config", "moot config --config ~/.config/moot/config.toml"], false)
}

/// `--config`, and one for each of these settings.
pub fn options(which: impl Fn(&Setting) -> bool) -> Vec<Arg> {
    let config =
        Arg::new("config").long("config").value_name("file").help("The file with the settings [env: MOOT_CONFIG]");
    let one = |setting: &Setting| {
        let default = match (setting.name, setting.default) {
            ("data", _) => format!(" [default: ~/{DATA}]"),
            (_, "") => String::new(),
            (_, default) => format!(" [default: {default}]"),
        };
        Arg::new(setting.key()).long(setting.option()).value_name(setting.form).help(format!(
            "{} [env: {}]{default}",
            setting.help,
            setting.variable()
        ))
    };
    [config].into_iter().chain(ALL.iter().filter(|setting| which(setting)).map(one)).collect()
}

/// Those of the commands that make a link.
pub fn options_of_a_link() -> Vec<Arg> {
    options(|setting| OF_A_LINK.contains(&setting.name))
}

/// The one file that is read.
enum Which {
    /// Its name as somebody wrote it, and how moot found it.
    File(String, &'static str),
    Project(Project),
    None,
}

/// What counts.
pub struct Found {
    pub config: Config,
    pub place: Where,
    /// The file, for people.
    pub file: Option<String>,
    /// For server.check: how moot found it, never a path that somebody typed.
    pub config_file: Option<String>,
    shown: Shown,
}

impl Found {
    pub fn sources(&self) -> Vec<(String, String)> {
        let source = |setting: &Setting| {
            let from = match &self.shown.get(setting.name)?.1 {
                Source::Default if self.place.project.is_some() && matches!(setting.name, "data" | "log_file") => {
                    "always in a project".into()
                }
                Source::Default => return None,
                Source::Option => format!("--{}", setting.option()),
                Source::Variable(name) => name.clone(),
                Source::Line(n) => format!("line {n}"),
            };
            Some((setting.key(), from))
        };
        ALL.iter().filter_map(source).collect()
    }
}

fn wrong(text: impl Into<String>) -> Failure {
    Failure::here(ErrorCode::Invalid, text)
}

fn all_wrong(mut all: Vec<String>) -> Failure {
    let last = all.pop().unwrap_or_default();
    wrong(last).after(all)
}

fn env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name)
}

/// What may be wrong and does not stop moot: `serve` writes it in its log, and other commands say it.
pub type Notes = Vec<Own>;

/// [`find`] for a command, which has no log.
pub fn look(args: &ArgMatches, what: For) -> Result<Found, Failure> {
    let mut notes = Notes::new();
    let found = find(args, what, &mut notes);
    notes.iter().for_each(|note| tell(plain(&note.to_string())));
    found
}

/// First which file, and then for each setting: option, variable, file, default.
pub fn find(args: &ArgMatches, what: For, notes: &mut Notes) -> Result<Found, Failure> {
    let typed = |name: &str| args.try_get_one::<String>(name).ok().flatten().cloned();
    let is_demo = what == For::Serve && args.get_flag("demo");
    // It reads no file, and never touches the data of anybody.
    let which = if is_demo { Which::None } else { which(typed("config"), typed("data").is_some(), what, notes)? };
    // In a project no variable counts, whatever its name is.
    if what == For::Serve && !matches!(which, Which::Project(_)) {
        nearly_settings(notes);
    }
    let (file, config_file, lines, project) = match which {
        Which::File(file, by) => {
            let lines = read(Path::new(&file), &file, false)?;
            if matches!(what, For::Show | For::Serve) {
                who_can_write(&file, notes);
            }
            (Some(file), Some(by.into()), lines, None)
        }
        // What runs here, not what starts next: a broken config.toml must not hide the last report.
        Which::Project(project) if what == For::Status => (None, None, Lines::new(), Some(project)),
        Which::Project(project) => {
            let (file, lines) = project.settings()?;
            let by = if file == project.config() { ".moot/config.toml" } else { ".moot/settings" };
            (Some(file.display().to_string()), Some(by.into()), lines, Some(project))
        }
        Which::None => (None, None, Lines::new(), None),
    };
    if let Some(project) = project.as_ref().filter(|_| matches!(what, For::Show | For::Serve)) {
        passed_over(project, what, notes);
    }
    let seen = RefCell::new(notes);
    let from = Sources {
        typed: &|setting| typed(&setting.key()),
        env: &|name| env(name).filter(|_| project.is_none()),
        wants: &|setting| match what {
            For::Serve | For::Show => true,
            For::Link => OF_A_LINK.contains(&setting.name),
            For::Logs => setting.name == "log_file",
            For::Status => setting.name == "data",
        },
        whole: &whole,
        open: &|file, in_file| secret(file, in_file, what, &mut seen.borrow_mut()),
    };
    let (mut config, mut shown) = settings::choose(&lines, &from).map_err(all_wrong)?;
    if let Some(project) = &project
        && let Some((text, settings::Source::Default)) = shown.get_mut("log_file")
    {
        let file = project.log();
        *text = file.display().to_string();
        config.log_file = Some(file);
    }
    let notes = seen.into_inner();
    if let Some(file) = file.as_ref().filter(|_| what == For::Serve) {
        for (variable, key, line) in settings::beaten(&lines, &shown, whole) {
            let parts = [Own::name(&variable), Own::name(&key), line.into(), Own::folder(Path::new(file))];
            notes.push(Own::says("{} counts, and not {} in line {} of {}.", &parts));
        }
    }
    let data = match (&project, &config.data) {
        _ if is_demo || what == For::Logs => PathBuf::new(),
        (Some(project), _) => project.data(),
        (None, Some(data)) => data.clone(),
        (None, None) => home()?.join(DATA),
    };
    let place = Where {
        data,
        addr: config.addr.0.clone(),
        addr_is_typed: typed("addr").is_some(),
        url: config.url.as_ref().map(|url| url.0.clone()),
        project,
    };
    Ok(Found { config, place, file, config_file, shown })
}

fn home() -> Result<PathBuf, Failure> {
    std::env::home_dir().ok_or_else(|| wrong("There is no home folder. Say where the data is: --data <folder>"))
}

/// The table of settings.md, section 3. `data`: whether that is typed.
fn which(config: Option<String>, data: bool, what: For, notes: &mut Notes) -> Result<Which, Failure> {
    if let Some(file) = config {
        if file.is_empty() {
            return Err(wrong("--config is empty."));
        }
        return named(file, "--config");
    }
    if data {
        return Ok(Which::None);
    }
    let set = |name| variable(&env, name).map_err(wrong);
    if let Some(project) = Project::find()? {
        if what == For::Status {
            return Ok(Which::Project(project));
        }
        // moot does not guess which one somebody means.
        let other = match (set("MOOT_CONFIG")?, set("MOOT_DATA")?) {
            (Some(file), _) => Some(("MOOT_CONFIG", "--config", file)),
            (None, Some(data)) if !is_same(Path::new(&data), &project.data()) => Some(("MOOT_DATA", "--data", data)),
            _ => None,
        };
        return match other.map(|(name, option, value)| (name, option, quoted(&value))) {
            Some((name, option, value)) => Err(wrong(format!(
                "This folder has a moot of its own, and {name} names {value}. Say which one you mean: {option} {value}, or for \
                 this folder: env -u {name} moot …"
            ))),
            None => Ok(Which::Project(project)),
        };
    }
    if let Some(file) = set("MOOT_CONFIG")? {
        return named(file, "MOOT_CONFIG");
    }
    let own = std::env::home_dir().map(|home| home.join(OWN));
    let mut all = own.into_iter().chain([of_the_machine()]);
    // One that cannot be looked at is there, and stops moot when it is read. But not when even its folder cannot be seen, as with
    // `ProtectHome=yes` in a unit: nobody knows of a file there, and whoever has only variables has none.
    let mut hidden = None;
    let is_there = |file: &PathBuf| match fs::symlink_metadata(file) {
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            let is_there = file.parent().is_some_and(|folder| fs::symlink_metadata(folder).is_ok());
            if !is_there {
                hidden = Some(Own::folder(file));
            }
            is_there
        }
        Err(e) => !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
        Ok(_) => true,
    };
    let found = all.find(is_there);
    if let Some(file) = hidden {
        notes.push(Own::says("moot may not look for {}, so it goes on without that file.", &[file]));
    }
    if matches!(what, For::Show | For::Serve) {
        in_the_other_place(found.as_deref(), notes);
    }
    Ok(found.map_or(Which::None, |file| {
        let by = if file == of_the_machine() { OF_THE_MACHINE } else { "~/.config/moot/config.toml" };
        Which::File(file.display().to_string(), by)
    }))
}

/// moot keeps its logins below `XDG_CONFIG_HOME`, so somebody may write the settings there too. A service does not have that
/// variable, and would read another file than a terminal.
fn in_the_other_place(found: Option<&Path>, notes: &mut Notes) {
    let other = env("XDG_CONFIG_HOME").map(|folder| Path::new(&folder).join("moot/config.toml"));
    let is_read = |other: &Path| found.is_some_and(|found| is_same(found, other));
    if let Some(other) = other.filter(|file| file.is_absolute() && file.exists() && !is_read(file)) {
        let parts = [Own::folder(&other), OWN.into(), OF_THE_MACHINE.into()];
        notes.push(Own::says("moot does not read {}. It looks for ~/{}, and then for {}.", &parts));
    }
}

/// Whoever can write there says where moot sends people to sign in.
fn who_can_write(file: &str, notes: &mut Notes) {
    if fs::metadata(file).is_ok_and(|about| about.permissions().mode() & 0o002 != 0) {
        let what = "Everybody on this machine can write in {}, which has the settings of moot. Type: chmod o-w {}";
        let file = Path::new(file);
        notes.push(Own::says(what, &[Own::folder(file), Own::in_a_shell(file)]));
    }
}

/// That of a project would bring its port, and leave its data.
fn named(file: String, by: &'static str) -> Result<Which, Failure> {
    let whole = path::absolute(&file).unwrap_or_else(|_| file.clone().into());
    // Also by a link, or by a way with `..` in it.
    let real = whole.canonicalize().unwrap_or_else(|_| whole.clone());
    if [whole, real].iter().any(|file| file.parent().is_some_and(Project::is_one)) {
        return Err(wrong(format!("{file} is the file of a project. Go to that folder, and leave {by} out.")));
    }
    Ok(Which::File(file, by))
}

/// The data folder of a project is not there before the first start, and the folder around it is.
fn is_same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| {
        let path = path::absolute(path).unwrap_or_else(|_| path.into());
        path.canonicalize()
            .ok()
            .or_else(|| Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?)))
            .unwrap_or(path)
    };
    real(one) == real(other)
}

/// The variables `MOOT_…` that are no setting.
fn strangers() -> Vec<String> {
    let is_known =
        |name: &str| name == "MOOT_CONFIG" || ALL.iter().any(|setting| setting.variables().any(|one| one == name));
    let mut all: Vec<_> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    all.retain(|name| name.starts_with("MOOT_") && !is_known(name));
    all.sort_unstable();
    all
}

/// Says which of them may be a typing mistake. Not the others: Kubernetes sets some for each Service called `moot`.
fn nearly_settings(notes: &mut Notes) {
    for name in strangers() {
        if let Some(meant) = settings::like_variable(&name) {
            let parts = [Own::name(&name), Own::name(&meant)];
            notes.push(Own::says("{} is no setting, so it does nothing. Did you mean {}?", &parts));
        }
    }
}

/// In a project no variable counts. Whoever has some set may wonder.
fn passed_over(project: &Project, what: For, notes: &mut Notes) {
    let mut names = Vec::new();
    let mut options = Vec::new();
    for setting in ALL {
        for name in setting.variables() {
            let Some(text) = env(&name) else { continue };
            let is_agreed = setting.name == "data" && is_same(Path::new(&text), &project.data());
            if !is_agreed && !text.to_string_lossy().trim().is_empty() {
                names.push(name);
                options.push(format!("--{}", setting.option()));
            }
        }
    }
    if names.is_empty() {
        return;
    }
    let count = options.len();
    options.dedup();
    let options: Vec<_> = options.iter().map(|one| Own::name(one)).collect();
    let mut parts = vec![Own::list(&names.iter().map(|one| Own::name(one)).collect::<Vec<_>>())];
    let sentence = match what {
        For::Serve => {
            parts.push(if count == 1 { "it".into() } else { "them".into() });
            parts.push(Own::words(&options));
            "In a project variables do not count, so moot passes over {}. Type {}: {}"
        }
        _ => "In a project variables do not count, so moot passes over {}.",
    };
    notes.push(Own::says(sentence, &parts));
}

/// What a file says. `shown`: its name, for people. All that is wrong with it is told.
pub fn read(file: &Path, shown: &str, project: bool) -> Result<Lines, Failure> {
    let text = match fs::metadata(file) {
        Ok(about) if about.is_dir() => {
            return Err(wrong(format!(
                "{shown} is a folder. Docker makes one when the file is not there on the host."
            )));
        }
        Ok(about) if !about.is_file() => return Err(wrong(format!("{shown} is no file."))),
        // One byte more, and it is too large.
        Ok(_) => File::open(file).and_then(|file| {
            let mut text = Vec::new();
            file.take(settings::LONGEST as u64 + 1).read_to_end(&mut text).map(|_| text)
        }),
        Err(e) => Err(e),
    };
    let text = text.map_err(|e| match e.kind() {
        ErrorKind::NotFound => wrong(format!("{shown} is not there.")),
        ErrorKind::PermissionDenied => {
            // It counts for everybody on the machine, also for who only wants to try moot.
            let own = if file == of_the_machine() { " For a moot of your own: moot serve --data <folder>" } else { "" };
            wrong(format!("{}{own}", cannot_read(shown)))
        }
        _ => wrong(format!("Cannot read {shown}: {e}")),
    })?;
    settings::parse(&text, project)
        .map_err(|all| all_wrong(all.into_iter().map(|why| format!("{shown}{why}")).collect()))
}

fn cannot_read(file: &str) -> String {
    format!("moot cannot read {file}. It runs as {}. Give the file to that user.", user())
}

/// Who runs this process, as `id` says it: std does not know. The name is missing in a container that got only a number.
pub fn user() -> String {
    let id = |what| {
        let out = std::process::Command::new("id").arg(what).output().ok().filter(|out| out.status.success())?;
        Some(String::from_utf8(out.stdout).ok()?.trim().to_string())
    };
    match (id("-un"), id("-u")) {
        (Some(name), Some(number)) => format!("the user {name} ({number})"),
        (None, Some(number)) => format!("the user {number}"),
        _ => "another user".into(),
    }
}

/// A path from the folder where moot runs, and in a file from the home folder.
fn whole(text: &str, in_file: bool) -> Result<String, String> {
    let path = match text.strip_prefix("~/").filter(|_| in_file) {
        Some(rest) => std::env::home_dir().ok_or("there is no home folder")?.join(rest),
        None => path::absolute(text).map_err(|e| e.to_string())?,
    };
    path.into_os_string().into_string().map_err(|_| "this is no text that moot can read (UTF-8)".into())
}

/// Whether others can read it. In a container, where the secrets stand there, there are none.
fn is_everybodys(file: &str, mode: u32) -> bool {
    mode & 0o004 != 0 && !Path::new(file).starts_with("/run/secrets")
}

/// The secret in this file. Nothing here says what stands in it. `in_file`: `config.toml` names it, where only a path can stand.
fn secret(file: &str, in_file: bool, what: For, notes: &mut Notes) -> settings::Opened {
    let is_of_systemd = Path::new(file).starts_with("/run/credentials");
    // Somebody may have written the secret itself here, and then this is no file. In `config.toml` too: it can begin with `/`.
    let is_there = is_of_systemd || fs::symlink_metadata(file).is_ok();
    let shown = if in_file || is_there { file } else { "that file" };
    let mut is_open = false;
    let mut read = || {
        let open = File::open(file)?;
        let about = open.metadata()?;
        // Not a folder that somebody named by mistake: its owner could not go into it any more.
        is_open = about.is_file() && is_everybodys(file, about.permissions().mode());
        let mut text = Vec::new();
        open.take(settings::LONGEST as u64).read_to_end(&mut text).map(|_| text)
    };
    let text = read();
    if is_open {
        let what = "Everybody on this machine can read {}, which has a secret in it. Type: chmod 600 {}";
        let file = Path::new(file);
        notes.push(Own::says(what, &[Own::folder(file), Own::in_a_shell(file)]));
    }
    let text = match text {
        Ok(text) => text,
        // Whoever only looks need not be who runs moot, and that folder is there only while the service runs.
        Err(e) if what == For::Show && (e.kind() == ErrorKind::PermissionDenied || is_of_systemd) => {
            let shown = if in_file || is_there { Own::folder(Path::new(file)) } else { "that file".into() };
            notes.push(Own::says("Only whoever runs moot can read {}, so nobody looked at what is in it.", &[shown]));
            return Ok(None);
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(cannot_read(shown)),
        Err(_) if !is_there => {
            return Err("there is no such file. Write the path of a file here, and not the secret itself.".into());
        }
        Err(e) => return Err(format!("cannot read {file}: {e}")),
    };
    let text = String::from_utf8(text).map_err(|_| format!("{file} is no text that moot can read (UTF-8)"))?;
    match text.trim_end() {
        "" => Err(format!("{file} is empty")),
        text => Ok(Some(text.into())),
    }
}

/// `moot config`.
pub fn run(args: &ArgMatches) -> ExitCode {
    let found = match look(args, For::Show) {
        Ok(found) => found,
        Err(failure) => return failure.print(false),
    };
    let place = &found.place;
    let mut page = match &found.file {
        Some(file) => format!("# {}\n", plain(file)),
        None => "# No file\n".into(),
    };
    page.push_str(
        "# For a moot that is started from this terminal. One that runs can have others: moot server check\n",
    );
    page.push_str(&settings::print(&found.shown, &place.data, place.project.is_some()));
    for name in strangers() {
        let meant = settings::like_variable(&name).map_or_else(String::new, |one| format!(" Did you mean {one}?"));
        page.push_str(&format!("# {} is no setting.{meant}\n", plain(&name)));
    }
    let _ = io::stdout().write_all(page.as_bytes());
    // Not when it cannot be looked at: that is not what somebody asked.
    if server_in(&place.data).is_ok_and(|held| held.is_some()) {
        tell("A moot runs there. It can have other settings.");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kubernetes and Docker give it 0644 there.
    #[test]
    fn who_can_read_a_secret() {
        for (file, mode, is) in [
            ("/etc/moot/oidc-secret", 0o644, true),
            ("/etc/moot/oidc-secret", 0o640, false),
            ("/etc/moot/oidc-secret", 0o600, false),
            ("/run/secrets/oidc", 0o644, false),
            ("/run/secrets-of-mine/oidc", 0o644, true),
        ] {
            assert_eq!(is_everybodys(file, mode), is, "{file} {mode:o}");
        }
    }
}
