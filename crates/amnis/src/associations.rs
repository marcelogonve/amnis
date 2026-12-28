//! Having the system open torrent files and magnet links with Amnis.
//!
//! macOS learns what Amnis opens from its bundle, and a Linux desktop from
//! the menu entry that `install.sh` puts in place. On Windows a program that
//! was only unpacked somewhere is unknown to the system. It has to write
//! what it opens into the registry itself, which Amnis does when it is asked
//! to in its settings.

use std::path::Path;

use amnis_core::source::LINKS_FOLLOW;

/// A way to have the system open torrent files and magnet links with Amnis,
/// on the systems where Amnis has to arrange that itself.
pub trait Associations {
    /// Whether the system has been told to open them with this Amnis.
    fn enabled(&self) -> bool;

    /// Tells the system to open them with this Amnis, or takes that back.
    fn set_enabled(&mut self, enabled: bool) -> anyhow::Result<()>;

    /// What the user should know about it, shown next to the switch.
    fn note(&self) -> &'static str;
}

/// The text values that the registry of Windows holds for the current user
/// under `Software`.
///
/// A value belongs to a key and has a name. The value with the empty name is
/// the default value of its key. Keys are written with backslashes between
/// their parts.
pub trait Registry {
    fn get(&self, key: &str, name: &str) -> Option<String>;

    /// Sets a value, creating its key if there is none.
    fn set(&mut self, key: &str, name: &str, value: &str) -> anyhow::Result<()>;

    /// Removes a value. One that is not there is not an error.
    fn remove_value(&mut self, key: &str, name: &str) -> anyhow::Result<()>;

    /// Removes a key with everything under it. One that is not there is not
    /// an error.
    fn remove_key(&mut self, key: &str) -> anyhow::Result<()>;
}

/// The names under which Windows keeps how Amnis opens a torrent file and a
/// magnet link.
const TORRENT_CLASS: &str = "Amnis.Torrent";
const MAGNET_CLASS: &str = "Amnis.Magnet";

/// What Windows knows about files whose name ends in `.torrent`.
const TORRENT_FILES: &str = r"Classes\.torrent";
/// The programs Windows offers for such a file.
const OFFERED_FOR_TORRENT_FILES: &str = r"Classes\.torrent\OpenWithProgids";
/// What Windows knows about links that start with `magnet:`.
const MAGNET_LINKS: &str = r"Classes\magnet";
/// Marks a key as describing a kind of link and not a kind of file.
const URL_PROTOCOL: &str = "URL Protocol";
const MAGNET_DESCRIPTION: &str = "URL:Magnet link";

/// Where Amnis describes itself to the settings of Windows.
const APPLICATION: &str = "Amnis";
const CAPABILITIES: &str = r"Amnis\Capabilities";
/// The list of programs that describe themselves that way.
const REGISTERED_APPLICATIONS: &str = "RegisteredApplications";

fn class(name: &str) -> String {
    format!(r"Classes\{name}")
}

/// The key that holds the command which opens something of class `name`.
fn open_command(name: &str) -> String {
    format!(r"Classes\{name}\shell\open\command")
}

/// The commands that open a torrent file and a magnet link with the Amnis
/// at `executable`. Windows puts the file or the link where `%1` is.
///
/// A link is written by someone else, so its command says that a link
/// follows, and Amnis then takes nothing but a magnet link from it.
fn commands(executable: &str) -> (String, String) {
    (
        format!("\"{executable}\" \"%1\""),
        format!("\"{executable}\" {LINKS_FOLLOW} \"%1\""),
    )
}

/// The executable named by a command that opens a file, if the command is
/// one that Amnis wrote.
fn executable_of(opens_file: &str) -> Option<&str> {
    opens_file.strip_prefix('"')?.strip_suffix("\" \"%1\"")
}

/// Amnis as the registry of Windows knows it.
///
/// Three things are written, all for the current user only. The two kinds of
/// thing Amnis opens, each with the command that opens it. That torrent
/// files and magnet links are of those kinds, which is what makes Windows
/// start Amnis for them when the user has not chosen otherwise. And a
/// description of Amnis that lists it under Default apps in the settings of
/// Windows, where the user chooses.
pub struct RegisteredHandler<R> {
    registry: R,
    /// The command that opens a torrent file with this executable.
    opens_file: String,
    /// The command that opens a magnet link with it.
    opens_link: String,
}

