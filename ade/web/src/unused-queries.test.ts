import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { dropUnusedOptions } from "./unused-queries";

const setup = () => {
  const client = new QueryClient();
  dropUnusedOptions(client);
  return { client, options: (key: string) => client.getQueryCache().find({ queryKey: [key] })!.options };
};

test("a query without observers keeps its data and lifetime, not its component's functions", async () => {
  const { client, options } = setup();
  const observer = new QueryObserver(client, {
    queryKey: ["a"],
    queryFn: async () => "data",
    refetchInterval: () => false,
    gcTime: 30_000,
  });
  const stop = observer.subscribe(() => undefined);
  await vi.waitFor(() => expect(client.getQueryData(["a"])).toBe("data"));
  expect(options("a").queryFn).toBeTypeOf("function");

  stop();
  expect(Object.values(options("a")).filter((value) => typeof value === "function")).toEqual([]);
  expect(client.getQueryData(["a"])).toBe("data");
  expect(client.getQueryCache().find({ queryKey: ["a"] })!.gcTime).toBe(30_000);
});

test("a fetch its component left ends, and then drops the functions", async () => {
  const { client, options } = setup();
  let end!: (data: string) => void;
  const queryFn = () => new Promise<string>((resolve) => (end = resolve));
  const stop = new QueryObserver(client, { queryKey: ["b"], queryFn }).subscribe(() => undefined);
  stop();
  expect(options("b").queryFn).toBe(queryFn);

  end("late");
  await vi.waitFor(() => expect(client.getQueryData(["b"])).toBe("late"));
  expect(options("b").queryFn).toBeUndefined();
});

test("a component that comes back reads again with its own function", async () => {
  const { client } = setup();
  const first = new QueryObserver(client, { queryKey: ["c"], queryFn: async () => "first" });
  const stop = first.subscribe(() => undefined);
  await vi.waitFor(() => expect(client.getQueryData(["c"])).toBe("first"));
  stop();

  const again = new QueryObserver(client, { queryKey: ["c"], queryFn: async () => "second", staleTime: Infinity });
  const leave = again.subscribe(() => undefined);
  expect(client.getQueryData(["c"])).toBe("first");
  await client.invalidateQueries({ queryKey: ["c"] });
  expect(client.getQueryData(["c"])).toBe("second");
  leave();
});
