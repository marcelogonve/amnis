//! Recognising where a torrent comes from.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

/// The argument that marks what follows it on the command line as links
/// handed over by the system.
///
/// Windows starts a program for a link with a command line into which the
/// link is written as it is, and a link is made by whoever wrote the page it
/// is on. One with a quote in it could end its argument and begin another.
/// So after this mark only magnet links are taken: whatever a link turns out
/// to hold, it cannot make Amnis read a file or fetch an address.
pub const LINKS_FOLLOW: &str = "--link";

/// Something a torrent can be loaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TorrentSource {
    /// A `magnet:` link.
    Magnet(String),
    /// An HTTP(S) address of a `.torrent` file.
    Url(String),
    /// A `.torrent` file on disk.
    File(PathBuf),
}

impl TorrentSource {
    /// Interprets free-form input such as pasted text or a command line
    /// argument.
    ///
    /// Accepts magnet links, bare info hashes, HTTP(S) addresses and paths to
    /// `.torrent` files, also written as a `file:` address. A link is found
    /// even when surrounded by other text; the first one wins. Returns `None`
    /// when nothing looks like a torrent.
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        if input.is_empty() {
            return None;
        }
        // Links never contain spaces but paths may, so links are looked for
        // word by word and only then is the whole text tried as a path.
        input
            .split_whitespace()
            .find_map(Self::parse_link)
            .or_else(|| Self::parse_file(input))
    }

    /// Interprets the arguments of the command line, which is how the system
    /// hands over torrent files and magnet links. Arguments that name no
    /// torrent are left out, and so is everything but magnet links once
    /// [`LINKS_FOLLOW`] has been seen.
    pub fn from_arguments(arguments: impl IntoIterator<Item = OsString>) -> Vec<Self> {
        let mut links_only = false;
        let mut sources = Vec::new();
        for argument in arguments {
            if argument == LINKS_FOLLOW {
                links_only = true;
                continue;
            }
            match Self::from_argument(&argument) {
                Some(link @ Self::Magnet(_)) => sources.push(link),
                Some(other) if !links_only => sources.push(other),
                _ => {}
            }
        }
        sources
    }

    /// Interprets an argument of the command line, which is how the system
    /// hands over torrent files and magnet links.
    ///
    /// A path is read against the current folder and returned in full, so
    /// that it means the same to another process.
    pub fn from_argument(argument: &OsStr) -> Option<Self> {
        let source = match argument.to_str() {
            Some(text) => Self::parse(text)?,
            // The name of a file need not be text.
            None => Self::from_path(Path::new(argument))?,
        };
        Some(match source {
            Self::File(path) => Self::File(std::path::absolute(&path).unwrap_or(path)),
            link => link,
        })
    }

    fn parse_link(word: &str) -> Option<Self> {
        let lower = word.to_ascii_lowercase();
        if lower.starts_with("magnet:?") {
            Some(Self::Magnet(word.to_owned()))
        } else if is_info_hash(word) {
            Some(Self::Magnet(format!("magnet:?xt=urn:btih:{lower}")))
        } else if lower.starts_with("http://") || lower.starts_with("https://") {
            Some(Self::Url(word.to_owned()))
        } else {
            None
        }
    }

    fn parse_file(text: &str) -> Option<Self> {
        match file_address(text) {
            Some(address) => Self::from_path(&local_path(address)?),
            None => Self::from_path(Path::new(text)),
        }
    }

    /// Builds a source from a path handed over by the system, for example a
    /// dropped file. Returns `None` unless it names a `.torrent` file.
    pub fn from_path(path: &Path) -> Option<Self> {
        let is_torrent = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("torrent"));
        is_torrent.then(|| Self::File(path.to_path_buf()))
    }

    /// A short description suitable for showing to the user.
    pub fn label(&self) -> String {
        match self {
            Self::Magnet(link) => magnet_name(link).unwrap_or_else(|| "Magnet link".to_owned()),
            Self::Url(url) => url.clone(),
            Self::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
        }
    }
}

