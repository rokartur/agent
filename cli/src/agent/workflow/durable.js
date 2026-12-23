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
// A workflow file is not type-checked, so a name this runtime lacks says so instead of doing nothing.
const strict = (what, value) =>
  new Proxy(value, {
    get(target, key) {
      if (typeof key === "string" && !(key in target))
        throw new Error(what + "." + key + " is not available in Agent workflows.");
      return target[key];
    },
  });
const checkOptions = (what, options, allowed) => {
  if (options == null) return;
  if (typeof options !== "object" || Array.isArray(options))
    throw new Error(what + "'s options must be an object.");
  const unknown = Object.keys(options).filter((key) => !allowed.includes(key));
  if (unknown.length)
    throw new Error(
      what + " does not support " + unknown.join(", ") + ". It takes " + allowed.join(", ") + ".",
    );
};
const UNIT_MS = {
  milli: 1,
  second: 1000,
  minute: 60000,
  hour: 3600000,
  day: 86400000,
  week: 604800000,
};
/** Milliseconds, from a number of them or text such as "2 days"; Infinity never passes. */
const durationOf = (what, input) => {
  const text =
    typeof input === "string" && /^(\d+(?:\.\d+)?)\s+([a-z]+?)s?$/.exec(input.trim());
  const ms =
    typeof input === "number"
      ? input
      : input === "Infinity"
        ? Infinity
        : text
          ? Number(text[1]) * UNIT_MS[text[2]]
          : NaN;
  if (!(ms >= 0) || (ms !== Infinity && ms > Number.MAX_SAFE_INTEGER))
    throw new Error(
      what +
        " cannot read " +
        JSON.stringify(input) +
        ' as a duration. Write one such as "5 minutes".',
    );
  return Math.ceil(ms);
};
const Duration = strict("Duration", {
  infinity: Infinity,
  millis: (n) => n,
  seconds: (n) => n * UNIT_MS.second,
  minutes: (n) => n * UNIT_MS.minute,
  hours: (n) => n * UNIT_MS.hour,
  days: (n) => n * UNIT_MS.day,
  weeks: (n) => n * UNIT_MS.week,
});
const Schedule = strict("Schedule", {
  spaced: (gap) => ({ gap, factor: 1 }),
  exponential: (gap, factor = 2) => ({ gap, factor }),
});
/** How often a failed step runs again, and how long before the `n`th time; no `wait` is at once. */
const retryOf = (what, retry) => {
  if (retry == null) return { times: 0 };
  checkOptions(what, retry, ["times", "schedule"]);
  if (!Number.isSafeInteger(retry.times) || retry.times < 0)
    throw new Error(what + " needs `times`, a whole number of 0 or more.");
  if (retry.schedule == null) return { times: retry.times };
  const { gap, factor } = retry.schedule;
  if (!(factor > 0) || !Number.isFinite(factor))
    throw new Error(what + "'s schedule is Schedule.spaced or Schedule.exponential.");
  const first = durationOf(what + "'s schedule", gap);
  // A year is as good as never, and stays a time the engine can add.
  return {
    times: retry.times,
    wait: (n) => Math.ceil(Math.min(first * factor ** (n - 1), 365 * UNIT_MS.day)),
  };
};
const Effect = strict("Effect", {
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
});
const Option = strict("Option", {
  isNone: (value) => value._tag === "None",
  isSome: (value) => value._tag === "Some",
  none: () => ({ _tag: "None" }),
  some: (value) => ({ _tag: "Some", value }),
});
const Schema = strict("Schema", {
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
});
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
let tries;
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
const T3 = strict("T3", {
  issues: strict("T3.issues", { opened: (options) => opened("issues", options) }),
  pullRequests: strict("T3.pullRequests", { opened: (options) => opened("pullRequests", options) }),
  Issue: forgeItem,
  PullRequest: forgeItem,
  wait: (name, options) =>
    operation(function* () {
      checkOptions('wait("' + name + '")', options, ["returns", "channel"]);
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
  store: strict("T3.store", {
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
  }),
  workflow: (name, options, body) => {
    checkOptions('workflow("' + name + '")', options, [
      "version",
      "payload",
      "returns",
      "triggers",
      "asks",
      "concurrency",
    ]);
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
  daily: (time, options) => {
    checkOptions('daily("' + time + '")', options, ["weekdays"]);
    return { type: "daily", time, weekdays: options?.weekdays ?? [] };
  },
  webhook: (name, options) => {
    if (options?.key != null)
      throw new Error(
        "Custom webhook key functions are not supported. Use a webhook task for custom keys.",
      );
    checkOptions('webhook("' + name + '")', options, ["key"]);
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
  step: strict("T3.step", (name, options, body) =>
    checkpoint(name, function* () {
      const what = 'step("' + name + '")';
      checkOptions(what, options, ["returns", "retry"]);
      const retry = retryOf(what + "'s retry", options?.retry);
      let tried = retry.wait ? (tries[name] ?? 0) : 0;
      try {
        recording += 1;
        for (;;) {
          let value;
          try {
            value = yield* body;
          } catch (error) {
            if (tried >= retry.times) throw error;
            tried += 1;
            if (!retry.wait) continue;
            // The engine runs the workflow again after the wait, so a restart in between loses nothing.
            const again = { tries: { [name]: tried }, afterMs: retry.wait(tried) };
            return yield { failure: String(error), name, retry: again };
          }
          return check(options?.returns, value, name);
        }
      } catch (error) {
        return yield { failure: String(error), name };
      } finally {
        recording -= 1;
      }
    }),
  ),
  agent: strict("T3.agent", (name, options) =>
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
        checkOptions('agent("' + name + '")', options, [
          "brief",
          "returns",
          "title",
          "project",
          "thread",
        ]);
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
  ),
  ask: (name, options) =>
    operation(function* () {
      const what = 'ask("' + name + '")';
      checkOptions(what, options, ["title", "choices", "kind", "data", "links", "timeout"]);
      const { timeout, ...question } = options;
      for (const choice of question.choices ?? [])
        if (typeof choice !== "string")
          checkOptions(what + "'s choice", choice, ["value", "description", "requireReason"]);
      for (const link of question.links ?? [])
        checkOptions(what + "'s link", link, ["label", "url"]);
      const asks = registered.options.asks;
      if (asks && question.kind != null)
        question.kindLabel = Object.hasOwn(asks, question.kind) ? asks[question.kind] : "Other";
      const timeoutMs =
        timeout == null ? Infinity : durationOf(what + "'s timeout", timeout);
      if (timeoutMs !== Infinity) question.timeoutMs = timeoutMs;
      const reply = yield* checkpoint(name, function* () {
        return yield { question, name };
      });
      return reply == null ? Option.none() : Option.some(reply);
    }),
  stop: (reason) =>
    operation(function* () {
      return yield { stopped: String(reason) };
    }),
  within: (pool, options, body) =>
    operation(function* () {
      validName(pool);
      checkOptions('within("' + pool + '")', options, ["limit"]);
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
});
function __advance(definition, input) {
  if (!definition || definition !== registered) throw new Error("Expected a workflow definition.");
  const { name, options, body } = definition;
  if (typeof body !== "function" || !Number.isSafeInteger(options.version) || options.version < 1)
    throw new Error("Expected a workflow with a version and a body");
  selectedProject = input.project;
  shared = Object.assign(Object.create(null), input.store);
  tries = Object.assign(Object.create(null), input.tries);
  if (
    options.asks != null &&
    (typeof options.asks !== "object" ||
      Object.values(options.asks).some((label) => typeof label !== "string" || !label.trim()))
  )
    throw new Error("A workflow's asks give each kind of question a label.");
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
