// A yieldable operation defers execution until reached. The engine serializes
// checkpoints and runs external actions. No host functions enter this context.
const operation = (apply) => ({
  *[Symbol.iterator]() {
    return yield* apply();
  },
});
const compute = (fn) =>
  operation(function* () {
    return fn();
  });
const Effect = {
  fn:
    (fn) =>
    (...args) =>
      operation(() => fn(...args)),
  gen: (body) => operation(body),
  succeed: (value) => compute(() => value),
  fail: (error) =>
    compute(() => {
      throw new Error(String(error));
    }),
  sync: compute,
  all: (list) =>
    operation(function* () {
      const results = [];
      for (const item of list) results.push(yield* item);
      return results;
    }),
  flatMap: (first, next) =>
    operation(function* () {
      return yield* next(yield* first);
    }),
  map: (first, next) =>
    operation(function* () {
      return next(yield* first);
    }),
};
const Option = {
  isNone: (value) => value._tag === "None",
  isSome: (value) => value._tag === "Some",
  none: () => ({ _tag: "None" }),
  some: (value) => ({ _tag: "Some", value }),
};
const Schema = {
  Unknown: () => true,
  String: (x) => typeof x === "string",
  Boolean: (x) => typeof x === "boolean",
  Number: Number.isFinite,
  Int: Number.isSafeInteger,
  Void: (x) => x == null,
  Literal: (value) => (x) => x === value,
  Literals: (values) => (x) => values.includes(x),
  optional: (check) => (x) => x === undefined || check(x),
  Array: (check) => (x) => Array.isArray(x) && x.every(check),
  Struct: (fields) => (x) =>
    !!x &&
    typeof x === "object" &&
    !Array.isArray(x) &&
    Object.entries(fields).every(([key, check]) => check(x[key])),
};
const check = (schema, value, name) => {
  if (schema && !schema(value)) throw new Error("Invalid workflow data for " + name);
  return value;
};
const validName = (name) => {
  if (typeof name !== "string" || !name.trim() || name.startsWith("@pool:") || name.length > 255)
    throw new Error("Invalid or reserved step name: " + name);
  return name;
};
const claimed = new Set();
let state;
// Code outside a step runs again on every replay, so a clock or a random number there would
// give its steps new names. A step's result is saved, so its body may read them.
let recording = 0;
const volatile = (what, read) =>
  function () {
    if (!recording)
      throw new Error(
        what +
          " changes on every replay of this workflow. Read it inside a step, such as T3.step(name, options, Effect.sync(() => ...)).",
      );
    return read();
  };
const RealDate = Date;
Math.random = volatile("Math.random()", Math.random);
globalThis.Date = class extends RealDate {
  constructor(...parts) {
    if (parts.length === 0) volatile("new Date()", () => {})();
    super(...parts);
  }
  static now = volatile("Date.now()", RealDate.now);
};
RealDate.prototype.constructor = globalThis.Date;
// The saved history and the running workflow never share an object: changing one must not change the other.
const snapshot = (value) => {
  const text = JSON.stringify(value);
  return text === undefined ? null : JSON.parse(text);
};
const checkpoint = (name, body) =>
  operation(function* () {
    validName(name);
    if (claimed.has(name)) throw new Error("Duplicate step " + name);
    claimed.add(name);
    if (!Object.hasOwn(state.history, name)) {
      state.history[name] = snapshot(yield* body());
    }
    return snapshot(state.history[name]);
  });
