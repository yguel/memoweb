//! Command line front end for memoweb.
//!
//! The graphical interface is the one meant for daily use; this front end
//! exists so every operation can be exercised without a toolkit, which makes
//! it the natural place to diagnose a problem or to drive memoweb from a
//! script. Both front ends share the whole of their behaviour: they build the
//! platform adapters and then speak only to
//! [`memoweb_core::service::SessionManager`].

// This project requires explicit `return` on every value-returning expression.
// See CLAUDE.md, "Code style".
#![deny(clippy::implicit_return)]
#![allow(clippy::needless_return)]
#![allow(unused_braces)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use memoweb_core::model::SessionSnapshot;
use memoweb_core::service::{self, Progress, RestoreScope, SessionManager};
use memoweb_core::{store, Config};
use memoweb_linux::Platform;

/// Text printed for `--help`.
const USAGE: &str = "\
memoweb-cli - inspect, save and restore browser windows across virtual desktops

USAGE:
    memoweb-cli <COMMAND> [OPTIONS]

COMMANDS:
    list                      Show the windows and tabs open right now
    desktops                  Show the virtual desktops
    diagnose                  Report what memoweb can and cannot see
    save [DIRECTORY]          Capture and write a dated snapshot
    show FILE                 Summarise a saved snapshot
    sessions [DIRECTORY]      List the saved sessions, favourites first
    name FILE [NAME]          Give a session a name, or drop it if NAME is
                              left out, so the date is shown again
    favourite FILE [on|off]   Mark a session as a favourite (default on)
    forget FILE               Delete a saved session for good
    windows FILE [--enable WHICH] [--disable WHICH] [--remove WHICH]
                              Turn windows of a saved session on or off, or
                              take them out; a disabled window stays in the
                              file but is skipped when restoring
    groups FILE               List the groups of a session
    tags FILE                 List the tags of a session
    group FILE [NAME] --windows WHICH
                              Put windows in a group, or take them out of
                              theirs when NAME is left out
    group FILE --rename OLD NEW
                              Rename a group, keeping its windows together
    tag FILE NAME --windows WHICH [--remove]
                              Add a tag to windows, or take it off them
    tag FILE NAME --drop      Take a tag off every window

WHICH names windows, in any of these ways:
    1,2,5                     by identifier, as `windows` and `show` list them
    all                       every window of the session
    group:NAME                every window of that group
    tag:NAME                  every window carrying that tag
    restore FILE [--desktops 1,2] [--windows WHICH] [--dry-run]
                              Reopen a whole snapshot, or only part of it
    apply FILE [--dry-run] [--no-snapshot] [DIRECTORY]
                              Make the screen match the session: open every
                              switched-on window that is not open, close the
                              browser windows the session does not hold.
                              What is open is saved first, into a `rescue`
                              folder, unless --no-snapshot says otherwise
    close FILE --windows WHICH [--no-snapshot] [DIRECTORY]
                              Save, then close the windows on screen that
                              these windows of the session stand for
    close-all-except DESKTOP [DIRECTORY]
                              Save, then close every browser window that is
                              not on DESKTOP

OPTIONS:
    -h, --help                Show this help
";

fn main() -> ExitCode {
    restore_sigpipe();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    return match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    };
}

