// What T3 Code's slides use of `gt-react`, over ADE's own catalogs. A sentence with elements in it is one message:
// "You ran <1>{2}</1> agents." numbers the elements in the order they open, and `{2|one:day|other:days}` picks a form.
import { Children, cloneElement, isValidElement, useMemo, type ReactElement, type ReactNode } from "react";
import { useLocale as useLocaleState, type LocaleState } from "../internationalization";

type Forms<T> = Readonly<Record<string, T>>;
type Piece = string | { place: string; forms?: Forms<Piece[]> } | { element: string; inside: Piece[] };
/** What stands at each place of a message. A form knows only the places of its own branch. */
type Places = Map<string, ReactNode | Choice>;
type Choice = { count: number; forms: Forms<Places> };
type Values = Readonly<Record<string, string | number>>;
type Part = { readonly text: string; readonly places: Places };
type Plurals = { readonly name: string; readonly count: number; readonly forms: Forms<Part> };

const isChoice = (value: unknown): value is Choice =>
  typeof value === "object" && value !== null && "forms" in value && "count" in value;

/** Reads a message of the catalog. It is the app's own text, so a broken one fails here and not on screen. */
export function readMessage(text: string): Piece[] {
  let at = 0;
  const take = (pattern: RegExp) => {
    const found = pattern.exec(text.slice(at));
    if (found) at += found[0].length;
    return found;
  };
  const read = (inForm: boolean): Piece[] => {
    const pieces: Piece[] = [];
    while (at < text.length && !text.startsWith("</", at) && !(inForm && /[|}]/.test(text[at]!))) {
      const opened = take(/^<(\d+)>/);
      if (opened) {
        pieces.push({ element: opened[1]!, inside: read(inForm) });
        if (!take(/^<\/\d+>/)) throw new Error(`<${opened[1]}> is open at the end of "${text}".`);
        continue;
      }
      const place = take(/^\{(\w+)/);
      if (!place) {
        pieces.push(take(/^[^][^<{|}]*/)![0]);
        continue;
      }
      const forms: Record<string, Piece[]> = {};
      while (take(/^\|/)) {
        const form = take(/^(\w+):/);
        if (!form) throw new Error(`A form without a name in "${text}".`);
        forms[form[1]!] = read(true);
      }
      if (!take(/^\}/)) throw new Error(`{${place[1]}} is open at the end of "${text}".`);
      pieces.push({ place: place[1]!, ...(Object.keys(forms).length ? { forms } : {}) });
    }
    return pieces;
  };
  return read(false);
}

function fill(pieces: readonly Piece[], places: Places, locale: string): ReactNode[] {
  return pieces.flatMap((piece): ReactNode[] => {
    if (typeof piece === "string") return [piece];
    if ("element" in piece) {
      const element = places.get(piece.element) as ReactElement;
      return [cloneElement(element, { key: piece.element }, ...fill(piece.inside, places, locale))];
    }
    const value = places.get(piece.place);
    if (!isChoice(value)) return [isValidElement(value) ? cloneElement(value, { key: piece.place }) : value];
    const form = new Intl.PluralRules(locale).select(value.count);
    const shown = piece.forms![form] ?? piece.forms!.other!;
    return fill(shown, value.forms[form] ?? value.forms.other!, locale);
  });
}

export const shown = ({ translate, catalogLocale }: LocaleState, { text, places }: Part) =>
  fill(readMessage(translate(text)), places, catalogLocale);

const choice = (name: string | number, { count, forms }: { count: number; forms: Forms<Part> }) => ({
  text: `{${name}${Object.entries(forms)
    .map(([form, { text }]) => `|${form}:${text}`)
    .join("")}}`,
  value: { count, forms: Object.fromEntries(Object.entries(forms).map(([form, { places }]) => [form, places])) },
});

/** The message of a sentence written in JSX, and what stands at its places. */
export function messageOf(children: ReactNode, first = 1): Part & { next: number } {
  let text = "";
  let next = first;
  const places: Places = new Map();
  Children.forEach(children, (child) => {
    if (!isValidElement<{ children?: ReactNode }>(child)) {
      text += child === null || child === undefined || typeof child === "boolean" ? "" : String(child);
      return;
    }
    const id = next++;
    if (child.type === Plural) {
      const { n, one, children: other } = child.props as PluralProps;
      const { text: branches, value } = choice(id, {
        count: n,
        forms: { one: messageOf(one, next), other: messageOf(other, next) },
      });
      text += branches;
      places.set(String(id), value);
      return;
    }
    places.set(String(id), child);
    if (child.type === Var || child.type === Num || child.props.children === undefined) {
      text += `{${id}}`;
      return;
    }
    const inside = messageOf(child.props.children, next);
    text += `<${id}>${inside.text}</${id}>`;
    for (const [place, value] of inside.places) places.set(place, value);
    next = inside.next;
  });
  return { text, places, next };
}

/** A sentence in the active language. */
export function T({ children }: { readonly children: ReactNode }) {
  return <>{shown(useLocaleState(), messageOf(children))}</>;
}

/** A value inside a sentence, such as a name or a date. */
export function Var({ children }: { readonly children?: ReactNode }) {
  return <>{children}</>;
}

export function Num({ children, options }: { readonly children: number; readonly options?: Intl.NumberFormatOptions }) {
  return <>{children.toLocaleString(useLocale(), options)}</>;
}

type PluralProps = { readonly n: number; readonly one: ReactNode; readonly children: ReactNode };

/** A word that follows a number. `T` reads its props and never renders it. */
export const Plural: (props: PluralProps) => ReactNode = () => {
  throw new Error("<Plural> stands only inside <T>.");
};

function partOf(strings: TemplateStringsArray, values: ReadonlyArray<Values | Plurals>): Part {
  const places: Places = new Map();
  let text = strings[0]!;
  for (const [index, value] of values.entries()) {
    if (isPlurals(value)) {
      const branches = choice(value.name, value);
      text += branches.text;
      places.set(value.name, branches.value);
    } else {
      const [name, content] = Object.entries(value)[0]!;
      text += `{${name}}`;
      places.set(name, content);
    }
    text += strings[index + 1]!;
  }
  return { text, places };
}

const isPlurals = (value: Values | Plurals): value is Plurals => typeof value.forms === "object";

/** A branch of `plural` with values of its own. */
export const part = (strings: TemplateStringsArray, ...values: Values[]) => partOf(strings, values);

export const plural = (count: Readonly<Record<string, number>>, forms: Forms<string | Part>): Plurals => {
  const [name, value] = Object.entries(count)[0]!;
  const parts = Object.entries(forms).map(([form, branch]) => [
    form,
    typeof branch === "string" ? { text: branch, places: new Map() } : branch,
  ]);
  return { name, count: value, forms: Object.fromEntries(parts) };
};

/** A text for a place that takes no elements, as a template: gt`Top ${{ percent }}`. */
export function useGT() {
  const locale = useLocaleState();
  return useMemo(
    () =>
      (strings: TemplateStringsArray, ...values: ReadonlyArray<Values | Plurals>) =>
        shown(locale, partOf(strings, values)).join(""),
    [locale],
  );
}

/** The tag numbers and dates are written with. */
export const useLocale = () => useLocaleState().formattingLocale;
