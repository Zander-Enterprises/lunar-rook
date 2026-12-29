# ADR 0159: Releases from the server

## Context

1.0.0 is the first release. Until now the app came from a build folder, and the Notes screen's program had to be built apart and copied by hand.

## Decision

- **A tag builds the packages on our Forgejo server** (`.forgejo/workflows/release.yml`) and puts them in a draft release. A person tries those files and publishes the draft, so what was tried is what people get.
- **All parts have one version**, in `Cargo.toml` and `package.json`. The job stops when they or the tag differ.
- **Notes come with the packages**, built from one fixed commit of our Trilium fork, with the Node version that the fork names. The download of Node is checked against its published checksums.
- **For Linux there is a `.deb` and an archive.** The archive installs for one user, beside older versions, with the script that a build from the code uses too.
- **The name shown is Rook IDE**, also of the package. The names of its files and data folders stay as they are ([ADR 0140](0140-shown-as-rook-ide.md)), so a release finds the sessions of earlier builds.

## Limits

- **Nothing is signed**, and the app doesn't look for updates.
- **x64 only**, for Linux and Windows. The Windows installer is an early version ([ADR 0153](0153-windows.md)).

## Rejected alternatives

- **AppImage.** It would carry its own copy of the web view, which often fails with the graphics drivers of rolling distributions, the owner's among them.
- **Publishing right from the job.** The first person to try a package would be a user.
