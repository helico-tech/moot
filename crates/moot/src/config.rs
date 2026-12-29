//! Which file has the settings, what counts of it, and `moot config`, which shows that. docs/design/settings.md, sections 3 to 5.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{self, Path, PathBuf};
use std::process::ExitCode;

use clap::{Arg, ArgMatches, Command};
use moot_api::ErrorCode;
use moot_server::log::{Own, tell};
use moot_server::settings::{self, ALL, Config, ENV_ONLY, Lines, Setting, Shown, Source, Sources, variable};
use moot_server::{provider::Provider, store::Database, uploads::Uploads};

use crate::cli::Failure;
use crate::help;
use crate::serve;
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
}

/// Custom endpoints are not aliases. Do not silently use one with provider credentials.
pub(crate) const ENDPOINTS: &[(&str, &[&str])] = &[
    ("s3", &["AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS", "AWS_ENDPOINT"]),
    ("azure", &["AZURE_STORAGE_ENDPOINT", "AZURE_ENDPOINT"]),
];

pub fn command() -> Command {
    let command = Command::new("config").about("Show the settings that count, and where each came from");
    let details = "Check a start from this terminal, not the running service. This reads settings and secret files and \
                   checks first-start variables without connecting to or initializing storage. The output is not a \
                   complete export. For the running server: moot server check.";
    let command = command.args(options(|_| true));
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
        let mut names: Vec<_> = setting.variables().collect();
        if let Some(alias) = setting.alias() {
            names.push(alias.into());
        }
        Arg::new(setting.key()).long(setting.option()).value_name(setting.form).help(format!(
            "{} [env: {}]{default}",
            setting.help,
            names.join(", ")
        ))
    };
    [config].into_iter().chain(ALL.iter().filter(|setting| which(setting)).map(one)).collect()
}

/// Those of the commands that make a link.
pub fn options_of_a_link() -> Vec<Arg> {
    options(Setting::link)
}

