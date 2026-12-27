import { expect, test } from "vitest";
import { nameProblem, savedKey, savedKeys, splitKeys, withoutKey } from "./pasted-keys";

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

test("a secret's name is a variable name and never the secret itself", () => {
  for (const name of ["API_TOKEN", "_x", "a".repeat(64)]) expect(nameProblem(name, "hunter2")).toBe("");
  for (const name of ["", "2fast", "MY-TOKEN", "a b", "a".repeat(65)])
    expect(nameProblem(name, "hunter2")).toContain("Use a variable name");
  for (const name of [sample, "API_KEY=" + sample, "hunter2"])
    expect(nameProblem(name, "hunter2")).toContain("Put the secret in the value field");
});

test("a draft's saved keys are read back from the text, renamed and taken out of it", () => {
  const files = ["/home/ann/.agents/secrets/files/", "C:\\Users\\ann\\.agents\\secrets\\files\\"];
  const [first, second] = files.map((folder, at) => folder + String(at).repeat(32)) as [string, string];
  const [one, two] = [savedKey("DEPLOY_TOKEN", first), savedKey("PASSWORD", second)];
  const draft = "Use " + one + " here\n" + two + "\nand " + one;
  const keys = savedKeys(draft);
  expect(keys).toEqual([
    { name: "DEPLOY_TOKEN", path: first, line: one },
    { name: "PASSWORD", path: second, line: two },
  ]);
  expect(withoutKey(draft, keys[0]!)).toBe("Use here\n" + two + "\nand ");
  expect(withoutKey(draft, keys[1]!)).toBe("Use " + one + " here\nand " + one);
  expect(savedKeys("TOKEN (saved in `/tmp/notes`; read it inside commands and never print it)")).toEqual([]);
});

test("paths, prose and unrecognized assignments are ordinary text", () => {
  for (const text of ["USER=hello", "/tmp/" + sample, "Use " + sample, "sk-example", "NEXT_PUBLIC_X=" + sample]) {
    expect(splitKeys(text)).toEqual({ keys: [], plain: text });
  }
});
