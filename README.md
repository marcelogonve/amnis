# Amnis

A minimalist, cross-platform BitTorrent client written in Rust.

Amnis (Latin for *torrent*, a rushing stream) does one thing: it downloads and
seeds torrents without getting in the way. One window, one list, no ads, no
bundled extras. It runs on macOS, Windows and Linux from a single code base.

![The torrent list with the details of a download](docs/images/details-light.png)

| | |
| --- | --- |
| ![The torrent list in the dark theme](docs/images/list-dark.png) | ![Choosing which files to download](docs/images/add-files-light.png) |

## Features

- Opens magnet links, `.torrent` files, web addresses of `.torrent` files and
  bare info hashes.
- Shows what a torrent contains before anything is downloaded, and lets you
  pick the files you want. The choice can be changed later.
- Finds peers through trackers, the distributed hash table (DHT) and local
  peer discovery, and forwards its port with UPnP when the router allows it.
- Remembers its torrents between runs and resumes them without checking every
  file again.
- Pause, resume and remove torrents, with or without their downloaded files.
- Global download and upload speed limits.
- Drag a `.torrent` file onto the window, or paste a magnet link anywhere.
- Opens `.torrent` files from the file manager and magnet links from the
  browser.
- Light and dark themes that follow the system.
- A single native executable. No runtime, no web view, no telemetry.

## Getting Amnis

