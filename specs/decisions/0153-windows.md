# ADR 0153: Building for Windows

## Context

The app runs on Linux and macOS. The owner wants a Windows release, with the permission cards and the sandbox working there first (2026-12-28).

## Decision

Windows gets its own side wherever the app called Linux directly, behind the same functions, so that the rest of the code stays one.

- **The permission rules** (`moon-gate`) ask a small layer, `system/`, about files: what a file's identity is, where an open file really is, which places are private and which start programs. The rules themselves are the same. Windows' side has its own lists (`AppData`, the Startup folder, PowerShell's profiles, `C:\Windows`, `C:\Program Files`), and refuses the ways only Windows has to write one path as another: hidden streams (`a.txt:b`), device names (`NUL`), names that end with a dot or a space, a drive without a folder (`C:a.txt`), and `\\` paths to devices and other computers.
- **Windows of the app talk to each other** through a path one of them listens at (`moon_core::local_socket`). On Linux that is a socket file. On Windows it is a named pipe that only this PC can reach.
- **Commands** run in the `bash` that comes with Git for Windows (`moon_core::bash`), so that agents write the same commands everywhere. The app needs Git anyway. It never uses the `bash.exe` in Windows' own folder, which starts a separate Linux system. Terminals start PowerShell.
- **One function names a folder**, `moon_gate::canonical`, for the app and the rules alike. The standard library's answer starts with `\\?\` on Windows. With it the app didn't find a project's files, and the rules took the home folder for an unknown one and refused every write, because each Windows home folder holds an old link named `Cookies`, like a browser's profile.
- **Paths that the screens, agents and Linux containers see** are written with `/` (`moon_core::slashes`).
- **The sandbox** has no Windows side yet. `Sandbox::set_up` says so, and commands ask, as on any PC where the sandbox doesn't work.

- **The app has a console without a window**, which every program it starts shares. Without one, each `git` or `bash` would open a black window for a moment.
- **The installer** is made with NSIS by the server (`.forgejo/workflows/release-windows.yml`). It installs for one user, without an administrator. Windows' own web view is downloaded where it is missing.

Windows programs are built on Linux with the `x86_64-pc-windows-gnu` target and MinGW, and tested in a Windows 11 virtual machine.

## What is not done

- **The app itself has not run on Windows.** What has: the tests of `moon-gate`, `moon-core`, `moon-terminal` and `moon-coder`, in the virtual machine.
- **Whatever needs Git is untested there**, since the virtual machine has none: 13 tests of `moon-coder` fail for that reason alone, and tests in `moon-core` skip themselves without Git.
- **The tests with a stand-in for Claude Code** are a shell script and run on Linux only.
- **The sandbox.** The plan is a separate account with few rights, made by the installer, that commands run under, so that Windows itself keeps them out of the user's files.
- **`moon-remote`, the program for remote computers**, stays Linux only. The app's window can still reach one.
- **The Notes screen** has no Windows view. It says so when it is opened.
- **The SSH agent** isn't handed to containers.

## Rejected alternatives

- **The Windows Subsystem for Linux** for the sandbox. It is a separate install with an administrator's yes and a restart, and projects on the Windows drive are slow in it.
- **A pipe library.** Tokio, which the app uses already, has pipes.
