# utsushi

utsushi (映し / 写し: a reflection, a copy) is a VNC (RFB) server for Windows, written in Rust. It is designed to run as a Windows service, to show and control both the console session and Remote Desktop sessions, and to keep client connections alive across UAC prompts, the lock screen, logoff/logon and session changes.

**Status:** pre-alpha. Display, keyboard, mouse and clipboard work, with Ctrl+Alt+Del, TLS and Japanese input; pixels go out as ZRLE, or uncompressed to clients that do not know it. There is no installer yet.

## Supported platforms

Planned: Windows 11 (24H2 or later) and Windows Server 2025, minimum build 26100, as native x64 and arm64 builds. Only Windows versions in mainstream support are covered; see the design for the exact list.

## Design

See [docs/design.md](docs/design.md). The configuration file is described in [docs/configuration.md](docs/configuration.md).

## Licence

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
