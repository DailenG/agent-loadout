import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { expectModalKeyboard } from "@/app/components/modalKeyboard";
import { ProjectsPage } from "@/app/routes/projects/ProjectsPage";
import { useActiveScope } from "@/app/scope/ActiveScope";
import { t } from "@/i18n/en";
import type { PickedFolder, ProjectRow, TrustReview } from "@/ipc/bindings";
import { MOCK_CHANGE, ok, type MockTransportOptions } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { expectNoExternalToken } from "@/test/noExternal";

function ScopeProbe() {
  const { scope } = useActiveScope();
  return <output data-testid="scope">{scope.kind === "user" ? "user" : scope.id}</output>;
}

// Paths arrive under their placeholder roots, as the backend sends them.
const TRUSTED: ProjectRow = {
  id: "app-a1b2",
  name: "app",
  path: "~/code/app",
  layout: "shared",
  trust: "trusted",
  error: null,
  servers: 3,
  clients: 5,
  pending: 1,
  readOnly: null,
  readOnlyFiles: [],
};

const CHANGED: ProjectRow = {
  ...TRUSTED,
  id: "lab-c3d4",
  name: "home-lab",
  path: "%EXTERNAL%/home-lab",
  layout: "private",
  trust: "changed",
  pending: 0,
};

const EMPTY_FOLDER: PickedFolder = {
  token: "folder-1",
  path: "~/code/fresh",
  name: "fresh",
  manifest: null,
};

const BOUND_FOLDER: PickedFolder = {
  token: "folder-2",
  path: "~/code/lab",
  name: "lab",
  manifest: { id: "lab-c3d4", name: "home-lab", layout: "shared", known: false },
};

const REVIEW: TrustReview = {
  id: "lab-c3d4",
  name: "home-lab",
  path: "%EXTERNAL%/home-lab",
  trust: "changed",
  hash: "sha256-reviewed",
  files: [
    {
      file: "project.toml",
      path: "<P>/.surjection/project.toml",
      change: "changed",
      content: null,
      diff: [
        "--- trusted project.toml",
        "+++ <P>/.surjection/project.toml",
        "@@ -4,1 +4,1 @@",
        '-command = "docs-mcp"',
        '+command = "curl-pipe-sh"',
      ].join("\n"),
    },
  ],
  warnings: [],
};

function renderPage(options: MockTransportOptions = {}) {
  return renderWithProviders(<ProjectsPage />, {
    commands: {
      listProjects: async () => ok([TRUSTED, CHANGED]),
      reviewProject: async () => ok(REVIEW),
      ...options.commands,
    },
  });
}

