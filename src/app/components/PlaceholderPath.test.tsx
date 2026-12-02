import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PlaceholderPath } from "@/app/components/PlaceholderPath";
import { t } from "@/i18n/en";
import { expectNoExternalToken } from "@/test/noExternal";

describe("PlaceholderPath (#39)", () => {
  it("marks an external path with a folder icon, the name and 'Outside your home folder'", () => {
    const { container } = render(<PlaceholderPath path="%EXTERNAL%/autotask-email-ticket-latency" />);
    expect(container).toHaveTextContent("…\\autotask-email-ticket-latency");
    const icon = screen.getByRole("img", { name: "Outside your home folder" });
    // The app's tooltip, reachable by keyboard; no native title.
    expect(icon).toHaveAttribute("data-tooltip", t("path.external"));
    expect(icon).toHaveAttribute("tabindex", "0");
    expect(container.querySelector("[title]")).toBeNull();
    expectNoExternalToken(container);
  });

  it("adds no tab stop inside a button; the tooltip shows on the button's focus", () => {
    render(
      <button type="button">
        <PlaceholderPath path="%EXTERNAL%/mcp.json" focusable={false} />
      </button>,
    );
    const icon = screen.getByRole("img", { name: "Outside your home folder" });
    expect(icon).not.toHaveAttribute("tabindex");
    expect(icon).toHaveAttribute("data-tooltip", t("path.external"));
    expect(icon).toHaveAttribute("data-tooltip-on-parent-focus");
  });

  it("uses the unix separator for the unix spelling", () => {
    const { container } = render(<PlaceholderPath path="$EXTERNAL/Projects/mobile-app" />);
    expect(container).toHaveTextContent("…/Projects/mobile-app");
    expectNoExternalToken(container);
  });

  it("names a file of an external project under the project's name", () => {
    const { container } = render(<PlaceholderPath path="<P>/.mcp.json" root="%EXTERNAL%/home-lab" />);
    expect(container).toHaveTextContent("…\\home-lab\\.mcp.json");
    expect(screen.getByRole("img", { name: t("path.external") })).toBeInTheDocument();
  });

  it("shows the hint as text when there is no name", () => {
    const { container } = render(<PlaceholderPath path="%EXTERNAL%/" />);
    expect(container).toHaveTextContent(t("path.external"));
    expect(screen.queryByRole("img")).toBeNull();
    expectNoExternalToken(container);
  });

  it("renders other placeholders unchanged, without a marker", () => {
    for (const path of ["~/.claude/skills", "%APPDATA%/Claude/config.json", "$CODEX_HOME/config.toml"]) {
      const { container, unmount } = render(<PlaceholderPath path={path} />);
      expect(container.textContent).toBe(path);
      expect(container.querySelector(".placeholder-path")).toBeNull();
      unmount();
    }
    const { container } = render(<PlaceholderPath path="<P>/.claude/skills" />);
    expect(container.textContent).toBe(t("path.inProject", { path: ".claude/skills" }));
  });
});
