# Third-party material

Amnis is distributed together with the following material, which remains
under its own license.

## Inter

The typeface used throughout the interface.

- Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)
- SIL Open Font License, Version 1.1
- The font and the full license text are in `crates/amnis/assets/fonts`.

## Phosphor Icons

The icons used throughout the interface.

- Copyright (c) Phosphor Icons (https://phosphoricons.com)
- MIT License

The icon font is embedded through the
[egui-phosphor](https://github.com/amPerl/egui-phosphor) crate, copyright (c)
2023 Romet Tagobert, MIT or Apache License 2.0.

## Libraries

Amnis links a number of open-source Rust libraries. The most important are:

- [librqbit](https://github.com/ikatson/rqbit), the BitTorrent engine,
  Apache License 2.0.
- [egui and eframe](https://github.com/emilk/egui), the user interface
  toolkit, MIT or Apache License 2.0.
- [Tokio](https://tokio.rs), the asynchronous runtime, MIT License.

Each library is used under the license declared in its own package. The
complete list, with the text of every license, is the file
`THIRD-PARTY-LICENSES.txt` that comes with each released package. It is
generated from `Cargo.lock` with
[cargo-about](https://github.com/EmbarkStudios/cargo-about):

```sh
cargo install cargo-about
./scripts/third-party-licenses.sh
```

`about.toml` names the licenses that a dependency may be under. A library
under any other license makes the listing fail, and with it the release.
