"use client";

import {
  ArrowSquareOutIcon,
  BookmarkSimpleIcon,
  BrowsersIcon,
  CaretDownIcon,
  CheckIcon,
  CheckSquareIcon,
  ClipboardIcon,
  CodeIcon,
  CommandIcon,
  CursorClickIcon,
  DesktopIcon,
  GithubLogoIcon,
  ListBulletsIcon,
  MagnifyingGlassIcon,
  MoonIcon,
  ScrollIcon,
  SunIcon,
  TableIcon,
  TextboxIcon,
  XIcon,
  type Icon,
} from "@phosphor-icons/react";
import { Highlight, themes } from "prism-react-renderer";
import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactElement } from "react";
import {
  apiAnchorId,
  componentFromUrl,
  components,
  findComponent,
  groups,
  type ComponentDoc,
  type ComponentGroup,
  type PreviewKind,
} from "./docs-content";
import { navigateComponent } from "./docs-navigation";
import { readThemeSnapshot, saveThemePreference, subscribeThemeSnapshots, themeChangeEvent, type ThemePreference, type ThemeSnapshot } from "./docs-theme";

type DetailTab = "example" | "api" | "accessibility";

const groupIcons: Record<ComponentGroup, Icon> = {
  Actions: CursorClickIcon,
  Forms: TextboxIcon,
  Selection: CheckSquareIcon,
  Overlays: BrowsersIcon,
  "Data display": TableIcon,
  Scrolling: ScrollIcon,
  Window: DesktopIcon,
};

const serverTheme: ThemeSnapshot = { status: "ready", preference: "system", resolved: "light" };
let currentTheme: ThemeSnapshot | undefined;

function themeSnapshot() {
  // useSyncExternalStore requires referentially stable snapshots until a browser event changes
  // the source. This caches a persisted read, never an uncommitted in-memory preference.
  return currentTheme ??= readThemeSnapshot(window);
}

function subscribeTheme(onChange: () => void) {
  return subscribeThemeSnapshots(window, snapshot => { currentTheme = snapshot; onChange(); });
}

function useTheme() {
  const snapshot = useSyncExternalStore(subscribeTheme, themeSnapshot, () => serverTheme);
  const [saveError, setSaveError] = useState<string | null>(null);
  useEffect(() => {
    if (snapshot.status === "ready") {
      document.documentElement.dataset.theme = snapshot.resolved;
      document.documentElement.style.colorScheme = snapshot.resolved;
    }
  }, [snapshot]);
  const setPreference = (value: ThemePreference) => {
    try {
      saveThemePreference(window, value);
      setSaveError(null);
    } catch (error) {
      setSaveError(error instanceof Error ? error.message : String(error));
    }
  };
  return { snapshot, saveError, setPreference };
}

function Brand({ onHome }: { onHome: () => void }) {
  return (
    <button className="brand" onClick={onHome} aria-label="Open Button documentation">
      <CodeIcon size={22} weight="bold" aria-hidden="true" />
      <strong>gfx_ui</strong>
    </button>
  );
}

function ThemeSwitcher({ value, onChange }: { value: ThemePreference; onChange: (value: ThemePreference) => void }) {
  const options = [
    { value: "light" as const, label: "Light theme", icon: SunIcon },
    { value: "dark" as const, label: "Dark theme", icon: MoonIcon },
    { value: "system" as const, label: "System theme", icon: DesktopIcon },
  ];
  return (
    <div className="theme-switcher" role="group" aria-label="Color theme">
      {options.map((option) => {
        const Icon = option.icon;
        return (
          <button
            className={value === option.value ? "active" : ""}
            key={option.value}
            onClick={() => onChange(option.value)}
            aria-label={option.label}
            aria-pressed={value === option.value}
            title={option.label}
          >
            <Icon size={16} weight={value === option.value ? "fill" : "regular"} />
          </button>
        );
      })}
    </div>
  );
}

