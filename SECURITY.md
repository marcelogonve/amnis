# Security policy

Amnis handles data that comes from strangers: torrent files, magnet links,
peers, trackers and the DHT. Reports about how that data could be used against
the person running Amnis are very welcome.

## Supported versions

Only the [latest release](https://github.com/marcelogonve/amnis/releases/latest)
receives fixes. If you are on an older version, please check that the problem
is still there after updating.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Report it privately through GitHub instead, with the
[report form](https://github.com/marcelogonve/amnis/security/advisories/new).
You can also reach it from the Security tab of the repository, under "Report a
vulnerability". Only the maintainer can read what you send.

It helps to include:

- the version of Amnis and the operating system;
- what an attacker gains, and what they need for it: a crafted torrent file or
  magnet link, a hostile peer or tracker, a position on the same network;
- the steps, or a file, that reproduce the problem.

The answer comes in that same report. Amnis is maintained by one person in
their spare time, so it can take a few days. Once a fix is released, the report
is published as a security advisory that credits you, unless you would rather
not be named.

## What is in scope

- Crashes, hangs or memory exhaustion caused by data from the network or by a
  torrent file.
- Reading or writing files outside the folder chosen for a download.
- Anything that lets someone else run code, or change the settings, of an
  Amnis they do not control.
- A released package that does not match the source it claims to be built
  from.

The BitTorrent protocol itself is implemented by
[librqbit](https://github.com/ikatson/rqbit). A problem there is best fixed
there, but report it here if you are not sure where it belongs.

Some things are how BitTorrent works and not vulnerabilities of Amnis: the
peers of a torrent can see your address and which torrent you are sharing, and
so can the trackers and the DHT.
