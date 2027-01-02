import { expect, test, vi } from "vitest";
import { upload } from "./draft-bridge";

const saveAttachment = vi.hoisted(() => vi.fn());
vi.mock("./ipc", async (original) => ({ ...(await original<object>()), saveAttachment }));
vi.mock("./composer-image", () => ({ prepareForPrompt: async (file: File) => file }));

test.each([
  ["Private threads accept images only.", false],
  ["Private sessions accept images only.", false],
  ["The connection closed.", true],
])("an upload refused with %j may be tried again: %s", async (reason, retryable) => {
  saveAttachment.mockRejectedValueOnce(reason);
  await expect(upload("a", new File(["x"], "a.txt"), () => null)).rejects.toMatchObject({ message: reason, retryable });
});