function SearchDialog({ onClose, onSelect }: { onClose: () => void; onSelect: (slug: string) => void }) {
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => inputRef.current?.focus(), []);
  const matches = useMemo(() => {
    const value = query.trim().toLowerCase();
    return components
      .filter((item) => !value || `${item.label} ${item.group} ${item.description} ${item.module}`.toLowerCase().includes(value))
      .slice(0, 9);
  }, [query]);

  return (
    <div className="search-backdrop" onMouseDown={onClose}>
      <section className="search-dialog" role="dialog" aria-modal="true" aria-label="Search components" onMouseDown={(event) => event.stopPropagation()}>
        <div className="search-field">
          <MagnifyingGlassIcon size={19} />
          <input ref={inputRef} value={query} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => { if (event.key === "Enter" && matches[0]) { onSelect(matches[0].slug); onClose(); } }} placeholder="Search components…" />
          <button onClick={onClose} aria-label="Close search"><XIcon size={16} /></button>
        </div>
        <div className="search-results">
          {matches.map((item) => {
            const Icon = groupIcons[item.group];
            return (
              <button key={item.slug} onClick={() => { onSelect(item.slug); onClose(); }}>
                <span className="result-icon"><Icon size={18} /></span>
                <span><strong>{item.label}</strong><small>{item.description}</small></span>
                <small>{item.group}</small>
              </button>
            );
          })}
          {!matches.length && <p className="empty-result">No component matches “{query}”.</p>}
        </div>
        <footer><span><kbd>↵</kbd> open</span><span><kbd>Esc</kbd> close</span></footer>
      </section>
    </div>
  );
}

function PreviewControl({ kind, state, label }: { kind: PreviewKind; state: string; label: string }) : ReactElement {
  const disabled = state === "Disabled";
  switch (kind) {
    case "button": return <button className="demo-button" disabled={disabled}>{label}</button>;
    case "badge": return <span className="demo-badge">Stable</span>;
    case "checkbox": return <label className="demo-check"><input type="checkbox" defaultChecked={state !== "Default"} disabled={disabled} /> <span>Notifications</span></label>;
    case "toggle": return <label className="demo-toggle"><input type="checkbox" defaultChecked={state !== "Default"} disabled={disabled} /><span /><b>{state === "Default" ? "Off" : "On"}</b></label>;
    case "radio": return <label className="demo-check"><input name={`demo-${state}`} type="radio" defaultChecked={state !== "Default"} disabled={disabled} /> <span>Option</span></label>;
    case "input": return <input className="demo-input" aria-label={`${state} input`} placeholder="Type a value" disabled={disabled} />;
    case "select": return <button className="demo-select" disabled={disabled}>Select item <CaretDownIcon size={15} /></button>;
    case "tabs": return <div className="demo-tabs"><button className="active">Overview</button><button>Details</button></div>;
    case "progress": return <progress className="demo-progress" value={state === "Default" ? 42 : 68} max="100" />;
    case "slider": return <input className="demo-slider" aria-label={`${state} slider`} type="range" defaultValue={state === "Default" ? 36 : 68} disabled={disabled} />;
    case "list": return <div className="demo-list"><button className="active">First item</button><button>Second item</button></div>;
    case "data": return <div className="demo-data"><span>Name</span><b>Value</b><span>Render</span><b>144 fps</b></div>;
    case "scroll": return <div className="demo-scroll"><ListBulletsIcon size={20} /><span>Virtual row 2,500</span><i /></div>;
    case "window": return <div className="demo-window"><span>gfx_ui window</span><div><i /><i /><i /></div></div>;
    case "color": return <div className="demo-color"><input type="color" defaultValue="#1463ff" aria-label="Color" /><code>#1463ff</code></div>;
    case "modal": return <button className="demo-button">Open {state}</button>;
  }
}

