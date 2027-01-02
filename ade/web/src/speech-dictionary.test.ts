import { expect, it } from "vitest";
import { addTerms, type Term } from "./speech-dictionary";

const words: Term[] = [{ term: "Kubernetes", aliases: ["cooper netties"] }];

it("adds the new words of a list, once each", () => {
  expect(addTerms(words, " Tauri ,tauri\nkubernetes, Cooper  Netties, Vite").map((word) => word.term)).toEqual([
    "Kubernetes",
    "Tauri",
    "Vite",
  ]);
});

it("returns the same list when nothing is new", () => {
  expect(addTerms(words, "kubernetes, ,")).toBe(words);
});