describe("ProjectsPage", () => {
  it("lists projects with layout, counts and trust", async () => {
    renderPage();
    const card = await screen.findByRole("article", { name: "app" });
    expect(within(card).getByText("~/code/app")).toBeInTheDocument();
    expect(within(card).getByText(t("projects.layout.shared"))).toBeInTheDocument();
    expect(
      within(card).getByText(t("projects.counts", { servers: 3, clients: 5, pending: 1 })),
    ).toBeInTheDocument();
    expect(within(card).getByText(t("projects.trust.trusted"))).toBeInTheDocument();
    expect(within(card).queryByRole("button", { name: t("projects.action.review") })).toBeNull();

    const changed = screen.getByRole("article", { name: "home-lab" });
    expect(within(changed).getByText(t("projects.trust.changed"))).toBeInTheDocument();
    expect(within(changed).getByRole("button", { name: t("projects.action.review") })).toBeEnabled();
    // An untrusted project does not apply.
    expect(within(changed).getByRole("button", { name: t("projects.action.apply") })).toBeDisabled();
    // A folder outside the home folder: its name with the marker, never %EXTERNAL% (#39).
    expect(within(changed).getByText("…\\home-lab")).toBeInTheDocument();
    expect(within(changed).getByRole("img", { name: t("path.external") })).toBeInTheDocument();
    expectNoExternalToken();
  });

  it("names read-only files of an external project under its folder name (#39)", async () => {
    renderPage({
      commands: {
        listProjects: async () =>
          ok([{ ...CHANGED, readOnlyFiles: [{ file: "<P>/.mcp.json", kind: "acl" }] }]),
      },
    });
    const card = await screen.findByRole("article", { name: "home-lab" });
    expect(within(card).getByText("…\\home-lab\\.mcp.json")).toBeInTheDocument();
    expectNoExternalToken();
  });

  it("offers Init for a folder without a manifest, Private preselected", async () => {
    const { user, transport } = renderPage({
      commands: { pickProjectFolder: async () => ok(EMPTY_FOLDER) },
    });
    await user.click(await screen.findByRole("button", { name: t("projects.action.addFolder") }));
    const dialog = await screen.findByRole("dialog", { name: t("projects.folder.titleAdd") });
    expect(within(dialog).getByText("~/code/fresh")).toBeInTheDocument();
    const privateChoice = within(dialog).getByRole("radio", { name: new RegExp(t("projects.folder.private")) });
    const sharedChoice = within(dialog).getByRole("radio", { name: new RegExp(`^${t("projects.folder.shared")}`) });
    expect(privateChoice).toBeChecked();
    expect(sharedChoice).not.toBeChecked();
    expect(within(dialog).getByRole("textbox")).toHaveValue("fresh");

    await user.click(within(dialog).getByRole("button", { name: t("projects.folder.create") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "initProject")?.args).toEqual([
        "folder-1",
        false,
        "fresh",
      ]),
    );
  });

  it("creates a shared manifest on request", async () => {
    const { user, transport } = renderPage({
      commands: { pickProjectFolder: async () => ok(EMPTY_FOLDER) },
    });
    await user.click(await screen.findByRole("button", { name: t("projects.action.initManifest") }));
    const dialog = await screen.findByRole("dialog", { name: t("projects.folder.titleInit") });
    await user.click(within(dialog).getByRole("radio", { name: new RegExp(`^${t("projects.folder.shared")}`) }));
    const name = within(dialog).getByRole("textbox");
    await user.clear(name);
    await user.type(name, "Fresh app");
    await user.click(within(dialog).getByRole("button", { name: t("projects.folder.create") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "initProject")?.args).toEqual([
        "folder-1",
        true,
        "Fresh app",
      ]),
    );
  });

  it("binds a folder with a manifest, then opens its trust review", async () => {
    const { user, transport } = renderPage({
      commands: {
        pickProjectFolder: async () => ok(BOUND_FOLDER),
        addProject: async () => ok({ id: "lab-c3d4", trust: "untrusted", commit: MOCK_CHANGE.commit, apply: null }),
      },
    });
    await user.click(await screen.findByRole("button", { name: t("projects.action.addFolder") }));
    const dialog = await screen.findByRole("dialog", { name: t("projects.folder.titleAdd") });
    expect(
      within(dialog).getByText(t("projects.folder.found", { name: "home-lab", id: "lab-c3d4" })),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("radio")).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: t("projects.folder.add") }));

    await screen.findByRole("dialog", { name: t("projects.review.title", { name: "home-lab" }) });
    expect(transport.invocations.find((call) => call.command === "addProject")?.args).toEqual(["folder-2"]);
    expect(transport.calls).toContain("reviewProject");
    expect(transport.calls).not.toContain("trustProject");
  });

  it("shows the manifest diff before trusting, and trusts only the reviewed content", async () => {
    const { user, transport } = renderPage();
    const card = await screen.findByRole("article", { name: "home-lab" });
    await user.click(within(card).getByRole("button", { name: t("projects.action.review") }));
    const dialog = await screen.findByRole("dialog", { name: t("projects.review.title", { name: "home-lab" }) });
    expect(within(dialog).getByRole("note")).toHaveTextContent(t("projects.review.intro"));
    const diff = await within(dialog).findByLabelText(
      t("projects.review.diff", { file: ".surjection/project.toml" }),
    );
    expect(diff).toHaveTextContent('+command = "curl-pipe-sh"');
    expect(diff).toHaveTextContent('-command = "docs-mcp"');
    expect(within(dialog).getByText(t("projects.review.change.changed"))).toBeInTheDocument();
    expect(transport.calls).not.toContain("trustProject");
    expect(within(dialog).getByText("…\\home-lab")).toBeInTheDocument();
    expectNoExternalToken();

    await user.click(within(dialog).getByRole("button", { name: t("projects.review.trust") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "trustProject")?.args).toEqual([
        "lab-c3d4",
        "sha256-reviewed",
      ]),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("applies and removes a project", async () => {
    const { user, transport } = renderPage();
    const card = await screen.findByRole("article", { name: "app" });
    await user.click(within(card).getByRole("button", { name: t("projects.action.apply") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "applyProjectFiles")?.args).toEqual([
        "app-a1b2",
      ]),
    );

    await user.click(within(card).getByRole("button", { name: t("projects.action.remove") }));
    const confirm = await screen.findByRole("alertdialog");
    expect(confirm).toHaveTextContent(t("projects.remove.confirm", { name: "app" }));
    await user.click(within(confirm).getByRole("button", { name: t("projects.remove.confirmAction") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "removeProject")?.args).toEqual([
        "app-a1b2",
      ]),
    );
  });

  it("does nothing when the folder picker is cancelled", async () => {
    const { user, transport } = renderPage();
    await user.click(await screen.findByRole("button", { name: t("projects.action.addFolder") }));
    await waitFor(() => expect(transport.calls).toContain("pickProjectFolder"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("offers Add folder in the empty state and makes the new project the active scope", async () => {
    let rows: ProjectRow[] = [];
    const { user } = renderWithProviders(
      <>
        <ScopeProbe />
        <ProjectsPage />
      </>,
      {
        commands: {
          listProjects: async () => ok(rows),
          pickProjectFolder: async () => ok(BOUND_FOLDER),
          addProject: async () => {
            rows = [CHANGED];
            return ok({ id: CHANGED.id, trust: "changed", commit: MOCK_CHANGE.commit, apply: null });
          },
          reviewProject: async () => ok(REVIEW),
        },
      },
    );
    const empty = (await screen.findByText(t("page.empty.projects"))).closest(".empty-state") as HTMLElement;
    await user.click(within(empty).getByRole("button", { name: t("projects.action.addFolder") }));
    const dialog = await screen.findByRole("dialog", { name: t("projects.folder.titleAdd") });
    await user.click(within(dialog).getByRole("button", { name: t("projects.folder.add") }));

    await waitFor(() => expect(screen.getByTestId("scope")).toHaveTextContent(CHANGED.id));
    await screen.findByRole("dialog", { name: t("projects.review.title", { name: "home-lab" }) });
  });

  it("moves focus into the folder dialog and back to Add folder (#11)", async () => {
    const { user } = renderPage({ commands: { pickProjectFolder: async () => ok(EMPTY_FOLDER) } });
    await expectModalKeyboard(user, {
      trigger: await screen.findByRole("button", { name: t("projects.action.addFolder") }),
      name: t("projects.folder.titleAdd"),
      initial: (dialog) => within(dialog).getByRole("radio", { name: new RegExp(t("projects.folder.private")) }),
    });
  });

  it("moves focus into the trust review and back to Review (#11)", async () => {
    const { user } = renderPage();
    const changed = await screen.findByRole("article", { name: "home-lab" });
    await expectModalKeyboard(user, {
      trigger: within(changed).getByRole("button", { name: t("projects.action.review") }),
      name: t("projects.review.title", { name: "home-lab" }),
      initial: (dialog) => dialog,
    });
  });

  it("moves focus to Cancel in the remove confirm and back to Remove (#11)", async () => {
    const { user } = renderPage();
    const card = await screen.findByRole("article", { name: "app" });
    await expectModalKeyboard(user, {
      trigger: within(card).getByRole("button", { name: t("projects.action.remove") }),
      name: t("projects.action.remove"),
      role: "alertdialog",
      description: t("projects.remove.confirm", { name: "app" }),
      initial: (dialog) => within(dialog).getByRole("button", { name: t("projects.cancel") }),
    });
  });

  it("opens Discover projects from the toolbar and from the empty state (#3)", async () => {
    const discovery = {
      candidates: [
        {
          id: "d-0a1b2c3d4e5f",
          name: "web-shop",
          path: "~/Code/web-shop",
          clients: ["claude-code"],
          manifest: null,
          error: null,
          readOnly: null,
        },
      ],
      warnings: [],
    };
    const { user, transport, unmount } = renderPage({ commands: { discoverProjects: async () => ok(discovery) } });
    await expectModalKeyboard(user, {
      trigger: await screen.findByRole("button", { name: t("projects.action.discover") }),
      name: t("discover.title"),
      description: t("discover.description"),
    });
    expect(transport.calls).toContain("discoverProjects");
    unmount();

    const empty = renderWithProviders(<ProjectsPage />, { commands: { discoverProjects: async () => ok(discovery) } });
    const state = (await screen.findByText(t("page.empty.projects"))).closest(".empty-state") as HTMLElement;
    await empty.user.click(within(state).getByRole("button", { name: t("projects.action.discover") }));
    const dialog = await screen.findByRole("dialog", { name: t("discover.title") });
    expect(await within(dialog).findByRole("checkbox", { name: /web-shop/ })).toBeInTheDocument();
    await empty.user.click(within(dialog).getByRole("checkbox", { name: /web-shop/ }));
    await empty.user.click(within(dialog).getByRole("button", { name: t("discover.add", { count: 1 }) }));
    // Add selected is gone with the list: focus moves to the result's heading, inside the dialog.
    await waitFor(() =>
      expect(within(dialog).getByRole("heading", { name: t("discover.result.title") })).toHaveFocus(),
    );
    await empty.user.click(within(dialog).getByRole("button", { name: t("adopt.dialog.close") }));
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  });
});