/// Let the process die quietly when its output is no longer read.
///
/// Rust ignores `SIGPIPE`, so a write to a closed pipe returns an error and
/// `println!` panics. For a program meant to be piped into `head` or `grep`
/// that turns an ordinary end of output into a crash report, so the default
/// handler is put back.
fn restore_sigpipe() {
    // Safety: setting a signal disposition to the default is sound, and this
    // runs before any thread is started.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

/// Parse the arguments and carry out the requested command.
fn run() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = arguments.first() else {
        print!("{USAGE}");
        return Ok(());
    };

    return match command.as_str() {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "list" => list(),
        "desktops" => desktops(),
        "diagnose" => diagnose(),
        "save" => save(arguments.get(1).map(PathBuf::from)),
        "show" => {
            let path = arguments.get(1).context("show needs a file")?;
            show(Path::new(path))
        }
        "sessions" => sessions(arguments.get(1).map(PathBuf::from)),
        "name" => {
            let path = arguments.get(1).context("name needs a file")?;
            name(Path::new(path), arguments.get(2).cloned())
        }
        "favourite" => {
            let path = arguments.get(1).context("favourite needs a file")?;
            favourite(Path::new(path), arguments.get(2).map(String::as_str))
        }
        "forget" => {
            let path = arguments.get(1).context("forget needs a file")?;
            forget(Path::new(path))
        }
        "windows" => windows(&arguments[1..]),
        "groups" => {
            let path = arguments.get(1).context("groups needs a file")?;
            labels(Path::new(path), LabelKind::Group)
        }
        "tags" => {
            let path = arguments.get(1).context("tags needs a file")?;
            labels(Path::new(path), LabelKind::Tag)
        }
        "group" => group(&arguments[1..]),
        "tag" => tag(&arguments[1..]),
        "restore" => restore(&arguments[1..]),
        "apply" => apply(&arguments[1..]),
        "close" => close(&arguments[1..]),
        "close-all-except" => close_all_except(&arguments[1..]),
        other => bail!("unknown command {other:?}; try --help"),
    };
}

/// Build the platform adapters, with a readable message when X11 is missing.
fn platform() -> Result<Platform> {
    return Platform::discover().context(
        "cannot reach the desktop; memoweb needs an X11 session \
         (it cannot work under Wayland)",
    );
}

/// Capture the current state.
fn capture() -> Result<(Platform, SessionSnapshot)> {
    let platform = platform()?;
    let snapshot = {
        let manager = SessionManager::new(
            &platform.window_manager,
            platform.sources(),
            &platform.launcher,
            &platform.clock,
            &platform.sleeper,
        );
        manager.capture()?
    };
    return Ok((platform, snapshot));
}

/// Print every window, grouped by desktop.
fn list() -> Result<()> {
    let (_platform, snapshot) = capture()?;
    print_snapshot(&snapshot);
    return Ok(());
}

/// Print a snapshot, grouped by desktop, with a summary at the end.
fn print_snapshot(snapshot: &SessionSnapshot) {
    let mut by_desktop: BTreeMap<Option<u32>, Vec<&memoweb_core::BrowserWindow>> = BTreeMap::new();
    for window in &snapshot.windows {
        by_desktop.entry(window.desktop).or_default().push(window);
    }

    for (desktop, windows) in &by_desktop {
        let heading = match desktop {
            Some(index) => {
                let name = snapshot.desktop_name(*index).unwrap_or("unnamed");
                format!("desktop {index} ({name})")
            }
            None => "no desktop (not matched on screen)".to_string(),
        };
        println!("\n=== {heading} - {} window(s) ===", windows.len());
        for window in windows {
            println!(
                "  [{}] {} - {} tab(s)",
                window.id,
                window.display_title(),
                window.tabs.len()
            );
            for tab in &window.tabs {
                let active = if window.active_tab == Some(tab.index) {
                    "*"
                } else {
                    " "
                };
                let recovered = if tab.was_wrapped() {
                    " (recovered)"
                } else {
                    ""
                };
                println!("     {active} {}{recovered}", tab.url);
            }
        }
    }

    let (joined, session_only, wm_only) = service::origin_counts(snapshot);
    println!(
        "\n{} window(s), {} tab(s); matched {joined}, session file only {session_only}, \
         window manager only {wm_only}; {} address(es) recovered from an extension",
        snapshot.window_count(),
        snapshot.tab_count(),
        snapshot.wrapped_tab_count()
    );
}

/// Print the virtual desktops.
fn desktops() -> Result<()> {
    let platform = platform()?;
    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );
    let current = manager.current_desktop()?;
    for desktop in manager.desktops()? {
        let marker = if desktop.index == current { "*" } else { " " };
        println!("{marker} {:>3}  {}", desktop.index, desktop.name);
    }
    return Ok(());
}

