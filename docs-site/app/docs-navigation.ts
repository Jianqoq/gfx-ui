import { componentUrl, findComponent, type ComponentDoc } from "./docs-content.ts";

type NavigationHost = Pick<Window, "location" | "history" | "scrollTo">;

/** Commit the validated docs route before publishing the selected component. */
export function navigateComponent(slug: string, host: NavigationHost, select: (component: ComponentDoc) => void): void {
  const component = findComponent(slug);
  host.history.pushState(null, "", componentUrl(new URL(host.location.href), slug));
  select(component);
  host.scrollTo({ top: 0, behavior: "smooth" });
}