let shared;
const opened = (type, options) => {
  const keys = ["project", "query", ...(type === "issues" ? ["labels"] : [])];
  if (
    !options ||
    typeof options.project !== "string" ||
    !options.project.trim() ||
    Object.keys(options).some((key) => !keys.includes(key)) ||
    (options.query !== undefined && typeof options.query !== "string") ||
    (options.labels !== undefined &&
      (!Array.isArray(options.labels) ||
        options.labels.some((item) => typeof item !== "string" || !item.trim())))
  )
    throw new Error("Invalid " + type + ".opened options.");
  return {
    type,
    project: options.project,
    query: options.query ?? "",
    labels: options.labels ?? [],
  };
};
const forgeItem = Schema.Struct({
  title: Schema.String,
  url: Schema.String,
  projectId: Schema.String,
});
// Normalize the narrow, untrusted host payload before a workflow reads its subject.
function trackerEntry(row) {
  const match = /^https?:\/\/([^/]+)\/(.+?)\/(?:-\/)?(issues|pull|merge_requests)\/\d+/.exec(
    row.url,
  );
  const scope = match?.[2] ?? row.projectId;
  const entry = {
    ...row,
    host: match?.[1] ?? row.host,
    projectTitle: row.projectId.split(/[\\/]/).filter(Boolean).pop() || row.projectId,
    labels: row.labels.map((name) => ({ name, color: null })),
    author: row.author ? { login: row.author, name: null, avatarUrl: null } : null,
  };
  if (match?.[3] === "pull" || match?.[3] === "merge_requests" || row.headRefName)
    return {
      ...entry,
      provider: row.host,
      repository: scope,
      headBranch: row.headRefName,
      baseBranch: row.baseRefName,
      additions: 0,
      deletions: 0,
      viewerReviewRequested: false,
      mergeability: "unknown",
    };
  return {
    ...entry,
    tracker: row.host,
    scope,
    key: String(row.number),
    state: { category: "open", name: "Open" },
    closedAt: null,
    assignees: [],
    commentCount: 0,
  };
}
let registered;
let selectedProject;
let lastAgentThread;
const T3 = {
  issues: { opened: (options) => opened("issues", options) },
  pullRequests: { opened: (options) => opened("pullRequests", options) },
  Issue: forgeItem,
  PullRequest: forgeItem,
  wait: (name, options) =>
    operation(function* () {
      if (options.timeout != null)
        throw new Error("Wait timeouts are not available in this runtime.");
      if (options.channel != null) validName(options.channel);
      const wait = { channel: options.channel };
      const reply = yield* checkpoint(name, function* () {
        return yield { wait, name };
      });
      try {
        return Option.some(check(options.returns, reply, name));
      } catch (error) {
        delete state.history[name];
        return yield { wait, name, invalidSignal: String(error) };
      }
    }),
  store: {
    entry: (key, schema) => ({
      get: compute(() =>
        Object.hasOwn(shared, key) ? Option.some(check(schema, shared[key], key)) : Option.none(),
      ),
    }),
    entries: (prefix, schema) =>
      compute(() =>
        Object.keys(shared)
          .filter((key) => key.startsWith(prefix))
          .sort()
          .map((key) => ({ key, value: check(schema, shared[key], key) })),
      ),
  },
  workflow: (name, options, body) => {
    if (registered) throw new Error("Use one workflow per file.");
    registered = { name: validName(name), options, body };
    return registered;
  },
  every: (interval) => ({ type: "every", interval }),
  Tick: Schema.Struct({ scheduledAt: Schema.String }),
  WebhookRequest: Schema.Struct({
    method: Schema.String,
    headers: Schema.Unknown,
    query: Schema.String,
    body: Schema.String,
  }),
  daily: (time, options) => ({ type: "daily", time, weekdays: options?.weekdays ?? [] }),
  webhook: (name, options) => {
    if (options?.key != null)
      throw new Error(
        "Custom webhook key functions are not supported. Use a webhook task for custom keys.",
      );
    return { type: "webhook", name: validName(name) };
  },
  title: (text) =>
    compute(() => {
      state.title = String(text);
    }),
  subject: (value) =>
    compute(() => {
      state.subject = value;
    }),
  tags: (values) =>
    compute(() => {
      state.tags = values.map(String);
    }),
  step: (name, options, body) =>
    checkpoint(name, function* () {
      try {
        recording += 1;
        return check(options.returns, yield* body, name);
      } catch (error) {
        return yield { failure: String(error), name };
      } finally {
        recording -= 1;
      }
    }),
  agent: (name, options) =>
    operation(function* () {
      const result = yield* checkpoint(name, function* () {
        // The desktop owns the local agent's command, permissions and workspace.
        // Never silently run an imported remote or read-only task in a different context.
        if (options.project != null && options.project !== selectedProject)
          throw new Error(
            "The agent step requires a different project. Select that project before starting.",
          );
        if (
          options.thread != null &&
          (options.thread.environment != null ||
            !lastAgentThread ||
            options.thread.threadId !== lastAgentThread)
        )
          throw new Error("An agent can only continue this run's local thread.");
        for (const key of [
          "environment",
          "model",
          "runtimeMode",
          "interactionMode",
          "workspace",
          "timeout",
          "quiet",
        ]) {
          if (options[key] != null)
            throw new Error("This local workflow does not support agent option: " + key);
        }
        if (typeof options.brief !== "string" || !options.brief.trim())
          throw new Error("Agent steps need a brief");
        return yield {
          agent: { brief: options.brief, title: options.title || name, typed: !!options.returns },
          name,
        };
      });
      try {
        check(options.returns, result.value, name);
        lastAgentThread =
          typeof result.thread === "string" ? result.thread : result.thread?.threadId;
        return lastAgentThread ? { ...result, thread: { threadId: lastAgentThread } } : result;
      } catch (error) {
        delete state.history[name];
        return yield { name, invalidAgent: String(error) };
      }
    }),
  ask: (name, question) =>
    Effect.map(
      checkpoint(name, function* () {
        return yield { question, name };
      }),
      (reply) => (reply == null ? Option.none() : Option.some(reply)),
    ),
  stop: (reason) =>
    operation(function* () {
      return yield { stopped: String(reason) };
    }),
  within: (pool, options, body) =>
    operation(function* () {
      validName(pool);
      if (
        !Number.isSafeInteger(options.limit) ||
        options.limit < 1 ||
        Object.hasOwn(state.pools, pool)
      )
        throw new Error("Invalid or nested workflow pool " + pool);
      state.pools[pool] = options.limit;
      const result = yield* body;
      delete state.pools[pool];
      return result;
    }),
};
function __advance(definition, input) {
  if (!definition || definition !== registered) throw new Error("Expected a workflow definition.");
  const { name, options, body } = definition;
  if (typeof body !== "function" || !Number.isSafeInteger(options.version) || options.version < 1)
    throw new Error("Expected a workflow with a version and a body");
  selectedProject = input.project;
  shared = Object.assign(Object.create(null), input.store);
  state = {
    workflow: name,
    version: options.version,
    history: Object.assign(Object.create(null), input.history),
    pools: Object.create(null),
    triggers: options.triggers || [],
    concurrency: options.concurrency,
  };
  if (
    options.concurrency != null &&
    (!Number.isSafeInteger(options.concurrency) || options.concurrency < 1)
  )
    throw new Error("Concurrency must be a positive integer.");
  if (input.inspect) return state;
  const data =
    input.scheduled && typeof input.payload?.scheduledAt === "number"
      ? { scheduledAt: new Date(input.payload.scheduledAt).toISOString() }
      : input.payload;
  const payload = check(options.payload, input.opened ? trackerEntry(data) : data, "payload");
  const result = body(payload, { id: input.runId })[Symbol.iterator]().next();
  if (result.done) check(options.returns, result.value, "workflow result");
  return { ...state, ...(result.done ? { done: true, result: result.value } : result.value) };
}
