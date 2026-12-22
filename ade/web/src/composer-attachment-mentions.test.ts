import { expect, test } from "vitest";
import { attachmentMention, linkedAttachments } from "./composer-attachment-mentions";
import { chipOf } from "./composer-mentions";
import { mentionRanges } from "./composer-tokens";

test("inline attachment references distinguish project paths and never own images or duplicates", () => {
  const text = { id: "draft", name: "file's (copy) λ.md", type: "text/markdown" };
  const image = { id: "thumbnail", name: "preview.png", type: "image/png" };
  const mention = "@" + attachmentMention(text.name);
  const files = [text, image];
  const range = mentionRanges(mention)[0]!;
  expect(chipOf({ ...range, text: mention })).toMatchObject({ kind: "file", label: text.name });
  expect([...linkedAttachments(mention + " " + mention, files)]).toEqual(["draft"]);
  expect([...linkedAttachments(mention, [...files, { ...text, id: "duplicate" }])]).toEqual([]);
  expect([...linkedAttachments("@" + attachmentMention(image.name), files)]).toEqual([]);
  expect([...linkedAttachments("`" + mention + "`", files)]).toEqual([]);
  expect([...linkedAttachments("@preview.png @file.md", files)]).toEqual([]);
});
