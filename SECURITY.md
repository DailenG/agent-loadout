# Security policy

## Supported versions

Surjection is in early development. Security fixes go into the next release
only; there are no backports.

| Version | Supported |
|---|---|
| Latest release | Yes |
| Older releases | No; update to the latest release |
| `main` branch | Fixes land here first |

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub's private
vulnerability reporting:
<https://github.com/DailenG/surjection/security/advisories/new>
(the repository's **Security** tab, **Report a vulnerability**).

Do not open a public issue, pull request or discussion for a suspected
vulnerability.

Include what you can of:

- the Surjection version (`surject --version`) and OS;
- the steps to reproduce, or a proof of concept;
- the impact you expect (for example a secret value reaching the store, a
  client file outside Surjection's ownership being changed, a project manifest
  applied without trust, a path escape on skill import).

Do not include real secrets or real client configuration in the report;
redact them or use throwaway values.

You can expect an acknowledgment within a week. We will keep you informed
while a fix is prepared, credit you in the advisory and the
[changelog](CHANGELOG.md) unless you prefer otherwise, and publish a GitHub
security advisory once a fixed release is out.

## Scope

In scope: the `surject` CLI, the desktop app, the installers and packages
built from this repository, and the release and packaging workflows.

Out of scope: vulnerabilities in the AI clients Surjection configures, in MCP
servers themselves, or in third-party secret providers (1Password, the OS
keyring), unless Surjection's use of them causes the problem.

How Surjection protects secrets and client files is described in
[docs/security.md](docs/security.md).
