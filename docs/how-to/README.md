# How-to guides

Short walk-throughs for one task each, with the app's screens at the
points where you decide something and the command-line equivalent. For
how Surjection works, read [concepts](../concepts.md); for every option, the
[user guide](../user-guide.md) and the [CLI reference](../cli.md).

| Guide | You'll end up with |
|---|---|
| [Install and bring in your existing setup](first-run.md) | Surjection managing the MCP servers and skills your clients already have, tokens moved to the keyring |
| [Add an MCP server from a README or setup page](paste-token.md) | A server pasted from its setup page, its token in the keyring, enabled for the clients you pick |
| [Add a remote MCP server that signs in with OAuth](oauth-url.md) | A hosted server added from just its URL, and each client signed in to it |
| [Find and install a skill from a catalog](skill-catalog.md) | A catalog skill reviewed, scanned (optionally by SkillSpector) and installed |
| [Keep tokens out of config files](secrets.md) | Every secret in the OS keyring, 1Password or an environment variable, none in a file |
| [Use 1Password for your MCP secrets](onepassword.md) | Servers reading their secrets from 1Password items or an Environment, nothing in a file |
| [Stop 1Password prompts with a service account](op-service-account.md) | Servers that start without 1Password approval prompts, on a personal account too |
| [Undo a change or restore a client file](undo.md) | An apply rolled back, or a client file back byte for byte |
| [Move from Loadout to Surjection](move-from-loadout.md) | A Loadout 1.0.x machine moved to Surjection (on Windows, with one script), the old `loadout` command still working |

The screenshots come from the app's demo mode, with made-up servers,
paths and names; your own lists will differ. They follow your light or
dark theme.
