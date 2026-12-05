# Stop 1Password prompts with a service account

For anyone who keeps MCP secrets in 1Password and gets an approval prompt
every time a client starts a server. At the end, Surjection reads those
secrets with a 1Password service account, so servers start without a
prompt. It works with personal (individual) and Families accounts too, but
1Password's own guide is written for teams, and two steps differ for a
personal account: where the items can live, and the request limits.

## How it works

Without a service account, `surject exec` (which starts a server and hands
it its secrets) asks the 1Password CLI, `op`, for each value, and the
1Password app asks you to approve it. With a service account token stored
in Surjection, `surject exec` gives the token to `op` (never to the server),
and `op` signs in as the service account instead of as you. No app, no
prompt.

The service account is a separate, limited user:

- It sees only the vaults and Environments you pick when you create it,
  and that choice can't be changed later (you create a new one instead).
- It can't be given your built-in **Personal** vault (individual
  accounts), your **Private** vault, a Business account's **Employee**
  vault, or the default **Shared** vault of a Families account. Items your
  servers use have to be in a vault you created yourself.
  This is the step that most often goes wrong with a personal account.

## Before you start

- Your servers already use 1Password references (`op://...`); see
  [Use 1Password (optional)](onepassword.md).
- 1Password CLI 2.18.0 or later. **Settings > Secrets** shows the version.
- You can sign in to your account on [1Password.com](https://start.1password.com/signin).
  On an individual or Families account you are the owner, so there is
  nothing to turn on first. On Teams or Business, owners and
  administrators can create service accounts, or allow others to.

## Steps

1. **See which items your servers use.** Open **Settings > Secrets**. The
   alias list shows each alias's reference, for example
   `op://Personal/GitHub PAT/credential`. The part after `op://` is the
   vault.
2. **Move those items to a vault the service account can use.** If they
   are in Personal, Private, Employee or the Families Shared vault, create a new
   vault (for example `MCP`) in the 1Password app or on 1Password.com, and
   move the items into it. Keep only what your servers need there: the
   service account will be able to read everything in it.
3. **Point the aliases at the new place.** A moved item has a new
   reference (`op://MCP/GitHub PAT/credential`). In **Settings > Secrets**,
   choose **Check all**, and for each alias that is now missing pick
   **Choose a 1Password item** with the new reference. Or on the command
   line:

   ```powershell
   surject secrets set GITHUB_TOKEN --ref 'op://MCP/GitHub PAT/credential'
   ```

   In the default instant mode the change is applied when you save; in
   review mode, choose **Review and apply**.
4. **Create the service account** on 1Password.com:
   1. Sign in, then open the
      [service account wizard](https://start.1password.com/developer-tools/infrastructure-secrets/serviceaccount/?source=dev-portal)
      (or **Developer > Directory**, then **Other** under Infrastructure
      Secrets Management, then **Create a Service Account**).
   2. Name it, for example `Surjection on my laptop`.
   3. Don't let it create vaults.
   4. Choose the vault from step 2, and with the settings icon next to it,
      give it only **read** access.
   5. If an alias maps a 1Password Environment (**Map a 1Password
      Environment...**), choose that Environment too. Environments can
      only be granted here, in the wizard.
   6. Choose **Create Account**, then **Save in 1Password**. The token is
      shown only once, so save it before you close the window. Save it in
      your Personal or Private vault, not in the vault the service account
      reads.
5. **Give the token to Surjection.** In **Settings > Secrets**, next to
   **1Password service account token**, choose **Set token...** and paste
   it. It is kept in the OS keyring. Or, without the clipboard: in the
   1Password app, open the item you saved in step 4, use **Copy Secret
   Reference** on the token field, and run

   ```powershell
   op read '<the reference you copied>' | surject secrets service-account set
   ```

6. **Restart your clients.** Servers started from now on use the service
   account.

1Password's guide for the same steps, with the command-line way to create
a service account: [Get started with 1Password Service Accounts](https://www.1password.dev/service-accounts/get-started#create-a-service-account).

## Check that it worked

In Settings > Secrets, select **Check all** (or run `surject secrets
check`). With a token set, 1Password references are checked as the service
account, so the result is what your servers will get. The app says
"Checked as the 1Password service account"; the command line prints
"1Password references checked as the 1Password service account." An item
the service account can't read shows **Missing**, with this reason under it
(and in `surject secrets check`): "The service account can't read this
item. Service accounts can't use the Personal, Private or Employee vault,
or the default Shared vault of a Families account; move the item to a
vault the service account has."

To test one reference end to end, start any command through `surject exec`
with it:

```powershell
surject exec --ref 'TEST=op://MCP/GitHub PAT/credential' -- whoami
```

It prints your user name, without a prompt, when the service account can
read the item. Otherwise it exits with code 77 and prints, for an item in a
vault the service account doesn't have:

```text
surject-exec: TEST: missing: 1Password item, field or Environment variable not found
```

A bad token prints `TEST: error: 1Password CLI failed ...: invalid service
account token` instead. The value itself is never printed.

Then start a client: its servers should start without an approval prompt.

## Limits on personal and Families accounts

1Password limits how often service accounts can ask for secrets. For
individual and Families accounts: 1,000 reads per hour per token, and 1,000
requests per day for all service accounts of the account together (Teams:
5,000 a day; Business: 10,000 reads an hour and 50,000 a day). Each time a
client starts a server, `surject exec` reads each of that server's
1Password secrets once. **Check all** and `surject secrets check` count
too: one request per `op://` alias, and one per `op-env://` alias. A few
servers restarted a few times a day stay far below this; a script that
starts servers in a loop may not. Past the limit,
servers fail to start until the window resets. See
[Service account rate limits](https://www.1password.dev/service-accounts/rate-limits).

## Undo

- **Clear token** in **Settings > Secrets** (or `surject secrets
  service-account clear`) deletes it from the keyring. `surject exec` goes
  back to the 1Password app and its prompts.
- On 1Password.com, **Developer**, then the service account: delete it or
  revoke its token. A token you no longer use should be revoked, not just
  cleared here.
- Moving items back to Personal is fine once the token is cleared; update
  the references the same way as in step 3.

## More detail

- [User guide, Secrets](../user-guide.md#secrets): providers, delivery
  modes, `surject exec`
- [Security](../security.md): what the token can do and where it is kept
- [Troubleshooting, Secrets](../troubleshooting.md#secrets)