/// Report what memoweb can see, to make a misconfiguration obvious.
fn diagnose() -> Result<()> {
    let locations = memoweb_linux::Locations::discover();
    println!("home                  {}", locations.home.display());
    println!("settings              {}", locations.config_file.display());
    println!(
        "default save folder   {}",
        locations.default_save_directory.display()
    );

    println!("\nchrome profiles:");
    let profiles = memoweb_linux::chrome_profiles(&locations.home);
    if profiles.is_empty() {
        println!("  none found");
    }
    for profile in &profiles {
        let session = profile
            .current_session_file()
            .map(|path| return path.display().to_string())
            .unwrap_or_else(|| return "no session file".to_string());
        println!("  {:<12} {}", profile.name, session);
    }

    match platform() {
        Ok(platform) => {
            println!("\nx11                   connected");
            println!("browsers              {:?}", platform.browser_labels());
            let (_, snapshot) = capture()?;
            let (joined, session_only, wm_only) = service::origin_counts(&snapshot);
            println!(
                "windows               {} ({} matched, {} session only, {} on screen only)",
                snapshot.window_count(),
                joined,
                session_only,
                wm_only
            );
            println!("tabs                  {}", snapshot.tab_count());
            println!("recovered addresses   {}", snapshot.wrapped_tab_count());
        }
        Err(error) => println!("\nx11                   unavailable: {error:#}"),
    }
    return Ok(());
}

/// Capture and write a snapshot.
fn save(directory: Option<PathBuf>) -> Result<()> {
    let platform = platform()?;
    let target =
        directory.unwrap_or_else(|| return platform.locations.default_save_directory.clone());
    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );
    let (snapshot, path) = manager.capture_and_save(&target)?;
    println!(
        "saved {} window(s) and {} tab(s) to {}",
        snapshot.window_count(),
        snapshot.tab_count(),
        path.display()
    );
    return Ok(());
}

/// Summarise a snapshot already on disk.
fn show(path: &Path) -> Result<()> {
    let snapshot = store::load(path)?;
    println!(
        "{}{}",
        snapshot.display_name(),
        if snapshot.favourite {
            "  (favourite)"
        } else {
            ""
        }
    );
    let disabled = snapshot.window_count() - snapshot.enabled_window_count();
    if disabled > 0 {
        println!("{disabled} window(s) disabled: they stay in the file but are not restored");
    }
    println!(
        "captured {} on {}",
        snapshot.captured_at,
        if snapshot.hostname.is_empty() {
            "an unknown host"
        } else {
            &snapshot.hostname
        }
    );
    print_snapshot(&snapshot);
    return Ok(());
}

/// The folder sessions are read from when none is named: the configured one,
/// falling back to the standard location. Asked without X11 on purpose, so
/// the library can be managed from a machine with no display.
fn save_directory(directory: Option<PathBuf>) -> PathBuf {
    if let Some(directory) = directory {
        return directory;
    }
    let locations = memoweb_linux::Locations::discover();
    let fallback = locations.default_save_directory.clone();
    return match memoweb_core::Config::load(&locations.config_file, fallback.clone()) {
        Ok(config) => config.save_directory,
        Err(_) => fallback,
    };
}

/// List the saved sessions.
fn sessions(directory: Option<PathBuf>) -> Result<()> {
    let directory = save_directory(directory);
    let entries = store::list(&directory)
        .with_context(|| return format!("cannot list {}", directory.display()))?;
    if entries.is_empty() {
        println!("no session in {}", directory.display());
        return Ok(());
    }

    println!("{}", directory.display());
    for entry in &entries {
        let mark = if entry.favourite { "*" } else { " " };
        let windows = match entry.enabled_window_count == entry.window_count {
            true => format!("{} window(s)", entry.window_count),
            false => format!(
                "{}/{} window(s) enabled",
                entry.enabled_window_count, entry.window_count
            ),
        };
        println!(
            "{mark} {:<28} {windows}, {} tab(s)  {}",
            entry.display_name(),
            entry.tab_count,
            entry.file_name()
        );
    }
    println!("\n{} session(s); * marks a favourite", entries.len());
    return Ok(());
}

/// Give a session a name, or take its name away.
fn name(path: &Path, name: Option<String>) -> Result<()> {
    let snapshot = store::load(path)?;
    let chosen = name
        .map(|text| return text.trim().to_string())
        .filter(|text| return !text.is_empty());
    let entry = store::update_metadata(path, chosen, snapshot.favourite)?;
    println!(
        "{} is now called {}",
        entry.file_name(),
        entry.display_name()
    );
    return Ok(());
}

