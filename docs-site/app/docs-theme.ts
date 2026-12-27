export type ThemePreference = "light" | "dark" | "system";
export type ThemeSnapshot =
  | { status: "ready"; preference: ThemePreference; resolved: "light" | "dark" }
  | { status: "failed"; message: string };

export const themeChangeEvent = "gfx-ui-docs-theme-change";
const themeKey = "gfx-ui-docs-theme";

/** A missing preference means system; malformed values and browser failures have no theme. */
export function readThemeSnapshot(host: Pick<Window, "localStorage" | "matchMedia">): ThemeSnapshot {
  try {
    const value = host.localStorage.getItem(themeKey);
    if (value !== null && value !== "light" && value !== "dark" && value !== "system") {
      throw new Error(`Invalid stored theme preference: ${value}`);
    }
    const preference = value === null ? "system" : value;
    const resolved = preference === "system"
      ? (host.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light")
      : preference;
    return { status: "ready", preference, resolved };
  } catch (error) {
    return { status: "failed", message: error instanceof Error ? error.message : String(error) };
  }
}

/** Commit storage before notifying subscribers; failed writes keep the actual previous theme. */
export function saveThemePreference(host: Pick<Window, "localStorage" | "dispatchEvent">, preference: ThemePreference): void {
  host.localStorage.setItem(themeKey, preference);
  host.dispatchEvent(new Event(themeChangeEvent));
}

/** Subscribe/remount against the actual browser source, including observable subscription errors. */
export function subscribeThemeSnapshots(
  host: Pick<Window, "localStorage" | "matchMedia" | "addEventListener" | "removeEventListener">,
  update: (snapshot: ThemeSnapshot) => void,
): () => void {
  let media: MediaQueryList | undefined;
  const refresh = () => {
    let snapshot = readThemeSnapshot(host);
    if (snapshot.status === "ready" && media === undefined) {
      try {
        const candidate = host.matchMedia("(prefers-color-scheme: dark)");
        candidate.addEventListener("change", refresh);
        media = candidate;
      } catch (error) {
        snapshot = { status: "failed", message: error instanceof Error ? error.message : String(error) };
      }
    }
    update(snapshot);
  };
  host.addEventListener("storage", refresh);
  host.addEventListener(themeChangeEvent, refresh);
  refresh();
  return () => {
    media?.removeEventListener("change", refresh);
    host.removeEventListener("storage", refresh);
    host.removeEventListener(themeChangeEvent, refresh);
  };
}