/// What follows `file:` in `text`, if it is the address of a file.
fn file_address(text: &str) -> Option<&str> {
    const SCHEME: &str = "file:";

    let scheme = text.get(..SCHEME.len())?;
    let address = &text[SCHEME.len()..];
    (scheme.eq_ignore_ascii_case(SCHEME) && address.starts_with('/')).then_some(address)
}

/// The path that the address of a file on this computer stands for.
///
/// This is how the launchers of Linux desktops hand over a file. Every byte
/// of its name that is not a plain character is written as a percent sign and
/// two hexadecimal digits, so the name need not be text once it is decoded.
/// The address of a file on another computer is not accepted.
fn local_path(address: &str) -> Option<PathBuf> {
    let path = match address.strip_prefix("//") {
        Some(rest) => {
            let (host, path) = rest.split_at(rest.find('/')?);
            (host.is_empty() || host.eq_ignore_ascii_case("localhost")).then_some(path)?
        }
        // The part that names the computer may be left out altogether.
        None => address,
    };
    let bytes = percent_decode(path);
    // No name of a file holds a zero byte.
    if bytes.contains(&0) {
        return None;
    }
    decoded_path(bytes)
}

#[cfg(unix)]
fn decoded_path(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt as _};

    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(not(unix))]
fn decoded_path(bytes: Vec<u8>) -> Option<PathBuf> {
    let path = String::from_utf8(bytes).ok()?;
    // `/C:/Users/me` stands for `C:\Users\me`.
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => &path,
    };
    Some(PathBuf::from(path.replace('/', "\\")))
}

/// A version 1 info hash written as 40 hexadecimal digits.
fn is_info_hash(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The display name carried by a magnet link, if it has one.
fn magnet_name(link: &str) -> Option<String> {
    let query = link.split_once('?')?.1;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, value)| *key == "dn" && !value.is_empty())
        // In this part of a link a plus sign stands for a space.
        .map(|(_, value)| percent_decode(&value.replace('+', " ")))
        .map(|name| String::from_utf8_lossy(&name).into_owned())
}

