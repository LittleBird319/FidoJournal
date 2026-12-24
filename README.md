# FidoJournal

**Fido: your secrets are safe with me.**

Fido is a private journal for Windows. Everything you write stays on your computer. It's built for screen reader users first (JAWS, NVDA, Narrator), and works fully from the keyboard.

Fido is a diary, not a doctor, therapist, counselor, lawyer or any other professional, and it never gives that kind of advice.

## Fido is now written in Rust

This code is the new Fido, rewritten in Rust with wxDragon and Accessware for better speed and much less memory: about 57 MB instead of 180 MB. It is still a preview, installed as **Fido Rust preview**. It opens the same journal, backups, calendar and settings as the C# Fido, and it won't open the journal while the C# Fido has it open.

The C# Fido's code (up to version 3.5) is still in this project's history, and its installers are in the [releases](https://github.com/LittleBird319/FidoJournal/releases).

Press F1 in Fido for every keyboard shortcut.

## What's in the code

- `core`: everything that isn't the window: the journal, Fido's thinking, learning, the calendar, Word files, connections. Its tests run on any computer.
- `src/app`: the windows, menus and keys, built with wxDragon, and the parts that talk to Windows.
- `installer`: the NSIS installer.
- `patches`: copies of wxdragon-sys and prism-sys with the small changes Fido needs to build for Windows from Linux.

## Building

`./build.sh 0.10.4` builds Fido.exe for Windows from Linux with MinGW, runs the core's tests, fetches the speech engine (whisper.cpp) and builds the installer with NSIS.
