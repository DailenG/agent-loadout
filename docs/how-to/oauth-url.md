# Add a remote MCP server that signs in with OAuth

For anyone adding a hosted MCP server whose setup page gives only an
address, such as `https://mcp.example.com/mcp`, and says "your client will
ask you to sign in". At the end, the server is in Surjection's store and in
each client you pick, and each client has signed in to it with its own
account.

Surjection does not sign in for your clients. With MCP's OAuth, each client
is its own OAuth app: it registers with the server, opens the sign-in page
and keeps the tokens in its own storage. So Surjection writes the entry (an
HTTP server with no headers), and you sign in once in each client.

## Before you start

- Surjection is installed ([Install and bring in your existing setup](first-run.md)).
- The server's address, exactly as its page shows it, including the path
  (often `/mcp`; an address ending in `/sse` is an SSE server).
- An account with the service the server belongs to.
- If the page gives a token or API key instead of a sign-in, use
  [Add an MCP server from a README or setup page](paste-token.md).

## Steps

1. Open **MCP** in the sidebar and choose **Add**.
2. Fill in the form:
   - **ID**: a short name such as `acme-docs` (letters `a-z`, digits,
     `.`, `_` and `-`). Clients show it as the server's name.
   - **Transport**: **Streamable HTTP** (or **SSE** when the address ends
     in `/sse`).
   - **URL**: the address from the setup page.
   - **Headers**: leave empty. The client adds its sign-in token itself.
3. Under **Enable in clients**, turn on the clients that should get it.
   A client that cannot use a remote server is marked "Not supported"
   (Claude Desktop reads only local servers from its config file; see
   below).

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/oauth-url-form.dark.webp"><img src="../media/oauth-url-form.light.webp" alt="The Add MCP server form with Streamable HTTP, the URL https://mcp.example.com/mcp, no headers, omp, Claude Code and Codex turned on, and Claude Desktop marked Not supported." width="808" height="800"></picture>

4. Choose **Save**. In the default instant mode the client files are
   backed up and written at once.
5. **Sign in from each client.** Restart a client that was open, then:

   | Client | How it signs in |
   |---|---|
   | omp | Run `/mcp reauth <id>` in omp; it opens the sign-in page and keeps the credential with your other sign-ins, not in `mcp.json` ([omp docs](https://omp.sh/docs/mcp#sign-in-with-oauth)). |
   | Claude Code | In a session, run `/mcp`, select the server and choose **Authenticate**; or run `claude mcp login <id>` in your shell. `claude mcp list` shows "Needs authentication" until then ([Claude Code docs](https://code.claude.com/docs/en/mcp)). |
   | Codex | Run `codex mcp login <id>`; it opens the browser. In the ChatGPT desktop app, **Settings > MCP servers** shows **Authenticate** for a server that needs it ([Codex docs](https://developers.openai.com/codex/mcp)). |
   | GitHub Copilot in VS Code | VS Code's Copilot sessions read `~/.copilot/mcp-config.json`, the file Surjection writes for GitHub Copilot. Complete the authorization when VS Code prompts, or use **Authenticate** in the session's server actions ([VS Code docs](https://code.visualstudio.com/docs/agents/reference/mcp-configuration)). Surjection only reads VS Code's own `mcp.json`. |
   | Grok Build | Grok Build supports OAuth for Streamable HTTP and SSE servers ([Grok Build docs](https://docs.grok.com/build/agents-window/mcp)). Its docs do not describe the sign-in step for a server added through `mcp.json`; not verified here. Look for the server under **Customize** in Grok Build. |
   | Claude Desktop, claude.ai | Not through a config file: remote servers are custom connectors. In **Customize > Connectors**, choose **+ Add**, then **Add custom connector**, enter a name and the URL, pick how to sign in, and **Add**; then **Connect**. On Team and Enterprise plans an Owner first adds the connector under **Organization settings > Connectors**, and members then choose **Connect**. The connection comes from Anthropic's cloud, so the server must be reachable from the internet on port 443 ([Claude Help Center](https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp)). Surjection does not manage connectors. |

   Each client signs in once; the token stays in that client. Signing out
   is the client's own command too (for example `/mcp unauth <id>` in omp,
   **Clear authentication** in Claude Code's `/mcp`).

A planned **Add from URL** ([#47](https://github.com/DailenG/surjection/issues/47))
will fill in the ID and transport from the address and list each client's
sign-in step after the save.

## On the command line

```sh
surject server add acme-docs --url https://mcp.example.com/mcp --client omp --client claude-code --client codex
```

`--url` makes it an HTTP server (`--transport sse` for SSE); without
`--header` there are no headers. `--all-detected` enables it for every
detected client. Then sign in from each client as in step 5.

## Check that it worked

- The server has a card on the **MCP** page with a pill for each client,
  and `surject status` shows the entries as in sync.
- Each client lists the server as connected after the sign-in, for
  example `claude mcp list` shows "Connected" instead of "Needs
  authentication".
- If a client keeps asking to sign in, check the URL (the path matters)
  and that no `Authorization` header is set on the server: a header you
  set yourself takes precedence over the client's sign-in in some clients.

## Undo

**Undo this apply** in the notification after saving, or **History**,
select the apply, **Undo this apply** (`surject rollback last`). To remove
the server later: the trash button on its card, or `surject server rm
acme-docs`. Removing it from Surjection does not revoke the sign-in at the
service: each client keeps its own token. Sign out in each client first
if you want the token gone (`/mcp unauth <id>` in omp, `claude mcp logout
<id>` for Claude Code, which also revokes it where the service supports
that), or revoke the app in the service's own account settings.

## More detail

- [User guide, Servers](../user-guide.md#servers)
- [Adapters](../adapters.md): which transports each client supports
- [Undo a change or restore a client file](undo.md)