/// Builds a magnet link for an info hash.
pub fn magnet_link(info_hash: &str, name: &str, trackers: &[String]) -> String {
    let mut link = format!("magnet:?xt=urn:btih:{info_hash}");
    if !name.is_empty() {
        link.push_str("&dn=");
        link.push_str(&percent_encode(name));
    }
    for tracker in trackers {
        link.push_str("&tr=");
        link.push_str(&percent_encode(tracker));
    }
    link
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Puts back the bytes written as a percent sign and two hexadecimal digits.
/// A percent sign that is followed by anything else is kept as it is.
fn percent_decode(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let decoded = (bytes[index] == b'%')
            .then(|| bytes.get(index + 1..index + 3))
            .flatten()
            .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match decoded {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "cab507494d02ebb1178b38f2e9d7be299c86b862";

    #[test]
    fn recognises_magnet_links() {
        let link = format!("magnet:?xt=urn:btih:{HASH}&dn=Ubuntu");
        assert_eq!(
            TorrentSource::parse(&format!("  {link}\n")),
            Some(TorrentSource::Magnet(link))
        );
    }

    #[test]
    fn turns_a_bare_info_hash_into_a_magnet_link() {
        assert_eq!(
            TorrentSource::parse(&HASH.to_uppercase()),
            Some(TorrentSource::Magnet(format!("magnet:?xt=urn:btih:{HASH}")))
        );
    }

    #[test]
    fn recognises_web_addresses() {
        let url = "https://example.org/files/debian.torrent";
        assert_eq!(
            TorrentSource::parse(url),
            Some(TorrentSource::Url(url.to_owned()))
        );
    }

    #[test]
    fn recognises_torrent_files_with_spaces_in_their_path() {
        assert_eq!(
            TorrentSource::parse("/home/me/My Files/debian 13.TORRENT"),
            Some(TorrentSource::File(PathBuf::from(
                "/home/me/My Files/debian 13.TORRENT"
            )))
        );
    }

    #[test]
    fn finds_a_link_inside_surrounding_text() {
        let link = format!("magnet:?xt=urn:btih:{HASH}");
        assert_eq!(
            TorrentSource::parse(&format!("grab this: {link} thanks")),
            Some(TorrentSource::Magnet(link))
        );
    }

    #[test]
    fn rejects_text_that_is_not_a_torrent() {
        assert_eq!(TorrentSource::parse(""), None);
        assert_eq!(TorrentSource::parse("hello world"), None);
        assert_eq!(TorrentSource::parse("notes.txt"), None);
    }

    #[test]
    fn only_torrent_files_are_accepted_from_paths() {
        assert!(TorrentSource::from_path(Path::new("/tmp/a.torrent")).is_some());
        assert!(TorrentSource::from_path(Path::new("/tmp/a.TORRENT")).is_some());
        assert!(TorrentSource::from_path(Path::new("/tmp/a.iso")).is_none());
    }

    #[test]
    fn arguments_name_files_by_their_full_path() {
        let folder = std::env::current_dir().expect("the current folder");
        assert_eq!(
            TorrentSource::from_argument(OsStr::new("debian 13.torrent")),
            Some(TorrentSource::File(folder.join("debian 13.torrent")))
        );

        let full = folder.join("downloads").join("debian.torrent");
        assert_eq!(
            TorrentSource::from_argument(full.as_os_str()),
            Some(TorrentSource::File(full))
        );
    }

    #[test]
    fn arguments_that_are_links_are_taken_as_they_are() {
        let link = format!("magnet:?xt=urn:btih:{HASH}&dn=Ubuntu");
        assert_eq!(
            TorrentSource::from_argument(OsStr::new(&link)),
            Some(TorrentSource::Magnet(link))
        );
        assert_eq!(TorrentSource::from_argument(OsStr::new("--verbose")), None);
    }

    #[test]
    fn arguments_are_read_one_by_one_and_what_names_no_torrent_is_left_out() {
        let link = format!("magnet:?xt=urn:btih:{HASH}");
        let file = std::env::current_dir()
            .expect("the current folder")
            .join("debian.torrent");
        let arguments = [
            OsString::from(&link),
            OsString::from("--verbose"),
            file.clone().into_os_string(),
            OsString::from("https://example.org/a.torrent"),
        ];
        assert_eq!(
            TorrentSource::from_arguments(arguments),
            [
                TorrentSource::Magnet(link),
                TorrentSource::File(file),
                TorrentSource::Url("https://example.org/a.torrent".to_owned()),
            ]
        );
    }

    #[test]
    fn after_the_mark_for_links_only_magnet_links_are_taken() {
        let link = format!("magnet:?xt=urn:btih:{HASH}");
        let file = std::env::current_dir()
            .expect("the current folder")
            .join("debian.torrent");
        // What a link with a quote in it could turn into on Windows: its
        // own argument, cut short, and others after it.
        let arguments = [
            OsString::from(LINKS_FOLLOW),
            OsString::from(&link),
            file.into_os_string(),
            OsString::from(r"\\elsewhere\share\a.torrent"),
            OsString::from("file:///tmp/a.torrent"),
            OsString::from("https://example.org/a.torrent"),
            OsString::from(format!("https://example.org/a.torrent {link}")),
            OsString::from(HASH),
        ];
        assert_eq!(
            TorrentSource::from_arguments(arguments),
            [
                TorrentSource::Magnet(link),
                TorrentSource::Magnet(format!("magnet:?xt=urn:btih:{HASH}")),
            ]
        );

        // The mark holds for everything after it, wherever it stands.
        let arguments = [
            OsString::from("first.torrent"),
            OsString::from(LINKS_FOLLOW),
            OsString::from("second.torrent"),
        ];
        let taken = TorrentSource::from_arguments(arguments);
        assert_eq!(taken.len(), 1);
        assert!(matches!(&taken[0], TorrentSource::File(path) if path.ends_with("first.torrent")));
    }

    #[cfg(unix)]
    #[test]
    fn arguments_may_name_files_whose_name_is_not_text() {
        use std::os::unix::ffi::OsStrExt as _;

        let name = OsStr::from_bytes(b"/tmp/caf\xe9.torrent");
        assert_eq!(
            TorrentSource::from_argument(name),
            Some(TorrentSource::File(PathBuf::from(name)))
        );
        assert_eq!(
            TorrentSource::from_argument(OsStr::from_bytes(b"/tmp/caf\xe9.iso")),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_address_of_a_file_is_read_as_its_path() {
        // This is how a launcher on Linux hands over a file.
        assert_eq!(
            TorrentSource::parse("file:///home/me/My%20Files/caf%C3%A9%2013.torrent"),
            Some(TorrentSource::File(PathBuf::from(
                "/home/me/My Files/caf\u{e9} 13.torrent"
            )))
        );
        for address in [
            "file://localhost/tmp/a.torrent",
            "file:/tmp/a.torrent",
            "FILE:///tmp/a.torrent",
        ] {
            assert_eq!(
                TorrentSource::parse(address),
                Some(TorrentSource::File(PathBuf::from("/tmp/a.torrent"))),
                "{address}"
            );
        }
        // A percent sign that does not start two hexadecimal digits is part
        // of the name.
        for name in [
            "100%.torrent",
            "a%zz.torrent",
            "a%+1.torrent",
            "a+b.torrent",
        ] {
            assert_eq!(
                TorrentSource::parse(&format!("file:///tmp/{name}")),
                Some(TorrentSource::File(Path::new("/tmp").join(name))),
                "{name}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_address_of_a_file_may_name_one_that_is_not_text() {
        use std::os::unix::ffi::OsStrExt as _;

        let name = OsStr::from_bytes(b"/tmp/caf\xe9.torrent");
        assert_eq!(
            TorrentSource::from_argument(OsStr::new("file:///tmp/caf%E9.torrent")),
            Some(TorrentSource::File(PathBuf::from(name)))
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_address_of_a_file_is_read_as_its_path() {
        assert_eq!(
            TorrentSource::parse("file:///C:/Users/me/My%20Files/debian.torrent"),
            Some(TorrentSource::File(PathBuf::from(
                r"C:\Users\me\My Files\debian.torrent"
            )))
        );
    }

    #[test]
    fn addresses_of_files_that_are_not_torrents_on_this_computer_are_rejected() {
        for address in [
            // On another computer.
            "file://example.org/share/a.torrent",
            // No path after the name of the computer.
            "file://a.torrent",
            // Not a torrent.
            "file:///tmp/a.iso",
            // No name of a file holds a zero byte.
            "file:///tmp/a%00.torrent",
        ] {
            assert_eq!(TorrentSource::parse(address), None, "{address}");
        }
    }

    #[test]
    fn labels_are_short_and_readable() {
        let named =
            TorrentSource::Magnet(format!("magnet:?xt=urn:btih:{HASH}&dn=Big%20Buck+Bunny"));
        assert_eq!(named.label(), "Big Buck Bunny");
        let bare = TorrentSource::Magnet(format!("magnet:?xt=urn:btih:{HASH}"));
        assert_eq!(bare.label(), "Magnet link");
        let file = TorrentSource::File(PathBuf::from("/tmp/debian.torrent"));
        assert_eq!(file.label(), "debian.torrent");
    }

    #[test]
    fn magnet_links_escape_names_and_trackers() {
        let link = magnet_link(
            HASH,
            "Big Buck Bunny",
            &["udp://tracker.example.org:1337/announce".to_owned()],
        );
        assert_eq!(
            link,
            format!(
                "magnet:?xt=urn:btih:{HASH}&dn=Big%20Buck%20Bunny\
                 &tr=udp%3A%2F%2Ftracker.example.org%3A1337%2Fannounce"
            )
        );
        assert_eq!(
            TorrentSource::parse(&link).map(|source| source.label()),
            Some("Big Buck Bunny".to_owned())
        );
    }
}
