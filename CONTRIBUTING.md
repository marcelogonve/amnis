# Contributing to Amnis

Thank you for wanting to help. This page explains how changes get into Amnis.

## Before you start

Amnis aims to stay small: one window, one list, few settings. A feature that
makes it more capable also makes it bigger, so not every idea will be accepted,
however well it is built.

- Found a bug? Open an
  [issue](https://github.com/marcelogonve/amnis/issues/new/choose).
- Have a question or an idea? Start a
  [discussion](https://github.com/marcelogonve/amnis/discussions).
- Found a security problem? Do not open an issue. Follow
  [SECURITY.md](SECURITY.md).
- Want to write a feature, or change how something looks or behaves? Please
  talk about it in an issue or a discussion first. It avoids work on something
  that does not fit.

Small fixes need no discussion: open the pull request.

## Building and testing

You need [Rust](https://www.rust-lang.org/tools/install) 1.95 or newer.

```sh
cargo run -p amnis                       # run the application
cargo test --workspace                   # every test
cargo clippy --workspace --all-targets   # lints
cargo fmt --all                          # formatting
```

The tests need neither a display nor an internet connection. When you run the
application to try something, point `AMNIS_HOME` at an empty folder so that
your own torrents and settings are left alone:

```sh
AMNIS_HOME=/tmp/amnis-scratch cargo run -p amnis
```

The README describes [how the code is organised](README.md#how-it-is-built).

## Making a change

1. Fork the repository and create a branch from `develop`.
2. Make the change, with a test for it where one is possible.
3. Open a pull request against `develop`. `master` only receives releases.

Every pull request is checked on Linux, macOS and Windows: formatting, lints
and tests have to pass, and a compiler or lint warning counts as a failure.
The maintainer reviews and merges it. The checks of a pull request that comes
from a fork wait for the maintainer to start them.

What is looked for in a review:

- **Tests.** Logic has unit tests next to it. The interface is tested by
  driving the real application through its accessibility tree, in
  `crates/amnis/tests`. Behaviour of the native window, such as the title bar
  or dragging a file in, cannot be tested this way: say in the pull request on
  which system you tried it.
- **Accessibility.** Every control has a name that assistive technology can
  read. The tests fail on a control without one.
- **No `unsafe`.** A lint forbids it everywhere except in
  `crates/amnis-macos`, the small crate that talks to macOS directly. There,
  every unsafe block has a comment that says why it is sound.
- **No `unwrap` outside tests.** Handle the error, or use `expect` with the
  reason it cannot fail.
- **English.** Code, comments, commit messages and documentation.
- **Appearance.** If you change how something looks, render the screens and
  look at them, in the light and the dark theme:

  ```sh
  cargo test -p amnis --test screenshots -- --ignored
  ```

  The images are written to `target/screenshots`.

## Dependencies

Think twice before adding one. Each dependency is code that ships to everyone
who downloads Amnis.

A new dependency has to be under a license listed in [about.toml](about.toml).
If it is not, say so in the pull request, and the license will be looked at
before it is added to that list.

## Commit messages

Write the subject as a short sentence in the imperative, without a full stop:
"Sort the list by name", not "Sorted list" or "Sorting". Use the body to
explain why the change is needed when the subject does not make it obvious.

## License

Amnis is licensed under either the MIT license or the Apache License 2.0, at
the choice of whoever uses it. Unless you state otherwise, any contribution
you intentionally submit for inclusion in Amnis, as defined in the Apache-2.0
license, is dual licensed in the same way, without any additional terms or
conditions.

## Conduct

Taking part in this project means following its
[code of conduct](CODE_OF_CONDUCT.md).