function LivePreview({ doc, theme, onThemeChange }: { doc: ComponentDoc; theme: ThemePreference; onThemeChange: (value: ThemePreference) => void }) {
  const states = doc.preview === "button" || doc.preview === "checkbox" || doc.preview === "toggle" || doc.preview === "radio" || doc.preview === "input" || doc.preview === "select" || doc.preview === "slider"
    ? ["Default", "Hover", "Pressed", "Disabled"]
    : ["Default", "Interactive"];
  return (
    <section className="preview-section" id="live-preview">
      <div className="section-heading"><h2>Live preview</h2><span>Interactive</span></div>
      <div className={`preview-stage preview-${doc.preview}`}>
        <div className="preview-toolbar"><ThemeSwitcher value={theme} onChange={onThemeChange} /></div>
        {states.map((state) => <div className={`preview-cell state-${state.toLowerCase()}`} key={state}><span>{state}</span><PreviewControl kind={doc.preview} state={state} label={doc.label} /></div>)}
      </div>
    </section>
  );
}

function CodeExample({ code, dark }: { code: string; dark: boolean }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(code);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1300);
  };
  return (
    <div className="example-panel" id="example">
      <div className="panel-heading"><h2>Example</h2><button onClick={copy}><ClipboardIcon size={16} />{copied ? "Copied" : "Copy"}</button></div>
      <Highlight theme={dark ? themes.vsDark : themes.github} code={code.trim()} language="rust">
        {({ className, tokens, getLineProps, getTokenProps }) => (
          <pre className={className}>
            {tokens.map((line, index) => <div {...getLineProps({ line })} key={index}><span className="line-number">{index + 1}</span>{line.map((token, tokenIndex) => <span {...getTokenProps({ token })} key={tokenIndex} />)}</div>)}
          </pre>
        )}
      </Highlight>
    </div>
  );
}

function ApiTable({ doc }: { doc: ComponentDoc }) {
  return (
    <section className="api-panel" id="api">
      <h2>API</h2>
      <div className="api-table" role="table" aria-label={`${doc.label} API`}>
        <div className="api-row api-header" role="row"><span>Item</span><span>Description</span><span>Type</span><span>Default</span></div>
        {doc.apis.map((item) => <div className="api-row" role="row" id={apiAnchorId(item.name)} key={item.name}><a href={`#${apiAnchorId(item.name)}`}>{item.name}</a><span>{item.description}</span><code>{item.type}</code><code>{item.defaultValue}</code></div>)}
      </div>
    </section>
  );
}

function Accessibility({ doc }: { doc: ComponentDoc }) {
  return (
    <section className="accessibility-panel" id="accessibility">
      <h2>Accessibility</h2>
      <ul>{doc.accessibility.map((item) => <li key={item}><CheckIcon size={16} weight="bold" /><span>{item}</span></li>)}</ul>
    </section>
  );
}

function Sidebar({ active, open, onSelect, theme, onThemeChange }: { active: string; open: boolean; onSelect: (slug: string) => void; theme: ThemePreference; onThemeChange: (value: ThemePreference) => void }) {
  return (
    <aside className={`sidebar ${open ? "open" : ""}`}>
      <div className="sidebar-title">Components</div>
      <nav aria-label="Components">
        {groups.map((group) => {
          const Icon = groupIcons[group];
          const items = components.filter((item) => item.group === group);
          if (!items.length) return null;
          return <section className="nav-group" key={group}><h2><Icon size={13} />{group}</h2>{items.map((item) => <button className={item.slug === active ? "active" : ""} key={item.slug} onClick={() => onSelect(item.slug)}>{item.label}</button>)}</section>;
        })}
      </nav>
      <div className="sidebar-theme"><span>Theme</span><ThemeSwitcher value={theme} onChange={onThemeChange} /></div>
    </aside>
  );
}

