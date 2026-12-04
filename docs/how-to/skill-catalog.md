# Find and install a skill from a catalog

For anyone who wants a ready-made skill (for example Anthropic's `pdf`
skill) without hunting for its repository. At the end, the skill is in
Surjection's store, scanned by Surjection and optionally by SkillSpector, and
enabled for the clients you choose.

## Before you start

- Surjection is installed ([Install and bring in your existing setup](first-run.md)).
- Searching a catalog contacts its website, so **online catalogs are off
  until you turn them on**. Surjection asks once and names the hosts; only
  your search words are sent.
- Optional: a second scanner. [NVIDIA SkillSpector](https://github.com/NVIDIA/SkillSpector)
  runs on this computer beside Surjection's built-in scan. Turn it on in
  **Settings > Security** (**Set up SkillSpector**, then **Use
  SkillSpector**), or with `surject scanner setup` and `surject scanner
  enable`. The steps below work without it.

## Steps

1. Open **Install** in the sidebar, then **Browse**. The first time,
   Surjection asks **Turn on online catalogs?** and lists the hosts it would
   contact. Choose **Turn on online catalogs** (or **Not now**: nothing is
   contacted).
2. **Search.** Type a few words in **Search catalogs** and choose
   **Search**. Each catalog has its own section: the Official MCP Registry,
   Anthropic skills, skills.sh and the taps you added. A result shows its
   kind, an **Official** mark for Anthropic's own skills, and how it is
   pinned ("Pinned to a1b2c3d", "Follows branch main", "Not pinned").
   Under the search box, **Everything** or **MCP servers only** narrows
   the results (Add server's **Browse catalogs** opens it with MCP servers
   only).

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/skill-catalog-browse.dark.webp"><img src="../media/skill-catalog-browse.light.webp" alt="Install, Browse with the search pdf: the Anthropic skills catalog lists pdf, marked Skill and Official, with its Details button highlighted." width="1280" height="800"></picture>

3. Choose **Details** on the result. It shows where the skill comes from
   (catalog, repository, folder, commit) and its license. Choose **Review
   skill**. Surjection fetches the skill and scans it; nothing is installed
   yet.
4. **Read the review.** It shows the source, the files and the scans:
   - **Built-in scan**: Surjection's own rules, offline (download-and-run
     commands, credential theft, hidden text, prompt injection and more).
   - **External scan**: SkillSpector, when it is on. It runs on this
     computer while the review is open ("Scanning with SkillSpector on this
     computer: ...", then how many of SkillSpector's checks are done, such
     as "7 of 22 checks done (last: Supply chain)"); **Install after both scans** waits until it finishes or
     you choose **Cancel scan**. Content SkillSpector scanned before shows
     its result at once, with the date and **Scan again**.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/skill-catalog-review-running.dark.webp"><img src="../media/skill-catalog-review-running.light.webp" alt="Review pdf: the built-in scan is clean with 0 findings and SkillSpector 2.13.7 is still scanning, with a Cancel scan button and Install after both scans not yet available." width="908" height="538"></picture>

   Don't want to wait? Open the menu beside the Install button and choose
   **Install now; SkillSpector checks in the background**. The skill is
   installed right away (a SkillSpector scan still running in the review
   is canceled first), and its card on the Skills page shows
   SkillSpector's progress and then its verdict; a dangerous verdict raises
   a warning with **Disable everywhere**. Surjection remembers this choice
   on this computer.

   When both are done, read the findings:

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/skill-catalog-review-done.dark.webp"><img src="../media/skill-catalog-review-done.light.webp" alt="The same review once SkillSpector finished: both scans clean with 0 findings, and the Install after both scans button highlighted." width="908" height="452"></picture>

   Warnings never block. A **dangerous** finding from either scan blocks
   the install until you read it and choose **Install anyway**. A clean
   scan is not a guarantee: skills instruct your agents, so still read
   what you install.
5. Choose **Install after both scans** (or **Install now**). The first time you install from a repository you
   haven't trusted, Surjection asks how far to trust it: **Trust this time
   only**, or **Always trust** the repository (or everything from its
   owner). Choose, then **Trust once and continue** or **Always trust and
   continue**. Trusting never skips the scan.
6. **Enable it for clients.** Open **Skills**, select the skill, and turn
   it on per client under **Enable in tools** (the skill is linked or
   copied into each client's skill folder).

![Finding and installing a skill: search pdf, Details, Review skill, SkillSpector scanning and then clean, and Install.](../media/skill-catalog.webp)

## On the command line

```sh
surject catalog online on                    # once, on this machine
surject catalog search pdf
surject catalog show anthropic-skills/pdf
surject skills add catalog:anthropic-skills/pdf
surject skills enable pdf --client claude-code --client omp
```

`surject skills add` shows the scan's findings and asks the trust question
in a terminal; in a script, pass `--trust-source` (once) or
`--trust-source=repo` (always). A dangerous verdict installs nothing
(exit code 8) unless you pass `--allow-dangerous`. With SkillSpector on
(`surject scanner enable`), it runs in the same command.

## Check that it worked

- A notification says "Installed pdf as pdf." with **View**, which opens
  the **Skills** page with the skill's card expanded.
- `surject skills ls` lists it; after you enable it, the client's skill
  folder has a `pdf` folder (or link).
- **Settings > Sources** lists the source if you chose to always trust it.

## Undo

The install is a store commit: **History**, select "skill: add pdf from
https://github.com/anthropics/skills@8c1d2e3",
**Restore this version** on the commit before it, or remove the skill with
the trash button on its card (`surject skills rm pdf`). Remove a trust
decision in **Settings > Sources** (**Revoke**). See
[Undo a change or restore a client file](undo.md).

## More detail

- [User guide, Catalogs](../user-guide.md#catalogs) and
  [Online catalogs and privacy](../user-guide.md#online-catalogs-and-privacy)
- [User guide, The built-in scan](../user-guide.md#the-built-in-scan),
  [SkillSpector](../user-guide.md#skillspector-optional-second-scanner) and
  [Source trust](../user-guide.md#source-trust)
- [Concepts, Sources, trust and the scan](../concepts.md#sources-trust-and-the-scan)