/// Mark a session as a favourite, or unmark it.
fn favourite(path: &Path, choice: Option<&str>) -> Result<()> {
    let wanted = match choice {
        None | Some("on" | "yes" | "true") => true,
        Some("off" | "no" | "false") => false,
        Some(other) => bail!("expected on or off, got {other:?}"),
    };
    let snapshot = store::load(path)?;
    let entry = store::update_metadata(path, snapshot.name.clone(), wanted)?;
    let state = if entry.favourite {
        "a favourite"
    } else {
        "no longer a favourite"
    };
    println!("{} is {state}", entry.display_name());
    return Ok(());
}

/// Delete a saved session.
fn forget(path: &Path) -> Result<()> {
    // Loaded first so a typo in the path fails before anything is removed.
    let snapshot = store::load(path)?;
    store::delete(path)?;
    println!(
        "deleted {} ({} window(s))",
        snapshot.display_name(),
        snapshot.window_count()
    );
    return Ok(());
}

/// Turn windows of a saved session on or off, or take them out.
fn windows(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("windows needs a file")?;
    let path = Path::new(path);
    let mut snapshot = store::load(path)?;

    let mut enable: Vec<u32> = Vec::new();
    let mut disable: Vec<u32> = Vec::new();
    let mut remove: Vec<u32> = Vec::new();
    let mut index = 1;
    while index < arguments.len() {
        let option = arguments[index].as_str();
        if !matches!(option, "--enable" | "--disable" | "--remove") {
            bail!("unknown option {option:?}");
        }
        let list = arguments
            .get(index + 1)
            .with_context(|| return format!("{option} needs a list such as 1,2,5"))?;
        let chosen = select_windows(&snapshot, list)?;
        let target = match option {
            "--enable" => &mut enable,
            "--disable" => &mut disable,
            _ => &mut remove,
        };
        *target = chosen;
        index += 2;
    }

    if enable.is_empty() && disable.is_empty() && remove.is_empty() {
        // Nothing to change: report the state instead of rewriting the file.
        for window in &snapshot.windows {
            let mark = if window.enabled { "on " } else { "off" };
            let mut labels = String::new();
            if let Some(group) = &window.group {
                labels.push_str(&format!("  [{group}]"));
            }
            if !window.tags.is_empty() {
                labels.push_str(&format!("  #{}", window.tags.join(" #")));
            }
            println!("{mark} [{}] {}{labels}", window.id, window.summary());
        }
        return Ok(());
    }

    let mut changed = 0;
    for id in enable {
        match snapshot.set_window_enabled(id, true) {
            true => changed += 1,
            false => bail!("no window {id} in this session"),
        }
    }
    for id in disable {
        match snapshot.set_window_enabled(id, false) {
            true => changed += 1,
            false => bail!("no window {id} in this session"),
        }
    }
    for id in remove {
        match snapshot.remove_window(id) {
            true => changed += 1,
            false => bail!("no window {id} in this session"),
        }
    }

    store::save_as(&snapshot, path)?;
    println!(
        "{changed} change(s) written to {}; {} of {} window(s) will be restored",
        path.display(),
        snapshot.enabled_window_count(),
        snapshot.window_count()
    );
    return Ok(());
}

/// Work out which windows of `snapshot` a selector names.
///
/// Identifiers are exact but tedious to type for a dozen windows, which is
/// the point of groups and tags; one spelling covers both, so every command
/// that takes windows takes them in any of these forms.
fn select_windows(snapshot: &SessionSnapshot, text: &str) -> Result<Vec<u32>> {
    let text = text.trim();
    if text == "all" {
        return Ok(snapshot
            .windows
            .iter()
            .map(|window| return window.id)
            .collect());
    }
    if let Some(name) = text.strip_prefix("group:") {
        let found = snapshot.windows_in_group(name.trim());
        if found.is_empty() {
            bail!("no window is in the group {:?}", name.trim());
        }
        return Ok(found);
    }
    if let Some(name) = text.strip_prefix("tag:") {
        let found = snapshot.windows_with_tag(name.trim());
        if found.is_empty() {
            bail!("no window carries the tag {:?}", name.trim());
        }
        return Ok(found);
    }

    let mut identifiers = Vec::new();
    for piece in text.split(',') {
        let piece = piece.trim();
        if piece.is_empty() {
            continue;
        }
        identifiers.push(
            piece
                .parse::<u32>()
                .with_context(|| return format!("{piece:?} is not a window identifier"))?,
        );
    }
    if identifiers.is_empty() {
        bail!("no window named by {text:?}");
    }
    return Ok(identifiers);
}

