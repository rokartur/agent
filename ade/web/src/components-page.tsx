import { buttonClass } from "@rokartur/ui/button";
import { SearchField } from "@rokartur/ui/search-field";
import { Link, useLoaderData, useSearch } from "@tanstack/react-router";
import {
  Component,
  startTransition,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
} from "react";
import { brands } from "./brands";
import { Brand, Icon } from "./icon";
import { iconSet, icons } from "virtual:icons";
import type { IconName } from "../icons";
import { showTheme } from "./theme";

/** Every demo, loaded with the gallery's styles before the page renders: with a Suspense boundary per demo, React 19.3
 * left the first three on their fallback for good. NAV-20: only a build with ADE_GALLERY=1, or the dev server, has
 * them; a production build drops this branch, the demos and their 2.5 MB of CSS. The imports are dynamic, so
 * `rokartur-ui sources` does not add `sources/demos.css` to the app's CSS entry. */
export const loadDemos = __ADE_GALLERY__
  ? async () => {
      const [{ demos }] = await Promise.all([import("@rokartur/ui/demos"), import("./components-page.css")]);
      return Promise.all(
        demos.map(async ({ folder, id, load }) => ({
          folder,
          id,
          Demo: (await load()).Route.options.component as ComponentType,
        })),
      );
    }
  : async (): Promise<{ folder: string; id: string; Demo: ComponentType }[]> => {
      throw new Error("This build leaves out the @rokartur/ui gallery: build the app with ADE_GALLERY=1 to test it.");
    };

/** Every @rokartur/ui item through its gallery demo, ADE's icons and brand marks, all in one theme. A demo runs only
 * while on screen: with all demos mounted, a theme switch kept the main thread busy for over 30 s. */
export function ComponentsPage() {
  const { theme } = useSearch({ from: "/components" });
  const loaded = useLoaderData({ from: "/components" });
  useLayoutEffect(() => {
    showTheme(theme);
    return () => showTheme("system");
  }, [theme]);
  const other = theme === "light" ? "dark" : "light";
  const [filter, setFilter] = useState("");
  const matches = (name: string) => name.toLowerCase().includes(filter);
  const demos = loaded.filter(({ folder, id }) => matches(`${folder}/${id}`));
  const glyphs = Object.keys(icons).filter(matches);
  const marks = Object.keys(brands).filter(matches);

  return (
    <main className="components-page">
      <header className="components-bar" data-tauri-drag-region>
        <h1 className="text-base font-semibold tabular-nums" aria-live="polite">
          {demos.length} {demos.length === 1 ? "component" : "components"}
        </h1>
        <GallerySearch onFilter={setFilter} />
        <Link
          to="/components"
          search={{ theme: other }}
          resetScroll={false}
          className={`${buttonClass({ variant: "secondary" })} press`}
        >
          <Icon name={other === "light" ? "sun" : "moon"} />
          <span className="max-[400px]:sr-only">Show in {other}</span>
        </Link>
      </header>
      <div className="components-list">
        {(glyphs.length > 0 || marks.length > 0) && (
          <section aria-label={`${iconSet} icons`} className="components-surface divide-y divide-border">
            {glyphs.length > 0 && (
              <div className="p-4">
                <h2 className="mb-2 text-sm font-medium">
                  {iconSet === "iconly" ? "Iconly" : "Lucide"} icons
                  <span className="ml-2 text-xs text-muted tabular-nums">{glyphs.length}</span>
                </h2>
                <div className="components-glyphs">
                  {glyphs.map((name) => (
                    <span key={name} title={name} role="img" aria-label={name} data-icon={name}>
                      <Icon name={name as IconName} />
                    </span>
                  ))}
                </div>
              </div>
            )}
            {marks.length > 0 && (
              <div className="p-4">
                <h2 className="mb-2 text-sm font-medium">
                  Brand marks
                  <span className="ml-2 text-xs text-muted tabular-nums">{marks.length}</span>
                </h2>
                <div className="components-glyphs">
                  {marks.map((name) => (
                    <span key={name} title={name} role="img" aria-label={name} data-brand={name}>
                      <Brand name={name} className="size-5" />
                    </span>
                  ))}
                </div>
              </div>
            )}
          </section>
        )}
        {demos.map(({ folder, id, Demo }) => (
          <section key={id} aria-label={id} data-demo={id} className="components-surface [contain:layout_paint]">
            <h2 className="border-b border-border px-4 py-2.5 text-sm font-medium select-text">
              <span className="text-secondary">{folder}</span>
              <span className="mx-2 text-muted">/</span>
              {id}
            </h2>
            <OnScreen>
              <Failed id={id}>
                <Demo />
              </Failed>
            </OnScreen>
          </section>
        ))}
        {!demos.length && !glyphs.length && !marks.length && (
          <p role="status" className="py-12 text-center text-sm text-secondary">
            No components, icons or brands match your search.
          </p>
        )}
      </div>
    </main>
  );
}

/** Keep the keystroke local while React updates the list of several hundred demos. */
function GallerySearch({ onFilter }: { onFilter: (filter: string) => void }) {
  const [query, setQuery] = useState("");
  return (
    <SearchField
      label="Search components, icons and brands"
      hideLabel
      placeholder="Search components, icons, brands"
      value={query}
      onValueChange={(value) => {
        setQuery(value);
        window.scrollTo(0, 0);
        startTransition(() => onFilter(value.trim().toLowerCase().replace(/\s+/g, "-")));
      }}
    />
  );
}

/** Mounts `children` near the viewport; off screen it keeps their last height, so the page does not jump. */
function OnScreen({ children }: { children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(false);
  const [height, setHeight] = useState(0);
  useEffect(() => {
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) setHeight(entry.boundingClientRect.height);
        setShown(entry.isIntersecting);
      },
      { rootMargin: "200px" },
    );
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  return (
    <div
      ref={ref}
      className="min-w-0 overflow-x-auto p-3 sm:p-4"
      data-on-screen={shown || undefined}
      style={{ minHeight: shown ? undefined : height || 96 }}
    >
      {shown && children}
    </div>
  );
}

// React catches render errors only in a class component.
class Failed extends Component<{ id: string; children: ReactNode }, { error?: Error }> {
  state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <p data-demo-error className="text-sm text-danger">
        {this.props.id}: {this.state.error.message}
      </p>
    );
  }
}
