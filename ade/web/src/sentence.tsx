import type { ReactNode } from "react";

/** A translated `text` with `children` where its {value} stands: a language puts it where its grammar needs. */
export function Sentence({ text, children }: { text: string; children: ReactNode }) {
  const [before, after] = text.split("{value}");
  return (
    <>
      {before}
      {children}
      {after}
    </>
  );
}