/// Whether a command is working on groups or on tags.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelKind {
    /// A window belongs to one group.
    Group,
    /// A window carries any number of tags.
    Tag,
}

/// List the groups, or the tags, of a session.
fn labels(path: &Path, kind: LabelKind) -> Result<()> {
    let snapshot = store::load(path)?;
    let (names, what) = match kind {
        LabelKind::Group => (snapshot.groups(), "group"),
        LabelKind::Tag => (snapshot.tags(), "tag"),
    };
    if names.is_empty() {
        println!("no {what} in {}", snapshot.display_name());
        return Ok(());
    }
    for name in &names {
        let ids = match kind {
            LabelKind::Group => snapshot.windows_in_group(name),
            LabelKind::Tag => snapshot.windows_with_tag(name),
        };
        let on = snapshot
            .windows
            .iter()
            .filter(|window| return ids.contains(&window.id) && window.enabled)
            .count();
        println!("{:<24} {on}/{} window(s) enabled", name, ids.len());
    }
    let ungrouped = snapshot
        .windows
        .iter()
        .filter(|window| {
            return match kind {
                LabelKind::Group => window.group.is_none(),
                LabelKind::Tag => window.tags.is_empty(),
            };
        })
        .count();
    if ungrouped > 0 {
        println!("\n{ungrouped} window(s) with no {what}");
    }
    return Ok(());
}

/// Put windows in a group, take them out of one, or rename a group.
fn group(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("group needs a file")?;
    let path = Path::new(path);
    let mut snapshot = store::load(path)?;

    if arguments.get(1).map(String::as_str) == Some("--rename") {
        let old = arguments.get(2).context("--rename needs the old name")?;
        let new = arguments.get(3).context("--rename needs the new name")?;
        let changed = snapshot.rename_group(old, new);
        if changed == 0 {
            bail!("no window is in the group {old:?}");
        }
        store::save_as(&snapshot, path)?;
        println!("{changed} window(s) moved from {old:?} to {new:?}");
        return Ok(());
    }

    // The name comes before the options, and may be left out to clear.
    let mut name: Option<String> = None;
    let mut which: Option<String> = None;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--windows" => {
                which = Some(
                    arguments
                        .get(index + 1)
                        .context("--windows needs a list such as 1,2 or tag:today")?
                        .clone(),
                );
                index += 2;
            }
            other if name.is_none() && !other.starts_with("--") => {
                name = Some(other.to_string());
                index += 1;
            }
            other => bail!("unknown option {other:?}"),
        }
    }

    let which = which.context("group needs --windows; try --windows all")?;
    let ids = select_windows(&snapshot, &which)?;
    let changed = snapshot.set_group(&ids, name.as_deref());
    store::save_as(&snapshot, path)?;
    match name {
        Some(name) => println!("{changed} window(s) put in {name:?}"),
        None => println!("{changed} window(s) taken out of their group"),
    }
    return Ok(());
}

