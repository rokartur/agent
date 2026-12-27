// One component of the web interface alone on the page, `?piece=button`: the picture its gpui port is held against.
import type { ComponentType } from "react";
import { createRoot } from "react-dom/client";
import "./pieces.css";
import { installAppearance } from "../src/appearance";

installAppearance();
const pieces = import.meta.glob<{ default: ComponentType }>("./pieces/*.tsx");
const name = new URLSearchParams(location.search).get("piece")!;
const { default: Piece } = await pieces[`./pieces/${name}.tsx`]!();
createRoot(document.getElementById("root")!).render(<Piece />);
await document.fonts.ready;
document.documentElement.dataset.ready = "true";
