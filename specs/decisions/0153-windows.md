# ADR 0153: Building for Windows

## Context

The app runs on Linux and macOS. The owner wants a Windows release, with the permission cards and the sandbox working there first (2026-12-28).

## Decision

Windows gets its own side wherever the app called Linux directly, behind the same functions, so that the rest of the code stays one.

- **The permission rules** (`moon-gate`) ask a small layer, `system/`, about files: what a file's identity is, where an open file really is, which places are private and which start programs. The rules themselves are the same. Windows' side has its own lists (`AppData`, the Startup folder, PowerShell's profiles, `C:\Windows`, `C:\Program Files`), and refuses the ways only Windows has to write one path as another: hidden streams (`a.txt:b`), device names (`NUL`), names that end with a dot or a space, a drive without a folder (`C:a.txt`), and `\\` paths to devices and other computers.
- **Windows of the app talk to each other** through a path one of them listens at (`moon_core::local_socket`). On Linux that is a socket file. On Windows it is a named pipe that only this PC can reach.
- **The sandbox** has no Windows side yet. `Sandbox::set_up` says so, and commands ask, as on any PC where the sandbox doesn't work.

Windows programs are built on Linux with the `x86_64-pc-windows-gnu` target and MinGW, and tested in a Windows 11 virtual machine.

## What is not done

- **Nothing has run on Windows yet.** The app type-checks for it, and the tests for the rules and the pipes are built and waiting for the virtual machine.
- **Commands** are started with `bash`, which Windows doesn't have unless Git brought it.
- **The sandbox.** The plan is a separate account with few rights, made by the installer, that commands run under, so that Windows itself keeps them out of the user's files.
- **`moon-remote`, the program for remote computers**, stays Linux only. The app's window can still reach one.
- **The Notes screen** has no Windows view.
- **The SSH agent** isn't handed to containers.
- **An installer.**

## Rejected alternatives

- **The Windows Subsystem for Linux** for the sandbox. It is a separate install with an administrator's yes and a restart, and projects on the Windows drive are slow in it.
- **A pipe library.** Tokio, which the app uses already, has pipes.