/// Add a tag to windows, take it off some of them, or drop it entirely.
fn tag(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("tag needs a file")?;
    let path = Path::new(path);
    let name = arguments.get(1).context("tag needs a name")?;
    if name.starts_with("--") {
        bail!("tag needs a name before its options");
    }
    let mut snapshot = store::load(path)?;

    let mut which: Option<String> = None;
    let mut remove = false;
    let mut drop = false;
    let mut index = 2;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--windows" => {
                which = Some(
                    arguments
                        .get(index + 1)
                        .context("--windows needs a list such as 1,2 or group:Reading")?
                        .clone(),
                );
                index += 2;
            }
            "--remove" => {
                remove = true;
                index += 1;
            }
            "--drop" => {
                drop = true;
                index += 1;
            }
            other => bail!("unknown option {other:?}"),
        }
    }

    if drop {
        let changed = snapshot.drop_tag(name);
        store::save_as(&snapshot, path)?;
        println!("{name:?} taken off {changed} window(s)");
        return Ok(());
    }

    let which = which.context("tag needs --windows, or --drop to take it off everything")?;
    let ids = select_windows(&snapshot, &which)?;
    let changed = match remove {
        true => snapshot.remove_tag(&ids, name),
        false => snapshot.add_tag(&ids, name),
    };
    store::save_as(&snapshot, path)?;
    let verb = if remove { "taken off" } else { "put on" };
    println!("{name:?} {verb} {changed} window(s)");
    return Ok(());
}

/// Reopen a snapshot, in whole or in part.
fn restore(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("restore needs a file")?;
    let snapshot = store::load(Path::new(path))?;

    let mut scope = RestoreScope::Everything;
    let mut dry_run = false;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--desktops" => {
                let list = arguments
                    .get(index + 1)
                    .context("--desktops needs a list such as 1,2,5")?;
                scope = RestoreScope::desktops(parse_desktop_list(list)?);
                index += 2;
            }
            "--windows" => {
                let which = arguments
                    .get(index + 1)
                    .context("--windows needs a list such as 1,2, group:Reading or tag:today")?;
                scope = RestoreScope::windows(select_windows(&snapshot, which)?);
                index += 2;
            }
            "--dry-run" => {
                dry_run = true;
                index += 1;
            }
            other => bail!("unknown option {other:?}"),
        }
    }

    // The same two conditions the restore itself applies, so a dry run
    // never promises a window that would in fact be skipped.
    let selected: Vec<&memoweb_core::BrowserWindow> = snapshot
        .windows
        .iter()
        .filter(|window| return window.enabled && scope.includes(window))
        .collect();

    if dry_run {
        let skipped = snapshot
            .windows
            .iter()
            .filter(|window| return !window.enabled && scope.includes(window))
            .count();
        println!("would reopen {} window(s):", selected.len());
        for window in selected {
            let desktop = match window.desktop {
                Some(index) => format!("desktop {index:>3}"),
                None => "no desktop ".to_string(),
            };
            println!(
                "  {desktop}  {} tab(s)  {}",
                window.tabs.len(),
                window.display_title()
            );
        }
        if skipped > 0 {
            println!("\n{skipped} window(s) in range are switched off and would be skipped");
        }
        return Ok(());
    }

    let platform = platform()?;
    let config = load_config(&platform)?;
    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );

    let report = manager.restore(&snapshot, &scope, &config, |progress| {
        if let Progress::OpeningWindow {
            index,
            total,
            title,
        } = progress
        {
            println!("[{}/{total}] {title}", index + 1);
        }
    })?;

    println!(
        "placed {}, opened without placement {}, failed {}",
        report.placed(),
        report.opened_but_not_placed(),
        report.failed()
    );
    if !report.browser_was_running {
        eprintln!(
            "note: the browser was not running, so starting it reopened its own last session \
             as well; windows you did not ask for may have appeared alongside these"
        );
    }
    return Ok(());
}

