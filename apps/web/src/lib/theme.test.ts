import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

const css = readFileSync(path.join(import.meta.dirname, "../app/globals.css"), "utf8");
const tokensFile = path.join(import.meta.dirname, "../../../../design/theme.tokens.json");

describe("theme", () => {
  it("is light only", () => {
    expect(css).toContain("color-scheme: light");
    expect(css).not.toMatch(/prefers-color-scheme\s*:|data-neshel-theme="(dark|system)"/);
  });

  it("imports Neshel styles in the documented order", () => {
    expect([...css.matchAll(/@import "([^"]+)"/g)].map((m) => m[1])).toEqual([
      "@neshel-ui/config/tokens.css",
      "@neshel-ui/layout/styles.css",
      "@neshel-ui/typography/styles.css",
      "@neshel-ui/components/styles.css",
    ]);
  });

  // The design folder is not part of the web image build context.
  it.skipIf(!existsSync(tokensFile))("maps design colors", () => {
    const { colors } = JSON.parse(readFileSync(tokensFile, "utf8")) as { colors: Record<string, string> };
    const variables: Record<string, string> = {
      canvas: "--neshel-background", surface: "--neshel-surface", surfaceRose: "--app-surface-rose", surfaceBlue: "--app-surface-blue",
      primary: "--neshel-primary", text: "--neshel-foreground", textSecondary: "--app-text-secondary", textMuted: "--neshel-muted-foreground",
      border: "--neshel-border", controlBorder: "--neshel-input", focus: "--neshel-focus", dangerInk: "--neshel-destructive",
      successInk: "--neshel-success", warningInk: "--app-warning-ink", dangerSurface: "--app-danger-surface",
    };
    for (const [role, variable] of Object.entries(variables)) {
      expect(css).toContain(`${variable}: ${colors[role]!.toLowerCase()};`);
    }
  });
});
