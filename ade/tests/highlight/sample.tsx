"use client";
import { useState, type ReactNode } from "react";

type Props = { title: string; children?: ReactNode; onClose?(): void };

export function Card<T,>({ title, children, onClose, ...rest }: Props) {
  const [open, setOpen] = useState<boolean>(false);
  // Closes on the second click.
  const toggle = () => setOpen((value) => !value);
  return (
    <section className={`card ${open ? "open" : ""}`} data-open={open} {...rest}>
      <h2 onClick={toggle} aria-label="Title &amp; more">{title.toUpperCase()}</h2>
      {/* the body */}
      {open && <Body.Frame size={12} style={{ color: "#fff", margin: 0 }}>{children}</Body.Frame>}
      <>
        plain text &copy; {[1, 2].map((n) => <li key={n}>{n}</li>)}
      </>
      <input type="text" disabled />
    </section>
  );
}
