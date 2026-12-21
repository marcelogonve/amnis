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
- Light and dark themes that follow the system.
- A single native executable. No runtime, no web view, no telemetry.

## Getting Amnis

There are no packaged downloads yet, so Amnis is built from source. You need
[Rust](https://www.rust-lang.org/tools/install) 1.95 or newer.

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

On Linux, the file and folder choosers are provided by the desktop through
`xdg-desktop-portal`, which every major desktop environment ships.

## Using it

Click the plus button and paste a magnet link, or choose a `.torrent` file.
Amnis fetches the details, shows the files and asks where to save them.

A magnet link or a `.torrent` file can also be passed on the command line:

```sh
amnis "magnet:?xt=urn:btih:..."
amnis ~/Downloads/example.torrent
```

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

The workspace has two crates:

- `amnis-core` contains everything that is not user interface: settings,
  paths, formatting and the engine. The engine runs a
  [librqbit](https://github.com/ikatson/rqbit) session on its own thread and
  talks to the outside through commands, events and a snapshot of the current
  state that it publishes about once a second.
- `amnis` is the window, drawn with [egui](https://github.com/emilk/egui). It
  only ever draws the latest snapshot and sends commands, so the interface
  never waits on the network or the disk.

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

## Roadmap

Amnis is young. These are the next things on the list:

- Packaged downloads for the three platforms.
- Opening magnet links and `.torrent` files from the browser and the file
  manager.
- A notification when a download completes.
- Sorting the list, and per-torrent speed limits.
- Tracker and peer details.
- Applying network settings without a restart.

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
