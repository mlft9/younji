<div align="center">

# Younji

**Desktop SSH, SFTP and RDP client for Windows and Linux, built with security first.**

[![CI](https://github.com/mlft9/younji/actions/workflows/ci.yml/badge.svg)](https://github.com/mlft9/younji/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mlft9/younji?include_prereleases&label=version)](https://github.com/mlft9/younji/releases)
[![License GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

[Website](https://younji.fr/en/) · [Download](https://github.com/mlft9/younji/releases) · [Features](#features) · [Security](#security) · [Contributing](CONTRIBUTING.md)

**English** · [Français](README.fr.md)

</div>

![Younji: split-screen SSH terminal, two sessions on the same server](docs/images/terminal.png)

<!-- RDP screenshot to add from the Windows lab: docs/images/rdp.png -->

Younji brings everything you need to manage servers into a single application: tabbed SSH terminal, SFTP file transfer, RDP remote desktop and local terminal. It is in the spirit of MobaXterm or Termius, with one major difference: **your passwords and keys never leave an encrypted vault**, and every connection is checked against man-in-the-middle attacks.

> **Status: pre-release.** Younji is a personal project under active development. The features below are usable, but expect changes before version 1.0. Detailed progress is in the [roadmap](docs/ROADMAP.md) (in French).

## Features

### Connections
- **SSH** with a password, a key (Ed25519, ECDSA, RSA) or two-factor authentication (TOTP code)
- **FIDO2 hardware keys** (YubiKey…) through the OpenSSH agent
- **SFTP**: a panel that follows the terminal's current directory, or a dual-pane local / remote view
- **RDP remote desktop** right inside a tab (IronRDP), or in the system's RDP client
- **Local terminal**: PowerShell, CMD, WSL, bash, zsh…

### Productivity
- Tabs, **split screen** and **input broadcasting** to several servers at once
- **Host book** with groups, tags and instant search; double-click to connect
- Reusable **identities** shared between hosts
- Command **snippets** with variables
- **SSH key generator**, public key export and deployment to a server
- **Import** of `~/.ssh/config` and `known_hosts`
- Interface in **English and French**, light or dark theme

### Protection
- **Encrypted vault** for all secrets, locked manually or automatically after inactivity
- Unlock with **Windows Hello** or the Linux keyring (optional)
- **Encrypted backup** of the vault, to restore on another machine
- **Signed updates**, verified before installation

## Screenshots

| Host book | Dual-pane SFTP transfer |
|---|---|
| ![Host book imported from ~/.ssh/config](docs/images/hotes.png) | ![SFTP explorer: local folder on the left, server on the right](docs/images/sftp.png) |
| **Keys and host keys in the vault** | **First connection to a server** |
| ![SSH keys generated in the vault and known host keys](docs/images/cles.png) | ![Host key fingerprint to check before accepting](docs/images/tofu.png) |

*Screenshots show the French interface; English is available in the settings.*

## Installation

Download the latest version from the [Releases](https://github.com/mlft9/younji/releases) page.

| System | File | Note |
|---|---|---|
| Windows 10 / 11 | `Younji_<version>_x64_en-US.msi` | Recommended installer, also suited to managed deployment (GPO, Intune…) |
| Windows 10 / 11 | `Younji_<version>_x64-setup.exe` | May be blocked by Microsoft Defender (very likely a false positive, reported to Microsoft): prefer the `.msi` |
| Debian, Ubuntu | `Younji_<version>_amd64.deb` | `sudo apt install ./Younji_<version>_amd64.deb` (also installs FreeRDP 3 when available) |
| Other Linux | `Younji_<version>_amd64.AppImage` | `chmod +x`, then run the file. To open an RDP host in the system client, install FreeRDP 3 (`freerdp` on Fedora and Arch) |

> **Windows SmartScreen**: the installers do not carry a Microsoft code signature (see below). Windows may show "Windows protected your PC": click *More info*, then *Run anyway*, after verifying the file as described below.

### Windows code signing
**The Windows installers are not code signed.** To check that a file really comes from this project, use `SHA256SUMS.txt` and the provenance attestation described below.

A first application to the free open source code signing program of the [SignPath Foundation](https://signpath.org/) was declined because the project is still too young and not visible enough. A new application is planned once the project is better known; the installers would then be signed from the public code of this repository, by GitHub CI.

The signing rules (what is signed, roles, privacy) are described in the [code signing policy](docs/CODE_SIGNING_POLICY.md).

### Verify what you download
Each release publishes `SHA256SUMS.txt` checksums and a **provenance attestation** proving that the files were built by the repository's GitHub CI, from the public code.

```bash
# Linux: checksum
sha256sum --check --ignore-missing SHA256SUMS.txt
# Windows (PowerShell): compare with the matching line of SHA256SUMS.txt
Get-FileHash .\Younji_<version>_x64_en-US.msi -Algorithm SHA256

# Provenance (with GitHub CLI)
gh attestation verify Younji_<version>_x64_en-US.msi --repo mlft9/younji
```

### Updates
In **Settings › Updates**, Younji checks on demand whether a new version exists. Every update is **signed** and its signature is verified before installation: an update that was modified or signed with another key is rejected. No check runs in the background, and Younji sends no telemetry.

## Security

Younji handles access to servers: security is part of the design, not a finishing touch.

- **Encrypted vault**: the master password is derived with **Argon2id** (64 MiB, 3 passes) and data is encrypted with **XChaCha20-Poly1305**. Without the master password the file is unreadable; if it is forgotten, there is no backdoor to recover it.
- **Isolated secrets**: a password or key is entered once, then stays in the application's Rust core. The interface never sees it again; secrets never appear in logs, error messages or the process list, and are wiped from the core's memory when the vault locks. A few copies made by libraries or by the interface cannot be wiped: these limits are listed in [SECURITE.md](docs/SECURITE.md) §6.
- **No man in the middle**: the key of each SSH server and the certificate of each RDP server are remembered on first connection. If they change later, the connection is **refused**, with no "ignore" option. This holds for SSH, for RDP inside a tab (IronRDP) and for FreeRDP on Linux; with the Windows system client (mstsc), the certificate check is left to mstsc, which only shows a warning that the user can accept.
- **Malicious servers**: SFTP file names are validated, dangerous escape sequences are filtered, and authentication prompts sent by the server are clearly labelled as such.
- **Hardened application**: strict content security policy, minimal permissions, no remote content loaded, JavaScript prototypes frozen against a compromised dependency.
- **Supply chain**: dependencies audited on every change (`cargo deny`, `npm audit`), secret scanning in CI, installers signed in an isolated environment with manual approval.

**Known limit**: malware running on your machine *while the vault is unlocked* can spy on what you do. Automatic locking shortens that window, but no client can eliminate it.

Full threat model and cryptographic design: [docs/SECURITE.md](docs/SECURITE.md) (in French).
To report a vulnerability, **do not open a public issue**: follow the [security policy](SECURITY.md).

## What's next?
Phase 2, "Younji, the client that protects you", will add session audit trails, safeguards against dangerous commands, server security audits and tracking of server configuration over time. Details are in the [roadmap](docs/ROADMAP.md).

## Contributing
Feedback and bug reports are welcome in the [issues](https://github.com/mlft9/younji/issues). To build Younji, run the tests or understand how the code is organised, see [CONTRIBUTING.md](CONTRIBUTING.md).

Built with Tauri 2, Rust (russh, IronRDP, RustCrypto) and React.

## License
Distributed under the **GPL-3.0** license: see [LICENSE](LICENSE).
Bundled fonts (Inter, Sora, JetBrains Mono) are under the SIL Open Font License 1.1: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

*Developed with the assistance of Claude Code; the process is described in [ADR-013](docs/DECISIONS.md#adr-013--développement-assisté-par-claude-code) (in French).*
