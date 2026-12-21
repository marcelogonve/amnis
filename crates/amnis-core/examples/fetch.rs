//! Downloads one torrent from the command line and prints its progress.
//!
//! A development aid for exercising the engine against real swarms without
//! the graphical interface:
//!
//! ```text
//! cargo run --release -p amnis-core --example fetch -- <magnet|url|file> <folder>
//! ```

use std::{path::PathBuf, time::Duration};

use amnis_core::{
    Backend, Command, Engine, EngineConfig, EngineState, Event, Paths, Settings, TorrentSource,
    format,
};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(source), Some(folder)) = (args.next(), args.next()) else {
        anyhow::bail!("usage: fetch <magnet|url|file> <folder>");
    };
    let source = TorrentSource::parse(&source)
        .ok_or_else(|| anyhow::anyhow!("not a magnet link, web address or .torrent file"))?;
    let folder = PathBuf::from(folder);

    // State is kept next to the download so nothing leaks into the profile.
    let paths = Paths::under(folder.join(".amnis"));
    paths.ensure()?;
    let settings = Settings {
        download_dir: folder.clone(),
        listen_port: 0,
        ..Settings::default()
    };
    let engine = Engine::start(EngineConfig::from_settings(&settings, &paths), || {});

    loop {
        match &engine.snapshot().state {
            EngineState::Starting => std::thread::sleep(Duration::from_millis(50)),
            EngineState::Running => break,
            EngineState::Failed(error) => anyhow::bail!("engine failed: {error}"),
        }
    }
    if let Some(warning) = &engine.snapshot().warning {
        println!("warning: {warning}");
    }

    println!("resolving {} ...", source.label());
    engine.send(Command::Inspect { request: 1, source });
    let mut target = None;
    loop {
        for event in engine.poll_events() {
            match event {
                Event::Inspected(preview) => {
                    println!(
                        "{} ({}, {} files)",
                        preview.name,
                        format::bytes(preview.total_bytes),
                        preview.files.len()
                    );
                    engine.send(Command::Add(preview.into_request(&folder, None, false)));
                }
                Event::InspectFailed { error, .. } => anyhow::bail!("could not resolve: {error}"),
                Event::Added { id, .. } => target = Some(id),
                Event::AlreadyAdded { name } => println!("{name} was already added, resuming"),
                Event::Completed { name, .. } => {
                    println!("completed: {name}");
                    engine.shutdown();
                    return Ok(());
                }
                Event::Error { action, message } => anyhow::bail!("could not {action}: {message}"),
            }
        }

        let snapshot = engine.snapshot();
        let torrent = match target {
            Some(id) => snapshot.torrent(id),
            None => snapshot.torrents.first(),
        };
        if let Some(torrent) = torrent {
            println!(
                "{:?} {} of {} ({}) down {} up {} peers {}/{} eta {}",
                torrent.status,
                format::bytes(torrent.progress_bytes),
                format::bytes(torrent.total_bytes),
                format::percent(torrent.fraction()),
                format::speed(torrent.download_speed),
                format::speed(torrent.upload_speed),
                torrent.peers.connected,
                torrent.peers.seen,
                torrent.eta.map_or_else(|| "-".to_owned(), format::duration),
            );
            if torrent.finished && target.is_none() {
                println!("already complete");
                engine.shutdown();
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
