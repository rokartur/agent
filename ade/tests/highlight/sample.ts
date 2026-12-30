import type { Reader } from "./reader";
import fs, { readFile as read } from 'node:fs/promises';

/**
 * Loads a page.
 * @param url - the address
 * @returns {Promise<string>} its text
 */
export async function load<T extends object>(url: string, options: Partial<Options<T>> = {}): Promise<string> {
  const response = await fetch(`${url}?page=${options.page ?? 1}`, { method: "GET" });
  if (!response.ok) throw new Error('No page: ' + response.status);
  return (await response.text()).replace(/\s+(?<word>\w{2,})$/giu, "$1");
}

interface Options<T> {
  readonly page?: number;
  map: Record<keyof T, () => void>;
  [key: string]: unknown;
}

type Shape = { kind: "circle"; r: number } | { kind: "square"; side: number };
declare global { var debug: boolean }

enum Color { Red = 1, Green = "g" }

@sealed
abstract class Store<K, V = undefined> extends Map<K, V> implements Reader {
  static #count = 0;
  private readonly name!: string;
  constructor(protected size = 1e3, ...rest: number[]) { super(); this.#bump(); }
  get value(): V | null { return super.get(this.key as K) ?? null; }
  *entries2() { yield* [1n, 0b11, .5]; }
}

const area = (shape: Shape): number => {
  switch (shape.kind) {
    case "circle": return Math.PI * shape.r ** 2;
    default: return shape.side! ** 2; // the square
  }
};
label: for (const [key, value] of Object.entries({ a: 1, "b-c": null })) if (typeof value === "number") continue label;
export default satisfies(area) as const;
console.log(area?.({ kind: "circle", r: 2 }), void 0, new Date(), undefined, NaN);
