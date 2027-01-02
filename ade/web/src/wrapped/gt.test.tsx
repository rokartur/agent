import type { ReactElement, ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { translateWith, type LocaleState } from "../internationalization";
import polish from "../locale-pl.json";
import { messageOf, Num, part, plural, Plural, readMessage, shown, T, Var } from "./gt";

const catalog: Record<string, string> = polish;
const pl = { catalogLocale: "pl", translate: (source: string) => translateWith(catalog, source) } as LocaleState;

/** What `T` gets when `element` is its one parent. */
const inside = (element: ReactElement<{ children: ReactNode }>) => element.props.children;

const mainModel = (count: number) =>
  messageOf(
    inside(
      <p>
        <Var>Opus 5.5</Var> was your main model for{" "}
        <Plural
          n={count}
          one={
            <>
              <Num>{count}</Num> day
            </>
          }
        >
          <Var>{count}</Var> days
        </Plural>
        .
      </p>,
    ),
  );

test("a sentence with elements is one message, in the form its number takes", () => {
  expect(mainModel(1).text).toBe("{1} was your main model for {2|one:<3>{4} day</3>|other:{3} days}.");
  const read = (count: number) => renderToStaticMarkup(<>{shown(pl, mainModel(count))}</>);
  expect(read(1)).toBe("Opus 5.5 to Twój główny model przez 1 dzień.");
  expect(read(3)).toBe("Opus 5.5 to Twój główny model przez 3 dni.");
});

test("the elements of a sentence stay around the words they held", () => {
  const sentence = (
    <T>
      You sent{" "}
      <b>
        <Var>{12}</Var> prompts
      </b>{" "}
      in one day.
    </T>
  );
  expect(renderToStaticMarkup(sentence)).toBe("You sent <b>12 prompts</b> in one day.");
});

test("a template takes a number's form with values of its own", () => {
  const forms = { one: part`prompt on ${{ date: "1 maja" }}`, other: part`prompts on ${{ date: "1 maja" }}` };
  const { name, count, forms: read } = plural({ count: 5 }, forms);
  expect([name, count, read.other!.text]).toEqual(["count", 5, "prompts on {date}"]);
});

test("each Polish sentence of the year has the places of the English one", () => {
  const places = (text: string) => {
    const found = new Set<string>();
    const walk = (pieces: ReturnType<typeof readMessage>) => {
      for (const piece of pieces) {
        if (typeof piece === "string") continue;
        if ("element" in piece) {
          found.add(`<${piece.element}>`);
          walk(piece.inside);
        } else if (piece.forms) {
          found.add(`{${piece.place}|}`);
          expect(piece.forms).toHaveProperty("other");
          Object.values(piece.forms).forEach(walk);
        } else found.add(`{${piece.place}}`);
      }
    };
    walk(readMessage(text));
    return [...found].sort();
  };
  const sentences = Object.entries(catalog).filter(([key]) => /<\d+>|\{\d+[}|]|\{\w+\|/.test(key));
  expect(sentences.length).toBeGreaterThan(40);
  for (const [key, text] of sentences) expect(places(text), key).toEqual(places(key));
});