/// The one file that is read.
enum Which {
    /// Its name as somebody wrote it, and how moot found it.
    File(String, &'static str),
    None,
}

/// What counts.
pub struct Found {
    pub config: Config,
    pub database: Option<(Database, bool)>,
    pub uploads: Uploads,
    pub provider: Option<Provider>,
    /// The data folder, including the default. Empty for the demo.
    pub data: PathBuf,
    /// The file, for people.
    pub file: Option<String>,
    /// For server.check: how moot found it, never a path that somebody typed.
    pub config_file: Option<String>,
    shown: Shown,
}

impl Found {
    pub fn sources(&self) -> Vec<(String, String)> {
        let ordinary = ALL.iter().map(|setting| (setting.name, setting.key(), setting.option()));
        let switches = ENV_ONLY.iter().map(|setting| (setting.name, setting.name.into(), setting.option()));
        ordinary
            .chain(switches)
            .filter_map(|(name, key, option)| {
                let from = match &self.shown.get(name)?.1 {
                    Source::Default => return None,
                    Source::Option => format!("--{option}"),
                    Source::Variable(name) => name.clone(),
                    Source::Line(n) => format!("line {n}"),
                };
                Some((key, from))
            })
            .collect()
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

/// Only explicit opt-ins get an entry. `config` checks the variables but has no switches.
fn first_start(serve: Option<&ArgMatches>, from: &Sources<'_>, shown: &mut Shown) -> Result<(), Failure> {
    for setting in ENV_ONLY {
        let name = setting.variable();
        let source = match (from.env)(&name) {
            Some(value) if value != "1" => return Err(wrong(format!("{name} takes 1 on the first start only."))),
            _ if serve.is_some_and(|args| args.get_flag(setting.name)) => Source::Option,
            Some(_) => Source::Variable(name),
            None => continue,
        };
        shown.insert(setting.name, (String::new(), source));
    }
    Ok(())
}

/// None means SQLite. The caller cannot request creation through the link commands.
fn database(config: &Config, initialize: bool) -> Result<Option<(Database, bool)>, String> {
    match config.database.as_str() {
        "sqlite" if config.postgres_url.is_none() && !initialize => return Ok(None),
        "sqlite" => return Err("MOOT_POSTGRES_URL and MOOT_POSTGRES_INIT are only for Postgres.".into()),
        "postgres" => {}
        _ => return Err("MOOT_DATABASE takes sqlite or postgres.".into()),
    }
    let url = config.postgres_url.as_ref().ok_or("Postgres needs postgres_url_file or MOOT_POSTGRES_URL.")?.expose();
    if url.contains(char::is_whitespace) || url.contains(char::is_control) {
        return Err("MOOT_POSTGRES_URL cannot contain white space or control characters.".into());
    }
    let database = Database::parse(url).map_err(|why| format!("MOOT_POSTGRES_URL: {why}"))?;
    Ok(Some((database, initialize)))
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
    if what == For::Serve {
        nearly_settings(notes);
    }
    let (file, config_file, lines) = match which {
        Which::File(file, by) => {
            let lines = read(&file)?;
            if matches!(what, For::Show | For::Serve) {
                who_can_write(&file, notes);
            }
            (Some(file), Some(by.into()), lines)
        }
        Which::None => (None, None, Lines::new()),
    };
    let seen = RefCell::new(notes);
    let from = Sources {
        typed: &|setting| typed(&setting.key()),
        env: &env,
        wants: &|setting| match what {
            For::Serve if is_demo => setting.demo(),
            For::Serve | For::Show => true,
            For::Link => setting.link(),
        },
        whole: &whole,
        open: &|file, in_file| secret(file, in_file, &mut seen.borrow_mut()),
    };
    let (config, mut shown) = settings::choose(&lines, &from).map_err(all_wrong)?;
    let full = !is_demo && what != For::Link;
    if full {
        first_start((what == For::Serve).then_some(args), &from, &mut shown)?;
    }
    let database = database(&config, shown.contains_key("postgres_init")).map_err(wrong)?;
    let uploads = if full {
        for (backend, names) in ENDPOINTS {
            if config.uploads == *backend && names.iter().any(|name| env(name).is_some()) {
                return Err(wrong(format!("{backend} uploads cannot use a custom endpoint.")));
            }
        }
        Uploads::from_config(&config, shown.contains_key("upload_init")).map_err(wrong)?
    } else {
        Uploads::default()
    };
    let provider = config.provider().map_err(wrong)?;
    let notes = seen.into_inner();
    if let Some(file) = file.as_ref().filter(|_| what == For::Serve) {
        for (variable, key, line) in settings::beaten(&lines, &shown, whole) {
            let parts = [Own::name(&variable), Own::name(&key), line.into(), Own::folder(Path::new(file))];
            notes.push(Own::says("{} counts, and not {} in line {} of {}.", &parts));
        }
    }
    let data = match &config.data {
        _ if is_demo => PathBuf::new(),
        Some(data) => data.clone(),
        None => home()?.join(DATA),
    };
    Ok(Found { config, database, uploads, provider, data, file, config_file, shown })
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
        return Ok(Which::File(file, "--config"));
    }
    if data {
        return Ok(Which::None);
    }
    if let Some(file) = variable(&env, "MOOT_CONFIG").map_err(wrong)? {
        return Ok(Which::File(file, "MOOT_CONFIG"));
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
    let real = |file: &Path| file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let is_read = |other: &Path| found.is_some_and(|file| real(file) == real(other));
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

/// The variables `MOOT_…` that are no setting.
fn strangers() -> Vec<String> {
    let known: Vec<_> = settings::variables().collect();
    let mut all: Vec<_> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    all.retain(|name| name.starts_with("MOOT_") && name != "MOOT_CONFIG" && !known.contains(name));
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

/// What a file says. All that is wrong with it is told.
fn read(shown: &str) -> Result<Lines, Failure> {
    let file = Path::new(shown);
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
    // A truncated file must not turn a remote installation into a fresh local one.
    if text.trim_ascii().is_empty() {
        return Err(wrong(format!("{shown} is empty. Remove the file to use the defaults.")));
    }
    settings::parse(&text).map_err(|all| all_wrong(all.into_iter().map(|why| format!("{shown}{why}")).collect()))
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
fn secret(file: &str, in_file: bool, notes: &mut Notes) -> settings::Opened {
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
        open.take(settings::LONGEST as u64 + 1).read_to_end(&mut text).map(|_| text)
    };
    let text = read();
    if is_open {
        let what = "Everybody on this machine can read {}, which has a secret in it. Type: chmod 600 {}";
        let file = Path::new(file);
        notes.push(Own::says(what, &[Own::folder(file), Own::in_a_shell(file)]));
    }
    let text = match text {
        Ok(text) if text.len() > settings::LONGEST => return Err(format!("{shown} is larger than 64 KB")),
        Ok(text) => text,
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
    let mut page = match &found.file {
        Some(file) => format!("# {}\n", plain(file)),
        None => "# No file\n".into(),
    };
    page.push_str(
        "# For a moot that is started from this terminal. One that runs can have others: moot server check\n\
         # Offline check, not a complete export. No storage was contacted or initialized.\n",
    );
    page.push_str(&settings::print(&found.shown, &found.data));
    for name in strangers() {
        let meant = settings::like_variable(&name).map_or_else(String::new, |one| format!(" Did you mean {one}?"));
        page.push_str(&format!("# {} is no setting.{meant}\n", plain(&name)));
    }
    let _ = io::stdout().write_all(page.as_bytes());
    // Not when it cannot be looked at: that is not what somebody asked.
    if serve::running(&found.data) {
        tell("A moot runs there. It can have other settings.");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_start_sources_count_each_opt_in_once_and_never_as_a_file_setting() {
        let from =
            Sources { typed: &|_| None, env: &|_| None, wants: &|_| true, whole: &whole, open: &|_, _| Ok(None) };
        let (config, shown) = settings::choose(&Lines::new(), &from).unwrap();
        let mut found = Found {
            config,
            database: None,
            uploads: Uploads::default(),
            provider: None,
            data: "/data".into(),
            file: None,
            config_file: None,
            shown,
        };
        for setting in ENV_ONLY {
            let variable = setting.variable();
            let flag = format!("--{}", setting.option());
            let args = serve::command().try_get_matches_from(["serve", &flag]).unwrap();
            let supplied = Sources { env: &|name| (name == variable).then(|| "1".into()), ..from };
            first_start(None, &supplied, &mut found.shown).unwrap();
            assert_eq!(found.sources(), [(setting.name.into(), variable.clone())]);
            let page = settings::print(&found.shown, &found.data);
            assert!(page.contains(&format!("# {variable}, not shown\n")));
            assert!(!page.contains("# Required environment:"));
            assert!(settings::parse(page.as_bytes()).unwrap().is_empty());
            assert!(settings::parse(format!("{} = 1", setting.name).as_bytes()).is_err());
            for inputs in [&from, &supplied] {
                found.shown.remove(setting.name);
                first_start(Some(&args), inputs, &mut found.shown).unwrap();
                assert_eq!(found.sources(), [(setting.name.into(), flag.clone())]);
            }
            found.shown.remove(setting.name);
            let invalid = Sources { env: &|name| (name == variable).then(|| "0".into()), ..from };
            assert!(first_start(Some(&args), &invalid, &mut found.shown).is_err());
            assert!(found.sources().is_empty());
        }
    }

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