impl<R: Registry> RegisteredHandler<R> {
    /// Amnis at `executable`. Returns `None` when that path cannot be
    /// written into a command.
    pub fn new(registry: R, executable: &Path) -> Option<Self> {
        let executable = executable.to_str()?;
        // The commands put the path in quotes. Windows allows no quote in
        // the name of a file.
        (!executable.contains('"')).then(|| {
            let (opens_file, opens_link) = commands(executable);
            Self {
                registry,
                opens_file,
                opens_link,
            }
        })
    }

    /// Whether `key` holds `command`. The names of files on Windows do not
    /// tell capitals apart.
    fn holds(&self, key: &str, command: &str) -> bool {
        self.registry
            .get(key, "")
            .is_some_and(|held| held.eq_ignore_ascii_case(command))
    }

    /// Whether magnet links are opened by this executable.
    fn magnet_links_are_ours(&self) -> bool {
        self.holds(&open_command("magnet"), &self.opens_link)
    }

    /// Whether torrent files are of the kind that Amnis opens.
    fn torrent_files_are_ours(&self) -> bool {
        self.registry
            .get(TORRENT_FILES, "")
            .is_some_and(|class| class.eq_ignore_ascii_case(TORRENT_CLASS))
    }

    /// Follows the executable to where it is now, and tells whether there
    /// was anything to follow.
    ///
    /// Amnis is unpacked, not installed. A newer version is unpacked next to
    /// the old one, or the folder is moved, and what was written into the
    /// registry goes on naming the old place. Every command that names that
    /// place is made to name this one, so the Amnis that was started last is
    /// the one that opens torrents. What another program has taken over is
    /// not touched.
    pub fn follow_executable(&mut self) -> anyhow::Result<bool> {
        let Some(registered) = self.registry.get(&open_command(TORRENT_CLASS), "") else {
            return Ok(false);
        };
        if registered.eq_ignore_ascii_case(&self.opens_file) {
            return Ok(false);
        }
        // Only a command that Amnis wrote tells where Amnis was.
        let Some(old_place) = executable_of(&registered) else {
            return Ok(false);
        };
        let (old_file, old_link) = commands(old_place);
        for (key, old, new) in [
            (open_command(TORRENT_CLASS), &old_file, &self.opens_file),
            (open_command(MAGNET_CLASS), &old_link, &self.opens_link),
            (open_command("magnet"), &old_link, &self.opens_link),
        ] {
            if self.holds(&key, old) {
                self.registry.set(&key, "", new)?;
            }
        }
        Ok(true)
    }

    fn register(&mut self) -> anyhow::Result<()> {
        let registry = &mut self.registry;
        let (opens_file, opens_link) = (self.opens_file.as_str(), self.opens_link.as_str());

        // The two kinds of thing Amnis opens.
        registry.set(&class(TORRENT_CLASS), "", "Torrent file")?;
        registry.set(&open_command(TORRENT_CLASS), "", opens_file)?;
        registry.set(&class(MAGNET_CLASS), "", MAGNET_DESCRIPTION)?;
        registry.set(&class(MAGNET_CLASS), URL_PROTOCOL, "")?;
        registry.set(&open_command(MAGNET_CLASS), "", opens_link)?;

        // Torrent files are of the first kind. A program that opened them
        // until now stays among the ones Windows offers for them.
        let previous = registry
            .get(TORRENT_FILES, "")
            .filter(|class| !class.is_empty() && !class.eq_ignore_ascii_case(TORRENT_CLASS));
        if let Some(previous) = previous {
            registry.set(OFFERED_FOR_TORRENT_FILES, &previous, "")?;
        }
        registry.set(TORRENT_FILES, "", TORRENT_CLASS)?;
        registry.set(OFFERED_FOR_TORRENT_FILES, TORRENT_CLASS, "")?;

        // Magnet links are opened by the command found under their own
        // name. Whatever another program left there would be mixed with
        // what is written, so it goes first.
        registry.remove_key(MAGNET_LINKS)?;
        registry.set(MAGNET_LINKS, "", MAGNET_DESCRIPTION)?;
        registry.set(MAGNET_LINKS, URL_PROTOCOL, "")?;
        registry.set(&open_command("magnet"), "", opens_link)?;

        // What lists Amnis in the settings of Windows, under Default apps.
        registry.set(CAPABILITIES, "ApplicationName", "Amnis")?;
        registry.set(
            CAPABILITIES,
            "ApplicationDescription",
            "A minimalist BitTorrent client",
        )?;
        registry.set(
            &format!(r"{CAPABILITIES}\FileAssociations"),
            ".torrent",
            TORRENT_CLASS,
        )?;
        registry.set(
            &format!(r"{CAPABILITIES}\URLAssociations"),
            "magnet",
            MAGNET_CLASS,
        )?;
        registry.set(
            REGISTERED_APPLICATIONS,
            APPLICATION,
            &format!(r"Software\{CAPABILITIES}"),
        )
    }

