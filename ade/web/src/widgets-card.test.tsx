// The card of a widget an agent set (MOB-07, MOB-08), drawn where its call sits: on the computer it says where the
// widget goes, and a paired device draws its own card in its place.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { WidgetCallCard, WidgetCardOnDevice } from "./widgets-card";

const text = (markup: string) => markup.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

describe("the card of a widget an agent set", () => {
  test("on the computer says where the widget goes", () => {
    const markup = text(renderToStaticMarkup(<WidgetCallCard widget={{ id: "home-widget:1", title: "Release" }} />));
    expect(markup).toContain("Home Screen widget: Release");
    expect(markup).toContain("A paired phone or tablet adds it to Home");
    expect(text(renderToStaticMarkup(<WidgetCallCard widget={{ id: "home-widget:1", title: "" }} />))).toContain(
      "Home Screen widget ",
    );
  });

  test("on a paired device is the device's own card", () => {
    const Device = ({ id }: { id: string }) => <p>{`device card ${id}`}</p>;
    const markup = renderToStaticMarkup(
      <WidgetCardOnDevice value={Device}>
        <WidgetCallCard widget={{ id: "home-widget:1", title: "Release" }} />
      </WidgetCardOnDevice>,
    );
    expect(markup).toBe("<p>device card home-widget:1</p>");
  });
});
