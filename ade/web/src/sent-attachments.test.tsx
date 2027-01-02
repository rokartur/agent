import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { SentAttachments } from "./sent-attachments";

const PATH = "/store/blobs/1a2d/shot.png";

function shown(preview: string | null) {
  const client = new QueryClient();
  client.setQueryData(["preview", PATH], preview);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <SentAttachments paths={[PATH]} textBelow />
    </QueryClientProvider>,
  );
}

test("a picture the host has no preview of shows its name, not an empty tile", () => {
  expect(shown("data:image/png;base64,AA==")).toContain('<img src="data:image/png;base64,AA=="');
  expect(shown(null)).toContain(">shot.png</span>");
});