    fn unregister(&mut self) -> anyhow::Result<()> {
        // What another program has taken over since is left to it.
        let torrent_files_are_ours = self.torrent_files_are_ours();
        let magnet_links_are_ours = self.magnet_links_are_ours();
        let registry = &mut self.registry;

        if torrent_files_are_ours {
            registry.remove_value(TORRENT_FILES, "")?;
        }
        registry.remove_value(OFFERED_FOR_TORRENT_FILES, TORRENT_CLASS)?;
        if magnet_links_are_ours {
            registry.remove_key(MAGNET_LINKS)?;
        }
        registry.remove_key(&class(TORRENT_CLASS))?;
        registry.remove_key(&class(MAGNET_CLASS))?;
        registry.remove_value(REGISTERED_APPLICATIONS, APPLICATION)?;
        registry.remove_key(APPLICATION)
    }
}

impl<R: Registry> Associations for RegisteredHandler<R> {
    fn enabled(&self) -> bool {
        self.holds(&open_command(TORRENT_CLASS), &self.opens_file)
            && self.torrent_files_are_ours()
            && self.magnet_links_are_ours()
    }

    fn set_enabled(&mut self, enabled: bool) -> anyhow::Result<()> {
        if enabled {
            self.register()
        } else {
            self.unregister()
        }
    }

    fn note(&self) -> &'static str {
        "If Windows keeps using another app, choose Amnis under Default apps."
    }
}

#[cfg(windows)]
pub use windows::UserRegistry;

#[cfg(windows)]
mod windows {
    use anyhow::anyhow;
    use windows_registry::CURRENT_USER;

    use super::Registry;

    /// The registry of the current user, below one of its keys.
    pub struct UserRegistry {
        base: String,
    }

    impl UserRegistry {
        /// Where programs write what they open for the current user.
        pub fn software() -> Self {
            Self::under("Software")
        }

        pub(super) fn under(base: &str) -> Self {
            Self {
                base: base.to_owned(),
            }
        }

        fn path(&self, key: &str) -> String {
            format!(r"{}\{key}", self.base)
        }
    }

    impl Registry for UserRegistry {
        fn get(&self, key: &str, name: &str) -> Option<String> {
            CURRENT_USER
                .open(self.path(key))
                .ok()?
                .get_string(name)
                .ok()
        }

        fn set(&mut self, key: &str, name: &str, value: &str) -> anyhow::Result<()> {
            let path = self.path(key);
            CURRENT_USER
                .create(&path)
                .and_then(|key| key.set_string(name, value))
                .map_err(|error| anyhow!("could not write {path} in the registry: {error}"))
        }

        fn remove_value(&mut self, key: &str, name: &str) -> anyhow::Result<()> {
            let path = self.path(key);
            let Ok(key) = CURRENT_USER.options().read().write().open(&path) else {
                // Nothing holds the value.
                return Ok(());
            };
            if key.get_type(name).is_err() {
                return Ok(());
            }
            key.remove_value(name)
                .map_err(|error| anyhow!("could not change {path} in the registry: {error}"))
        }

