import { describe, expect, it } from "vitest";
import { externalPath, formatPlaceholderPath, formatPlaceholderPathsIn } from "@/app/components/placeholderPathText";
import { displayPath, projectRelativePath } from "@/app/routes/projects/labels";
import { t } from "@/i18n/en";

describe("formatPlaceholderPath (#39)", () => {
  it("shows a Windows external path as its name after an ellipsis and a backslash", () => {
    expect(formatPlaceholderPath("%EXTERNAL%/autotask-email-ticket-latency")).toBe("…\\autotask-email-ticket-latency");
    expect(formatPlaceholderPath("%EXTERNAL%/home-lab/.mcp.json")).toBe("…\\home-lab\\.mcp.json");
  });

  it("shows a unix external path with forward slashes", () => {
    expect(formatPlaceholderPath("$EXTERNAL/autotask-email-ticket-latency")).toBe("…/autotask-email-ticket-latency");
    expect(formatPlaceholderPath("$EXTERNAL/home-lab/.mcp.json")).toBe("…/home-lab/.mcp.json");
  });

  it("says 'Outside your home folder' when the backend had no name", () => {
    expect(formatPlaceholderPath("%EXTERNAL%/")).toBe(t("path.external"));
    expect(formatPlaceholderPath("$EXTERNAL/")).toBe(t("path.external"));
    expect(formatPlaceholderPath("%EXTERNAL%")).toBe("Outside your home folder");
    expect(externalPath("$EXTERNAL/")).toEqual({ name: "", separator: "/" });
  });

  it("leaves the other placeholders as they are", () => {
    for (const path of [
      "~/.claude/skills",
      "<P>/.mcp.json",
      "%APPDATA%/Claude/claude_desktop_config.json",
      "%LOCALAPPDATA%/Surjection",
      "$CODEX_HOME/config.toml",
      "%CODEX_HOME%/config.toml",
      "$XDG_CONFIG_HOME/opencode/opencode.json",
      "C:/tools/skills",
    ]) {
      expect(formatPlaceholderPath(path)).toBe(path);
      expect(externalPath(path)).toBeNull();
    }
  });

  it("does not take a longer variable name for the external root", () => {
    expect(formatPlaceholderPath("$EXTERNAL_HOME/x")).toBe("$EXTERNAL_HOME/x");
    expect(formatPlaceholderPath("%EXTERNALS%/x")).toBe("%EXTERNALS%/x");
  });
});

describe("displayPath with an external project folder", () => {
  it("joins a project file to an external root without the token", () => {
    expect(displayPath("<P>/.mcp.json", "%EXTERNAL%/home-lab")).toBe("…\\home-lab\\.mcp.json");
    expect(displayPath("<P>/.mcp.json", "$EXTERNAL/home-lab")).toBe("…/home-lab/.mcp.json");
    expect(displayPath("%EXTERNAL%/home-lab")).toBe("…\\home-lab");
    // The raw join stays available for the component, which marks it.
    expect(projectRelativePath("<P>/.mcp.json", "%EXTERNAL%/home-lab")).toBe("%EXTERNAL%/home-lab/.mcp.json");
  });
});

describe("formatPlaceholderPathsIn (#39)", () => {
  it("formats every external path inside free text and leaves the rest", () => {
    expect(formatPlaceholderPathsIn("npm install --prefix %EXTERNAL%/Surjection/servers/weather")).toBe(
      "npm install --prefix …\\Surjection\\servers\\weather",
    );
    expect(formatPlaceholderPathsIn("cp $EXTERNAL/a/b ~/c; run $EXTERNAL/d")).toBe("cp …/a/b ~/c; run …/d");
    expect(formatPlaceholderPathsIn("(%EXTERNAL%/x), %APPDATA%/y")).toBe("(…\\x), %APPDATA%/y");
  });

  it("leaves look-alike variables alone", () => {
    expect(formatPlaceholderPathsIn("$EXTERNAL_HOME/x and %EXTERNALS%/y")).toBe("$EXTERNAL_HOME/x and %EXTERNALS%/y");
  });
});
