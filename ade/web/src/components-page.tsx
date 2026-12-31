import { Link, useLoaderData, useSearch } from "@tanstack/react-router";
import { Component, useEffect, useLayoutEffect, useRef, useState, type ComponentType, type ReactNode } from "react";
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
 * while on screen: with all 412 mounted, a theme switch kept the main thread busy for over 30 s. */
export function ComponentsPage() {
  const { theme } = useSearch({ from: "/components" });
  const loaded = useLoaderData({ from: "/components" });
  useLayoutEffect(() => {
    showTheme(theme);
    return () => showTheme("system");
  }, [theme]);
  const other = theme === "light" ? "dark" : "light";
  return (
    <main className="flex flex-col gap-6 p-6">
      <header className="flex items-center gap-4">
        <h1 className="text-lg font-medium">{loaded.length} components</h1>
        <Link to="/components" search={{ theme: other }} className="text-sm text-secondary underline">
          Show in {other}
        </Link>
      </header>
      <section aria-label={`${iconSet} icons`} className="flex flex-wrap gap-3">
        {Object.keys(icons).map((name) => (
          <span key={name} title={name} data-icon={name}>
            <Icon name={name as IconName} />
          </span>
        ))}
        {Object.keys(brands).map((name) => (
          <span key={name} title={name} data-brand={name}>
            <Brand name={name} />
          </span>
        ))}
      </section>
      {loaded.map(({ folder, id, Demo }) => (
        <section
          key={id}
          aria-label={id}
          data-demo={id}
          className="flex flex-col gap-2 rounded-panel border border-border p-4 [contain:layout_paint]"
        >
          <h2 className="text-sm text-muted">
            {folder}/{id}
          </h2>
          <OnScreen>
            <Failed id={id}>
              <Demo />
            </Failed>
          </OnScreen>
        </section>
      ))}
    </main>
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
    <div ref={ref} data-on-screen={shown || undefined} style={{ minHeight: shown ? undefined : height || 96 }}>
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
