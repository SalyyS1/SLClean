# SLClean

A Windows cleaner for people who write code, play games and run AI tools on the same small drive.

[Tiếng Việt](README.vi.md) · [Download](https://github.com/SalyyS1/SLClean/releases) · [Command line and CI](docs/cli-and-ci.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/clean-en-dark.png">
  <img src="docs/img/clean-en-light.png" alt="The Clean screen, shown with sample data">
</picture>

Open it and it starts scanning. You get one number, what can be removed right now without losing anything, and one button. If you care about the details, everything is listed underneath.

Nothing is deleted until you confirm. There are no ads and no telemetry; the only network traffic is the check for a new version, which you can turn off.

## Install

Get `SLClean_<version>_x64-setup.exe` or the single-file `SLClean-portable.exe` from [Releases](https://github.com/SalyyS1/SLClean/releases). Neither needs administrator rights.

The files are not code-signed, so SmartScreen will warn on first launch. Compare the download with `SHA256SUMS.txt`, then choose **More info → Run anyway**.

## What it cleans

Items are split by what happens when you remove them:

| | Examples | Ticked for you |
|---|---|---|
| **Safe to clean** | browser and app caches, npm, pip, uv, Windows Update downloads, old Claude Code versions, installers left by app updaters | yes |
| **Downloads or builds again** | `target`, `node_modules`, Gradle and Maven caches, Minecraft libraries | no |
| **Look before cleaning** | AI session transcripts, editor file history, `D:\tmp`, `Windows.old`, the Recycle Bin | never |

Build folders are searched for on every fixed drive, including the scratch folders where Antigravity, Codex and Claude Code keep projects.

## Why the number is lower than in other cleaners

SLClean counts the space you will actually get back:

- It adds up the space files take on disk, not their length. Compressed, sparse and cloud-only files take less than they claim.
- uv, pnpm and Bun share package files with your projects through hard links. Deleting the cache does not free those, so they are shown but not counted.
- A folder inside another folder on the list is counted once.
- In temp folders, files from the last 24 hours stay, and so does any folder a program is running from. The size shown already leaves them out.

Cleaning follows the same rules, and afterwards you see how much free space each drive gained. Moving things to the Recycle Bin frees nothing until you empty it, and the app says so.

## The other screens

- **Storage**: folders by size, files over 100 MB, and identical files. Run as administrator, it reads the NTFS file table directly, which is faster and includes restricted folders. At least one copy of a duplicate always stays.
- **Apps**: uninstall one or many, find folders left by removed apps, update through winget.
- **Tools**: startup entries, memory, reversible Windows tweaks, which app is holding a file, and your AI sessions.
- **History**: past clean-ups, what grew between two scans, HTML and CSV reports.

## What it will not touch

Drive roots, Windows itself, `Program Files` runtimes, your home folder and its standard subfolders, `.ssh`, `.gnupg`, and WSL or Docker disks are refused inside the cleaner, whatever the interface asks for. Junctions and symlinks are removed as links and never followed.

Folders you list under **Settings → Folders to leave alone** are neither scanned nor cleaned.

## Limits

- "Last opened" comes from what Explorer, the Start menu and the taskbar record. Tools you only start from a terminal can look unused.
- Leftover folders are matched by name against installed apps. Check unfamiliar ones before deleting.
- Windows 10 and 11, x64.

## Build it

You need Rust, the Visual Studio C++ build tools and Node.js 22.

```bat
npm install
npm run dev
npm run build
```

Checks:

```bat
npm run test:rust
npm run check:strings
npm run verify:ui
```

`verify:ui` opens the interface in headless Chrome with sample data and walks through every screen. The interface is plain HTML, CSS and JavaScript modules in `ui/`; the scanner and cleaner are Rust in `src-tauri/src/`. Start with `catalog_specs.rs` to add a location to clean.

## Licence

[MIT](LICENSE)
