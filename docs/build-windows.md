# OpenSCL4 on Windows

The current desktop client is `desktop/` (Slint), packaged as `openscl4.exe`. The libcosmic application in `gui/` is [legacy](../gui/README.md).

## Prerequisites

Install Rust via rustup, the MSVC C++ build tools with a Windows SDK, and Python 3.11+. `rust-toolchain.toml` selects the required Rust toolchain. Windows release packaging targets `x86_64-pc-windows-msvc`; add that target with rustup if it is missing.

For an installer, install the exact Inno Setup version from [`.build-tool-versions`](../.build-tool-versions). The release script searches `ISCC`, `.local/iscc/ISCC.exe`, and the usual Inno Setup 6 installation path. `ISCC` can name the compiler executable explicitly. Bash and `just` are not needed for the commands below.

## Development

From the repository root in PowerShell:

```powershell
cargo build --locked --bin openscl4
.\target\debug\openscl4.exe
```

Started without arguments the executable opens the window. With a subcommand it is the command line and prints to the terminal it was started from, for example `.\target\debug\openscl4.exe list-models --json` or `.\target\debug\openscl4.exe device --help`; the packaged portable and installed `openscl4.exe` behave the same way. The release program is a console application on purpose: `cmd` and Windows PowerShell wait for it, so every command leaves its exit code in `%ERRORLEVEL%`/`$LASTEXITCODE` and its output belongs to that terminal. A window start releases its console before the window appears: only this process detaches, so a console shared with the terminal that started the window stays visible and a console created for this process alone closes. Started from Explorer or a shortcut a console window may flash briefly, and because the shell waits for the program, starting the window from a terminal keeps that terminal busy until the window is closed.

For an optimized executable without packaging:

```powershell
cargo build --locked --release --bin openscl4
```

The output is `target/release/openscl4.exe`. `--profile release-fast` uses the workspace's thin-LTO profile; it is a development option, not the profile used by the release workflow.

## Packages

```powershell
python scripts/release.py build windows
```

This builds the explicit Windows x64 target and writes a portable EXE, per-user installer and `build-windows.json` under `build-output/`. The names include the workspace version: `openscl4-VERSION-windows-x86_64.exe` and `openscl4-VERSION-windows-x86_64-setup.exe`. Use `--allow-dirty` only for a local preview.

The installer does not update a running OpenSCL4: the app holds `Local\OpenSCL4-Setup`, which `AppMutex` checks, so Setup asks for the app to be closed before it replaces `openscl4.exe`. In silent mode the same prompt can block the run, so stop the app before an unattended install. A build released before this check holds no mutex and cannot be detected; close it by hand before the first update over it. To check a running app without the installer:

```powershell
$mutex = $null
[System.Threading.Mutex]::TryOpenExisting('Local\OpenSCL4-Setup', [ref]$mutex)
```

The installer and application have their own OpenSCL4 identity. Initial Windows packages do not have Authenticode signatures. See [release preparation](build-release.md) for versioning, checksums and publication gates.

## Data and testing

The default data directory is `%APPDATA%/openscl4`; `OPENSCL4_CONFIG_DIR` overrides it for isolated tests. The Slint settings file is `openscl4-config.toml`, alongside `database.sqlite`. No automatic import from OpenSCQ30 is performed.

The release CI uses a Windows runner and tests the Rust library and current desktop client. A successful build does not establish physical headphone behavior or installer upgrade compatibility; record these separately before a stable release.