/// Make the screen match a session.
fn apply(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("apply needs a file")?;
    let snapshot =
        store::load(Path::new(path)).with_context(|| return format!("cannot read {path}"))?;

    let mut dry_run = false;
    let mut rescue = true;
    let mut directory: Option<PathBuf> = None;
    for argument in &arguments[1..] {
        match argument.as_str() {
            "--dry-run" => dry_run = true,
            "--no-snapshot" => rescue = false,
            other if other.starts_with("--") => bail!("unknown option {other:?}"),
            other => directory = Some(PathBuf::from(other)),
        }
    }

    let platform = platform()?;
    let config = load_config(&platform)?;
    let directory = directory.unwrap_or_else(|| return config.rescue_directory());
    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );

    if dry_run {
        let plan = manager.plan_apply(&snapshot)?;
        println!(
            "would open {}, close {}, leave {} as they are",
            plan.open.len(),
            plan.close.len(),
            plan.keep
        );
        for window in snapshot
            .windows
            .iter()
            .filter(|window| return plan.open.contains(&window.id))
        {
            println!("  open   {}", window.display_title());
        }
        for id in &plan.close {
            println!("  close  {id}");
        }
        if plan.unreadable > 0 {
            println!(
                "\n{} browser window(s) could not be read and would be left alone",
                plan.unreadable
            );
        }
        if plan.cold_start {
            println!(
                "\nno browser window is open, so there is nothing to compare with yet. \
                 `apply` would start the browser with one window of the session, wait for it \
                 to finish reopening its own last session, and only then close what this \
                 session does not hold."
            );
        }
        return Ok(());
    }

    let rescue = rescue.then_some(directory.as_path());
    let report = manager.apply(&snapshot, &config, rescue, |progress| {
        if let Progress::OpeningWindow {
            index,
            total,
            title,
        } = progress
        {
            println!("[{}/{total}] {title}", index + 1);
        }
    })?;
    println!("{}", report.rescue());
    println!("{}", report.summary());
    for (window, reason) in &report.failures {
        eprintln!("  could not close {window}: {reason}");
    }
    return Ok(());
}

/// Save, then close the windows on screen that a selection stands for.
fn close(arguments: &[String]) -> Result<()> {
    let path = arguments.first().context("close needs a file")?;
    let snapshot =
        store::load(Path::new(path)).with_context(|| return format!("cannot read {path}"))?;

    let mut scope: Option<RestoreScope> = None;
    let mut rescue = true;
    let mut directory: Option<PathBuf> = None;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--no-snapshot" => {
                rescue = false;
                index += 1;
            }
            "--windows" => {
                let which = arguments
                    .get(index + 1)
                    .context("--windows needs a selection")?;
                scope = Some(RestoreScope::windows(select_windows(&snapshot, which)?));
                index += 2;
            }
            other if other.starts_with("--") => bail!("unknown option {other:?}"),
            other => {
                directory = Some(PathBuf::from(other));
                index += 1;
            }
        }
    }
    // Without a selection this would close every window of the session, which
    // is too much to do by omission.
    let scope = scope.context("close needs --windows; use `all` to mean every window")?;

    let platform = platform()?;
    let config = load_config(&platform)?;
    let directory = directory.unwrap_or_else(|| return config.rescue_directory());
    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );

    let rescue = rescue.then_some(directory.as_path());
    let report = manager.close_windows(&snapshot, &scope, rescue, |_| {})?;
    println!("{}", report.rescue());
    println!("{}", report.summary());
    for (window, reason) in &report.failures {
        eprintln!("  could not close {window}: {reason}");
    }
    return Ok(());
}

/// Save, then close everything outside one desktop.
fn close_all_except(arguments: &[String]) -> Result<()> {
    let keep: u32 = arguments
        .first()
        .context("close-all-except needs a desktop number")?
        .parse()
        .context("the desktop must be a number")?;

    let platform = platform()?;
    let config = load_config(&platform)?;
    let directory = arguments
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| return config.rescue_directory());

    let manager = SessionManager::new(
        &platform.window_manager,
        platform.sources(),
        &platform.launcher,
        &platform.clock,
        &platform.sleeper,
    );
    let report = manager.close_all_except(keep, &directory, |_| {})?;
    println!("{}", report.rescue());
    println!("{}", report.summary());
    for (window, reason) in &report.failures {
        eprintln!("  could not close {window}: {reason}");
    }
    return Ok(());
}

/// Read the settings, falling back to the defaults.
fn load_config(platform: &Platform) -> Result<Config> {
    let config = Config::load(
        &platform.locations.config_file,
        platform.locations.default_save_directory.clone(),
    )?;
    return Ok(config.sanitised());
}

/// Parse `1,2,5` into desktop indices.
fn parse_desktop_list(raw: &str) -> Result<Vec<u32>> {
    let mut indices = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        indices.push(
            part.parse::<u32>()
                .with_context(|| return format!("{part:?} is not a desktop number"))?,
        );
    }
    if indices.is_empty() {
        bail!("no desktop given");
    }
    return Ok(indices);
}