export default function DocsApp() {
  const [active, setActive] = useState(() => findComponent("button"));
  const [detailTab, setDetailTab] = useState<DetailTab>("example");
  const [searchOpen, setSearchOpen] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [bookmarked, setBookmarked] = useState(false);
  const { snapshot, saveError, setPreference } = useTheme();

  useEffect(() => {
    const sync = () => {
      setActive(componentFromUrl(new URL(window.location.href)));
    };
    sync();
    window.addEventListener("popstate", sync);
    window.addEventListener("hashchange", sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("hashchange", sync);
    };
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const typing = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement;
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") { event.preventDefault(); setSearchOpen(true); }
      else if (event.key === "/" && !typing) { event.preventDefault(); setSearchOpen(true); }
      else if (event.key === "Escape") { setSearchOpen(false); setMenuOpen(false); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const select = (slug: string) => {
    navigateComponent(slug, window, component => {
      setActive(component);
      setDetailTab("example");
      setMenuOpen(false);
    });
  };

  if (snapshot.status === "failed") {
    return <main className="theme-error" role="alert">
      <h1>Unable to read theme preference</h1>
      <p>{snapshot.message}</p>
      <button onClick={() => window.dispatchEvent(new Event(themeChangeEvent))}>Retry</button>
    </main>;
  }
  const { preference, resolved } = snapshot;

  return (
    <div className="site-shell">
      <header className="topbar">
        <Brand onHome={() => select("button")} />
        <button className="version-select">0.1.0 <CaretDownIcon size={13} /></button>
        <button className="search-trigger" onClick={() => setSearchOpen(true)}><MagnifyingGlassIcon size={18} /><span>Search the docs…</span><kbd><CommandIcon size={12} />K</kbd></button>
        <div className="top-actions">
          <a href="https://github.com/Jianqoq/renderer" target="_blank" rel="noreferrer"><GithubLogoIcon size={19} weight="fill" />GitHub<ArrowSquareOutIcon size={13} /></a>
        </div>
        <button className="menu-trigger" onClick={() => setMenuOpen((value) => !value)} aria-label="Toggle component navigation" aria-expanded={menuOpen}><ListBulletsIcon size={20} /></button>
      </header>

      <div className="docs-layout">
        <Sidebar active={active.slug} open={menuOpen} onSelect={select} theme={preference} onThemeChange={setPreference} />
        {menuOpen && <button className="sidebar-scrim" onClick={() => setMenuOpen(false)} aria-label="Close navigation" />}

        <main className="doc-main" key={active.slug}>
          {saveError !== null && <p role="alert">Unable to save theme preference: {saveError}</p>}
          <header className="page-heading" id="overview">
            <div><h1>{active.label}</h1><p>{active.description}</p></div>
            <button className="bookmark-button" aria-label={`Bookmark ${active.label}`} aria-pressed={bookmarked} title="Bookmark component" onClick={() => setBookmarked((value) => !value)}><BookmarkSimpleIcon size={18} weight={bookmarked ? "fill" : "regular"} /></button>
          </header>

          <LivePreview doc={active} theme={preference} onThemeChange={setPreference} />

          <div className="detail-tabs" role="tablist" aria-label="Component details">
            {(["example", "api", "accessibility"] as DetailTab[]).map((tab) => <button role="tab" aria-selected={detailTab === tab} className={detailTab === tab ? "active" : ""} key={tab} onClick={() => setDetailTab(tab)}>{tab === "api" ? "API" : tab[0].toUpperCase() + tab.slice(1)}</button>)}
          </div>
          {detailTab === "example" && <CodeExample code={active.code} dark={resolved === "dark"} />}
          {detailTab === "api" && <ApiTable doc={active} />}
          {detailTab === "accessibility" && <Accessibility doc={active} />}

          <div className="all-details">
            {detailTab !== "api" && <ApiTable doc={active} />}
            {detailTab !== "accessibility" && <Accessibility doc={active} />}
          </div>
          <footer className="doc-footer"><a href="/licenses.txt">Licenses</a></footer>
        </main>

        <aside className="toc" aria-label="On this page">
          <h2>On this page</h2>
          <a className="active" href="#overview">Overview</a>
          <a href="#live-preview">Live preview</a>
          <a href="#example">Example</a>
          <a href="#api">API</a>
          {active.apis.map((item) => <a className="nested" href={`#${apiAnchorId(item.name)}`} key={item.name}>{item.name}</a>)}
          <a href="#accessibility">Accessibility</a>
          <div className="toc-separator" />
          <h2>Related</h2>
          {active.related.map((slug) => { const item = findComponent(slug); return <button key={slug} onClick={() => select(slug)}>{item.label}</button>; })}
        </aside>
      </div>
      {searchOpen && <SearchDialog onClose={() => setSearchOpen(false)} onSelect={select} />}
    </div>
  );
}
