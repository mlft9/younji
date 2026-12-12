# Code signing policy

> **Status: the Windows installers are not code signed.** The installers published in the
> [releases](https://github.com/mlft9/younji/releases) carry no Microsoft Authenticode signature,
> so Windows SmartScreen may warn before running them. Check each download with
> `SHA256SUMS.txt` and the provenance attestation, as described in the
> [README](../README.md#verify-what-you-download).
>
> A first application to the [SignPath Foundation](https://signpath.org/) open source program was
> declined because the project does not have enough public visibility yet. A new application is
> planned once the project is better known. This page describes the policy that will apply from
> the first signed release.

## What gets signed

- Only the Windows installers of Younji (`*-setup.exe` and `*.msi`) built from this repository,
  [mlft9/younji](https://github.com/mlft9/younji).
- Only release builds produced by the project's GitHub Actions workflow
  ([`release.yml`](../.github/workflows/release.yml)), triggered by a version tag, from the public
  source code of this repository. No binary built on a personal machine is ever submitted for
  signing.
- Third-party binaries shipped inside the installer are not signed with the project's certificate.

Each signing request must be approved manually by an approver (see below) before the signed
installers are published. Releases are first created as drafts and published by hand once the
artifacts have been checked.

## Team roles

Younji is maintained by a single person.

| Role | Member |
|---|---|
| Committers and reviewers | Maxime ([@mlft9](https://github.com/mlft9)) |
| Approvers | Maxime ([@mlft9](https://github.com/mlft9)) |

- **Committers** may push to the repository. Changes reach the `main` branch through pull
  requests; external contributions are reviewed before being merged.
- **Reviewers** review pull requests, including contributions from external contributors and code
  proposed by AI assistants, before they are merged.
- **Approvers** approve each signing request and each release.

All team members use multi-factor authentication on their GitHub account. Creating version tags
is restricted to repository administrators.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically
requested by the user or the person installing or operating it.

In detail:

- Younji contains **no telemetry, analytics, crash reporting or advertising**.
- Network connections are only made to the servers the user chooses to connect to (SSH, SFTP,
  RDP).
- **Update check**: only when the user clicks *Check for updates* in the settings, Younji
  downloads `latest.json` from GitHub
  (`https://github.com/mlft9/younji/releases/latest/download/latest.json`) and, if the user
  accepts the update, the installer from the same GitHub release. There is no automatic or
  background check. GitHub receives the usual request data (such as the IP address), as for any
  download; see the [GitHub privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).
- **Links**: a web link is opened in the system browser only when the user clicks it.
- Connection profiles, credentials and keys are stored locally, in an encrypted vault, and are
  never sent to the project or to any third party.

## Reporting a problem

To report a vulnerability or a suspected misuse of the signing certificate, follow the
[security policy](../SECURITY.md) and do not open a public issue.