Download the package for your system from the
[latest release](https://github.com/marcelogonve/amnis/releases/latest):

| System | Package | What to do with it |
| --- | --- | --- |
| macOS 11 or later, Apple silicon and Intel | `amnis-<version>-macos-universal.zip` | Unzip it and move Amnis to Applications. |
| Windows 10 or later, 64-bit | `amnis-<version>-windows-x86_64.zip` | Unzip it and run `amnis.exe`. |
| Linux, 64-bit | `amnis-<version>-linux-x86_64.tar.gz` | Unpack it and run `./install.sh`, or just run `amnis`. |

Nothing else needs to be installed: Amnis is a single executable on every
system. Each release also has a `SHA256SUMS` file to check a download
against.

On Linux, `install.sh` copies Amnis to `~/.local/bin` and adds it to the
application menu, without asking for a password. `./install.sh --uninstall`
removes it again, and `./install.sh --help` lists the other options, such as
installing for every user of the computer.

### First launch

Amnis is not signed with a paid developer certificate, so macOS and Windows
ask for confirmation the first time it is opened. That is expected, and it
only happens once.

**macOS.** Open Amnis and dismiss the warning. Then open System Settings, go
to Privacy & Security, scroll down to Security and click Open Anyway next to
the note about Amnis. On macOS 14 and earlier, Control-click Amnis and choose
Open instead. This command does the same on every version, if you prefer the
Terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Amnis.app
```

**Windows.** In the "Windows protected your PC" window, click More info and
then Run anyway.

**Linux.** There is nothing to confirm. Amnis needs a desktop running X11 or
Wayland and glibc 2.35 or newer, which Ubuntu 22.04, Debian 12, Fedora 36 and
anything more recent have. The file and folder choosers are provided by the
desktop through `xdg-desktop-portal`, which every major desktop environment
ships.

### Building from source

You need [Rust](https://www.rust-lang.org/tools/install) 1.95 or newer.

```sh
git clone https://github.com/marcelogonve/amnis.git
cd amnis
cargo run --release -p amnis
```

The executable is written to `target/release/amnis` (`amnis.exe` on Windows)
and can be copied anywhere.

On macOS you can also build an application bundle with a Dock icon:

```sh
./scripts/bundle-macos.sh
open target/release/bundle/Amnis.app
```

## Using it

Click the plus button and paste a magnet link, or choose a `.torrent` file.
Amnis fetches the details, shows the files and asks where to save them.

A magnet link or a `.torrent` file can also be passed on the command line:

```sh
amnis "magnet:?xt=urn:btih:..."
amnis ~/Downloads/example.torrent
```

Only one Amnis runs at a time. If it is already running, the torrent opens in
the window that is there, which comes to the front.

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | Add a torrent from a link |
| `Ctrl+O` | Open a `.torrent` file |
| `Ctrl+V` | Add the link on the clipboard |
| `Ctrl+F` | Search the list |
| `Ctrl+,` | Settings |
| `Up` / `Down` | Move through the list |
| `Space` | Pause or resume the selected torrent |
| `Delete` | Remove the selected torrent |
| `Esc` | Clear the selection |

On macOS, use `Cmd` in place of `Ctrl`.

On macOS, closing the window does not stop Amnis: transfers go on, and a click
on its icon in the Dock brings the window back. `Cmd+W` closes the window and
`Cmd+Q` quits. On Windows and Linux, closing the window quits Amnis.

### Opening torrents from the browser and the file manager

Amnis can be the application that opens a `.torrent` file when you double
click it, and a magnet link when you click it in the browser. It always shows
what the torrent contains and asks before it downloads anything. How the
system gets to know Amnis differs:

**macOS.** Nothing to set up once Amnis has been opened from Applications. To
have every torrent file open in Amnis, select one in Finder, choose File > Get
Info, pick Amnis under "Open with" and click "Change All". Magnet links go to
Amnis as long as no other application on the Mac asks for them too.

**Windows.** Turn on "Open torrent files and magnet links with Amnis" in
Settings. Amnis then writes what it opens into the registry, for your account
only, and turning the switch off removes it again. Windows leaves the choice
of the default to you: if another program already opens torrents, pick Amnis
in the settings of Windows, under Apps and then Default apps. Because Amnis is
not installed, Windows knows it by the place of `amnis.exe`. After moving it,
or unpacking a newer version somewhere else, start it once and Windows opens
torrents with that one.

**Linux.** Run `./install.sh` from the unpacked package. The desktop then
offers Amnis for torrent files and magnet links, and uses it if no other
application opens them. `./install.sh --default` makes Amnis the one that
opens them in any case. On Wayland a window cannot bring itself to the front,
so when Amnis is already running it asks the desktop to draw attention to its
window instead.

## Where things are kept

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Settings | `~/Library/Application Support/Amnis` | `~/.config/amnis` | `%APPDATA%\Amnis\config` |
| Session | `~/Library/Application Support/Amnis` | `~/.local/share/amnis` | `%APPDATA%\Amnis\data` |

Settings are a readable `settings.json`. The session holds the list of
torrents, their resume data and the DHT routing table. Downloads go to your
Downloads folder unless you choose another one.

Two environment variables change this behaviour:

- `AMNIS_HOME` keeps every Amnis file under the folder it names. Use it for a
  portable install or to try things out without touching your real profile.
- `AMNIS_LOG` sets the log filter, for example `AMNIS_LOG=amnis=debug`. Logs
  are written to standard error.

## How it is built

The workspace has three crates:

- `amnis-core` contains everything that is not user interface: settings,
  paths, formatting and the engine. The engine runs a
  [librqbit](https://github.com/ikatson/rqbit) session on its own thread and
  talks to the outside through commands, events and a snapshot of the current
  state that it publishes about once a second. The crate also keeps Amnis to
  one running instance: a second one hands what it was asked to open to the
  first over a local socket, or a named pipe on Windows, and quits.
- `amnis` is the window, drawn with [egui](https://github.com/emilk/egui). It
  only ever draws the latest snapshot and sends commands, so the interface
  never waits on the network or the disk. On Windows it is also what writes
  into the registry that Amnis opens torrents.
- `amnis-macos` holds the few things macOS only tells an application through
  its Objective-C interfaces, such as a click on the Dock icon or a file
  opened from Finder. It is the one crate where `unsafe` is allowed, and it is
  empty on other systems.

## Development

```sh
cargo test --workspace                        # every test
cargo clippy --workspace --all-targets        # lints
cargo fmt --all                               # formatting
```

The tests do not need a display or an internet connection:

- `amnis-core` downloads real torrents from a second BitTorrent session on the
  loopback interface.
- `amnis` drives the interface against a stand-in engine, and once against the
  real engine from opening a torrent to removing it. Every frame is also
  checked for controls that assistive technology could not name.

The images in this document are rendered from the same code:

```sh
AMNIS_SCREENSHOT_DIR=docs/images cargo test -p amnis --test screenshots -- --ignored
```

### Releases

A release is a tag on `master` named after the version in `Cargo.toml`, such
as `v0.1.0`. Pushing the tag makes the
[release workflow](.github/workflows/release.yml) build the packages for the
three systems and publish them. A pull request that changes the packaging
builds the same packages without publishing them, and they can be downloaded
from the page of that run.

## Roadmap

Amnis is young. These are the next things on the list:

- A notification when a download completes.
- Running in the background on Windows and Linux too, behind an icon in the
  system tray.
- Sorting the list, and per-torrent speed limits.
- Tracker and peer details.
- Applying network settings without a restart.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md)
explains how changes get in, and taking part means following the
[code of conduct](CODE_OF_CONDUCT.md).

If you have found a security problem, please report it privately, as described
in [SECURITY.md](SECURITY.md).

## Responsible use

BitTorrent is a general-purpose way of moving files. Use Amnis only for
content you have the right to download and share.

## License

Amnis is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Contributions are accepted under the same terms.

Amnis includes the Inter typeface and the Phosphor icons, and builds on the
work of others. See [THIRD-PARTY.md](THIRD-PARTY.md).
