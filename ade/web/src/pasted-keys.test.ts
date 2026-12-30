import { expect, test } from "vitest";
import { splitKeys } from "./pasted-keys";

const sample = "sk-" + "SyntheticTestOnly1".repeat(3);
test("split key lines from a normal paste without treating public variables as credentials", () => {
  const { keys, plain } = splitKeys(
    ["Build this", "VITE_CLIENT=" + sample, sample, "export APP_KEY='" + sample + "' # comment", "Thanks"].join("\r\n"),
  );
  expect(plain).toBe("Build this\nVITE_CLIENT=" + sample + "\nThanks");
  expect(keys.map((key) => key.name)).toEqual(["OPENAI_API_KEY", "APP_KEY"]);
  expect(keys[1]?.value).toBe(sample);
  expect(keys[1]?.original).toContain("# comment");
});
