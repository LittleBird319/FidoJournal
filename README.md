# FidoJournal

**Fido: your secrets are safe with me.**

Fido is a private journal for Windows. Everything you write stays on your computer. It's built for screen reader users first (JAWS, NVDA, Narrator), and works fully from the keyboard.

Fido is a diary, not a doctor, therapist, counselor, lawyer or any other professional, and it never gives that kind of advice.

## Download

Get **FidoJournal-Setup-x.x.exe** from the [latest release](https://github.com/LittleBird319/FidoJournal/releases/latest). Fido checks for updates and installs them when you say so. Updating never changes your journal, backups or settings.

## Fido 4 is written in Rust

Fido 4 is a rewrite in Rust with wxDragon and Accessware, for better speed and much less memory: about 57 MB instead of 180 MB. It installs in place of the C# Fido (and the Rust preview), and opens the same journal, backups, calendar and settings. The first time it opens a journal, it keeps a copy of it as the C# Fido left it, in the backups folder.

The C# Fido's code (up to version 3.5) is still in this project's history, and its installers are in the older releases.

Press F1 in Fido for every keyboard shortcut.

## What's in the code

- `core`: everything that isn't the window: the journal, Fido's thinking, learning, the calendar, Word files, connections. Its tests run on any computer.
- `src/app`: the windows, menus and keys, built with wxDragon, and the parts that talk to Windows.
- `installer`: the NSIS installer.
- `patches`: copies of wxdragon-sys and prism-sys with the small changes Fido needs to build for Windows from Linux.

## Building

`./build.sh 4.0.10` builds Fido.exe for Windows from Linux with MinGW, runs the core's tests, fetches the speech engine (whisper.cpp) and builds the installer with NSIS.