        fn remove_key(&mut self, key: &str) -> anyhow::Result<()> {
            let path = self.path(key);
            if CURRENT_USER.open(&path).is_err() {
                return Ok(());
            }
            CURRENT_USER
                .remove_tree(&path)
                .map_err(|error| anyhow!("could not remove {path} from the registry: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// A registry kept in memory. Like the real one it does not tell
    /// capitals apart in the names of keys and values.
    #[derive(Default)]
    struct Memory {
        values: BTreeMap<(String, String), String>,
    }

    impl Memory {
        fn entry(key: &str, name: &str) -> (String, String) {
            (key.to_ascii_lowercase(), name.to_ascii_lowercase())
        }
    }

    impl Registry for Memory {
        fn get(&self, key: &str, name: &str) -> Option<String> {
            self.values.get(&Self::entry(key, name)).cloned()
        }

        fn set(&mut self, key: &str, name: &str, value: &str) -> anyhow::Result<()> {
            self.values.insert(Self::entry(key, name), value.to_owned());
            Ok(())
        }

        fn remove_value(&mut self, key: &str, name: &str) -> anyhow::Result<()> {
            self.values.remove(&Self::entry(key, name));
            Ok(())
        }

        fn remove_key(&mut self, key: &str) -> anyhow::Result<()> {
            let key = key.to_ascii_lowercase();
            let below = format!(r"{key}\");
            self.values
                .retain(|(holder, _), _| *holder != key && !holder.starts_with(&below));
            Ok(())
        }
    }

    const HERE: &str = r"C:\Apps\Amnis\amnis.exe";
    const HERE_COMMAND: &str = r#""C:\Apps\Amnis\amnis.exe" "%1""#;
    const HERE_LINK_COMMAND: &str = r#""C:\Apps\Amnis\amnis.exe" --link "%1""#;
    const OTHER_COMMAND: &str = r#""C:\Program Files\Other\other.exe" "%1""#;

    fn amnis_at<R: Registry>(registry: R, executable: &str) -> RegisteredHandler<R> {
        RegisteredHandler::new(registry, Path::new(executable)).expect("a path that can be quoted")
    }

    /// Registers Amnis in `registry`, checks what Windows goes by, and takes
    /// it back.
    fn register_and_take_back<R: Registry>(registry: R) -> R {
        let mut amnis = amnis_at(registry, HERE);
        assert!(!amnis.enabled());

        amnis.set_enabled(true).expect("registering");
        assert!(amnis.enabled());
        let get = |key: &str, name: &str| amnis.registry.get(key, name);
        // A torrent file is of a kind that this executable opens.
        assert_eq!(
            get(r"Classes\.torrent", "").as_deref(),
            Some("Amnis.Torrent")
        );
        assert_eq!(
            get(r"Classes\Amnis.Torrent\shell\open\command", "").as_deref(),
            Some(HERE_COMMAND)
        );
        // So is a magnet link, by a command that says a link follows, and
        // its key says that it describes links.
        assert_eq!(
            get(r"Classes\magnet\shell\open\command", "").as_deref(),
            Some(HERE_LINK_COMMAND)
        );
        assert_eq!(get(r"Classes\magnet", "URL Protocol").as_deref(), Some(""));
        // The settings of Windows find Amnis and what it opens.
        assert_eq!(
            get("RegisteredApplications", "Amnis").as_deref(),
            Some(r"Software\Amnis\Capabilities")
        );
        assert_eq!(
            get(r"Amnis\Capabilities\FileAssociations", ".torrent").as_deref(),
            Some("Amnis.Torrent")
        );
        assert_eq!(
            get(r"Amnis\Capabilities\URLAssociations", "magnet").as_deref(),
            Some("Amnis.Magnet")
        );
        assert_eq!(
            get(r"Classes\Amnis.Magnet\shell\open\command", "").as_deref(),
            Some(HERE_LINK_COMMAND)
        );

        // Registering again changes nothing.
        amnis.set_enabled(true).expect("registering again");
        assert!(amnis.enabled());

        amnis.set_enabled(false).expect("taking it back");
        assert!(!amnis.enabled());
        let get = |key: &str, name: &str| amnis.registry.get(key, name);
        assert_eq!(get(r"Classes\.torrent", ""), None);
        assert_eq!(get(r"Classes\Amnis.Torrent\shell\open\command", ""), None);
        assert_eq!(get(r"Classes\Amnis.Magnet\shell\open\command", ""), None);
        assert_eq!(get(r"Classes\magnet\shell\open\command", ""), None);
        assert_eq!(get(r"Classes\magnet", "URL Protocol"), None);
        assert_eq!(get("RegisteredApplications", "Amnis"), None);
        assert_eq!(get(r"Amnis\Capabilities", "ApplicationName"), None);

        // Taking back what is not there is not an error.
        amnis.set_enabled(false).expect("taking it back again");
        amnis.registry
    }

    #[test]
    fn amnis_is_registered_for_torrent_files_and_magnet_links_and_taken_back() {
        let registry = register_and_take_back(Memory::default());
        assert_eq!(registry.values, BTreeMap::new(), "something was left");
    }

    #[test]
    fn a_program_that_opened_torrent_files_before_stays_on_offer() {
        let mut registry = Memory::default();
        registry
            .set(r"Classes\.torrent", "", "Other.Torrent")
            .expect("set");
        let mut amnis = amnis_at(registry, HERE);

        amnis.set_enabled(true).expect("registering");
        assert_eq!(
            amnis.registry.get(r"Classes\.torrent", "").as_deref(),
            Some("Amnis.Torrent")
        );
        for class in ["Other.Torrent", "Amnis.Torrent"] {
            assert_eq!(
                amnis
                    .registry
                    .get(r"Classes\.torrent\OpenWithProgids", class)
                    .as_deref(),
                Some(""),
                "{class}"
            );
        }
    }

    #[test]
    fn what_another_program_left_for_magnet_links_does_not_get_mixed_in() {
        let mut registry = Memory::default();
        for (key, name, value) in [
            (r"Classes\magnet\shell\open\command", "", OTHER_COMMAND),
            (r"Classes\magnet\shell\open\ddeexec", "", "[open(\"%1\")]"),
            (r"Classes\magnet\DefaultIcon", "", r"C:\Other\other.exe,1"),
        ] {
            registry.set(key, name, value).expect("set");
        }
        let mut amnis = amnis_at(registry, HERE);

        amnis.set_enabled(true).expect("registering");
        let registry = &amnis.registry;
        assert_eq!(
            registry
                .get(r"Classes\magnet\shell\open\command", "")
                .as_deref(),
            Some(HERE_LINK_COMMAND)
        );
        assert_eq!(registry.get(r"Classes\magnet\shell\open\ddeexec", ""), None);
        assert_eq!(registry.get(r"Classes\magnet\DefaultIcon", ""), None);
    }

    #[test]
    fn what_another_program_took_over_is_left_to_it() {
        let mut amnis = amnis_at(Memory::default(), HERE);
        amnis.set_enabled(true).expect("registering");

        // Another program makes itself the one for both.
        amnis
            .registry
            .set(r"Classes\.torrent", "", "Other.Torrent")
            .expect("set");
        amnis
            .registry
            .set(r"Classes\magnet\shell\open\command", "", OTHER_COMMAND)
            .expect("set");
        assert!(!amnis.enabled());

        amnis.set_enabled(false).expect("taking it back");
        let registry = &amnis.registry;
        assert_eq!(
            registry.get(r"Classes\.torrent", "").as_deref(),
            Some("Other.Torrent")
        );
        assert_eq!(
            registry
                .get(r"Classes\magnet\shell\open\command", "")
                .as_deref(),
            Some(OTHER_COMMAND)
        );
        assert_eq!(
            registry.get(r"Classes\Amnis.Torrent\shell\open\command", ""),
            None
        );
    }

    #[test]
    fn amnis_started_from_another_place_is_not_the_one_registered() {
        let mut amnis = amnis_at(Memory::default(), HERE);
        amnis.set_enabled(true).expect("registering");

        let elsewhere = amnis_at(amnis.registry, r"D:\New\amnis.exe");
        assert!(!elsewhere.enabled());
        // The same place written another way is the same place.
        let same = amnis_at(elsewhere.registry, r"c:\apps\AMNIS\amnis.exe");
        assert!(same.enabled());
    }

    #[test]
    fn the_registration_follows_the_executable_to_where_it_is_now() {
        let mut old = amnis_at(Memory::default(), HERE);
        // Nothing was registered, so there is nothing to follow.
        assert!(!old.follow_executable().expect("following"));
        assert!(!old.enabled());

        old.set_enabled(true).expect("registering");
        assert!(!old.follow_executable().expect("following"));

        let mut moved = amnis_at(old.registry, r"D:\New\amnis.exe");
        assert!(moved.follow_executable().expect("following"));
        assert!(moved.enabled());
        let opens_file = r#""D:\New\amnis.exe" "%1""#;
        let opens_link = r#""D:\New\amnis.exe" --link "%1""#;
        for (key, command) in [
            (r"Classes\Amnis.Torrent\shell\open\command", opens_file),
            (r"Classes\Amnis.Magnet\shell\open\command", opens_link),
            (r"Classes\magnet\shell\open\command", opens_link),
        ] {
            assert_eq!(
                moved.registry.get(key, "").as_deref(),
                Some(command),
                "{key}"
            );
        }
    }

    #[test]
    fn a_command_that_amnis_did_not_write_is_not_followed() {
        let mut registry = Memory::default();
        registry
            .set(
                r"Classes\Amnis.Torrent\shell\open\command",
                "",
                r"C:\Other\other.exe --open %1",
            )
            .expect("set");
        let mut amnis = amnis_at(registry, HERE);

        assert!(!amnis.follow_executable().expect("following"));
        assert_eq!(
            amnis
                .registry
                .get(r"Classes\Amnis.Torrent\shell\open\command", "")
                .as_deref(),
            Some(r"C:\Other\other.exe --open %1")
        );
    }

    #[test]
    fn following_the_executable_leaves_what_another_program_took_over() {
        let mut old = amnis_at(Memory::default(), HERE);
        old.set_enabled(true).expect("registering");
        old.registry
            .set(r"Classes\magnet\shell\open\command", "", OTHER_COMMAND)
            .expect("set");

        let mut moved = amnis_at(old.registry, r"D:\New\amnis.exe");
        assert!(moved.follow_executable().expect("following"));
        assert_eq!(
            moved
                .registry
                .get(r"Classes\magnet\shell\open\command", "")
                .as_deref(),
            Some(OTHER_COMMAND)
        );
        // Magnet links are not opened by Amnis, so it is not switched on.
        assert!(!moved.enabled());
    }

    #[test]
    fn a_path_that_cannot_be_quoted_is_not_registered() {
        assert!(
            RegisteredHandler::new(Memory::default(), Path::new("C:\\a\"b\\amnis.exe")).is_none()
        );
    }

    /// The same round trip on the registry of Windows itself, under a key
    /// made for this test so that nothing of the system is touched.
    #[cfg(windows)]
    #[test]
    fn the_registry_of_windows_takes_and_gives_back_the_registration() {
        use std::time::{SystemTime, UNIX_EPOCH};

        use windows_registry::CURRENT_USER;

        struct Scratch(String);

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = CURRENT_USER.remove_tree(&self.0);
            }
        }

        let moment = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the time")
            .as_nanos();
        let scratch = Scratch(format!(
            r"Software\AmnisTest-{}-{moment}",
            std::process::id()
        ));
        CURRENT_USER.create(&scratch.0).expect("the scratch key");

        let mut registry = register_and_take_back(UserRegistry::under(&scratch.0));

        // Values that are not there read as absent and can be removed.
        assert_eq!(registry.get(r"Classes\.torrent", ""), None);
        registry
            .remove_value(r"Classes\.torrent", "")
            .expect("removing a value that is not there");
        registry
            .remove_value(r"Classes\nothing\here", "name")
            .expect("removing a value of a key that is not there");
        registry
            .remove_key(r"Classes\nothing\here")
            .expect("removing a key that is not there");

        // A key that is removed is gone, with what was under it.
        registry
            .set(r"Classes\magnet\shell\open\command", "", OTHER_COMMAND)
            .expect("set");
        registry.remove_key(r"Classes\magnet").expect("remove");
        assert!(
            CURRENT_USER
                .open(format!(r"{}\Classes\magnet", scratch.0))
                .is_err(),
            "the key is still there"
        );
    }
}
