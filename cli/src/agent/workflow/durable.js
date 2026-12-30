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
  Null: (x) => x === null,
  NullOr: (check) => (x) => x === null || check(x),
  Record: (key, check) => (x) =>
    !!x &&
    typeof x === "object" &&
    !Array.isArray(x) &&
    Object.entries(x).every((entry) => key(entry[0]) && check(entry[1])),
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
  if (typeof name !== "string" || !name.trim() || /^@pool:|@call:/.test(name) || name.length > 255)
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
// Store writes of the step that runs; they are saved with its result, or not at all.
let pending;
let inside;
const inStep = (what) => {
  if (!recording) throw new Error(what + " belongs inside a step.");
};
const CALL = "@call:";
const forgetCalls = (step, which) => {
  for (const key of Object.keys(state.history))
    if (key.startsWith(step + CALL) && which(state.history[key])) delete state.history[key];
};
// Something only the engine can do. The step runs again from its top once the answer is saved.
const call = (op, args) =>
  operation(function* () {
    inStep("T3." + op);
    const name = inside.name + CALL + inside.calls++;
    const answer = state.history[name];
    if (!answer) return yield { call: { op, ...args }, name, retry: { tries: { [inside.name]: inside.tried } } };
    if (answer.failed != null) throw new Error(answer.failed);
    return snapshot(answer.ok);
  });
const runStep = (name, options, body, attempt) =>
  checkpoint(name, function* () {
    const what = 'step("' + name + '")';
    checkOptions(what, options, ["returns", "retry"]);
    const retry = retryOf(what + "'s retry", options?.retry);
    let tried = tries[name] ?? 0;
    const before = shared;
    try {
      recording += 1;
      for (;;) {
        let value;
        shared = Object.assign(Object.create(null), before);
        pending = {};
        inside = { name, tried, calls: 0 };
        try {
          value = yield* body;
        } catch (error) {
          // What succeeded is not done twice; what failed is tried again.
          forgetCalls(name, (answer) => answer.failed != null);
          if (tried >= retry.times) throw error;
          tried += 1;
          if (!retry.wait) continue;
          // The engine runs the workflow again after the wait, so a restart in between loses nothing.
          const again = { tries: { [name]: tried }, afterMs: retry.wait(tried) };
          return yield { failure: String(error), name, retry: again };
        }
        check(options?.returns, value, name);
        forgetCalls(name, () => true);
        Object.assign(state.store, pending);
        return attempt ? { outcome: "done", value } : value;
      }
    } catch (error) {
      shared = before;
      if (attempt) return { outcome: "failed", reason: String(error?.message ?? error) };
      return yield { failure: String(error), name };
    } finally {
      recording -= 1;
    }
  });
const write = (key, value) => {
  inStep("A store write");
  if (typeof key !== "string" || !key.trim()) throw new Error("A store entry needs a key.");
  if (value === undefined) delete shared[key];
  else shared[key] = snapshot(value);
  pending[key] = value === undefined ? null : { value: snapshot(value) };
};
const read = (key, schema) =>
  Object.hasOwn(shared, key) ? Option.some(check(schema, snapshot(shared[key]), key)) : Option.none();
/** A workflow is named by its file, with or without the ending. */
const fileOf = (workflow) => {
  if (typeof workflow !== "string" || !workflow.trim())
    throw new Error("Name a workflow by its file, such as \"release\".");
  return workflow;
};
const EXPIRED = "@expired";
const track = (item, tool, input) => {
  const project = item?.project ?? item?.projectId;
  if (typeof project !== "string") throw new Error("Name the project of this issue or pull request.");
  return call("tracker", { project, tool, input: snapshot(input) });
};
const on = (item, input) => ({ url: item?.url, ...input });
const rowsOf = (tool, field, options, allowed) =>
  operation(function* () {
    checkOptions(tool, options, ["project", ...allowed]);
    const { project, labels = [], ...input } = options;
    const found = yield* track(options, tool, input);
    return found[field]
      .map((row) => ({ ...row, projectId: project }))
      .filter((row) => labels.every((label) => row.labels?.includes(label)));
  });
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
const timeoutOf = (what, timeout) => {
  const ms = timeout == null ? Infinity : durationOf(what + "'s timeout", timeout);
  return ms === Infinity ? undefined : ms;
};
const ownStep = (name) => {
  if (name === "onEnd") throw new Error("The step name onEnd is reserved for the workflow's cleanup.");
  return name;
};
const runAgent = (name, options, attempt) =>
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
        "timeout",
      ]);
      if (typeof options.brief !== "string" || !options.brief.trim())
        throw new Error("Agent steps need a brief");
      return yield {
        agent: {
          brief: options.brief,
          title: options.title || name,
          typed: !!options.returns,
          attempt,
          // Without `thread` a step after the first one gets a thread of its own.
          fresh: options.thread == null && lastAgentThread != null,
          timeoutMs: timeoutOf('agent("' + name + '")', options.timeout),
        },
        name,
      };
    });
    const threadId = typeof result.thread === "string" ? result.thread : result.thread?.threadId;
    lastAgentThread = threadId ?? lastAgentThread;
    const thread = threadId ? { thread: { threadId } } : {};
    if (result.failed != null) return { outcome: "failed", reason: result.failed, ...thread };
    try {
      check(options.returns, result.value, name);
      return { ...(attempt ? { outcome: "done" } : {}), ...result, ...thread };
    } catch (error) {
      if (attempt) return { outcome: "failed", reason: String(error?.message ?? error), ...thread };
      delete state.history[name];
      return yield { name, invalidAgent: String(error) };
    }
  });
const T3 = strict("T3", {
  issues: strict("T3.issues", {
    opened: (options) => opened("issues", options),
    list: (options) => rowsOf("list_issues", "issues", options, ["state", "query", "limit", "labels"]),
    read: (issue) => track(issue, "read_issue", on(issue)),
    comment: (issue, body) => track(issue, "comment_on_issue", on(issue, { body })),
    setState: (issue, name) => track(issue, "set_issue_state", on(issue, { state: name })),
    create: ({ project, ...input }) => track({ project }, "create_issue", input),
  }),
  pullRequests: strict("T3.pullRequests", {
    opened: (options) => opened("pullRequests", options),
    list: (options) => rowsOf("pull_request_list", "pullRequests", options, ["state", "query", "limit"]),
    read: (pr) => track(pr, "pull_request_read", on(pr, { include: ["body", "checks", "comments"] })),
    comment: (pr, body) => track(pr, "pull_request_respond", on(pr, { body })),
    act: (pr, action, options) =>
      operation(function* () {
        checkOptions("pullRequests.act", options, ["mergeMethod"]);
        const edit = {
          close: { state: "closed" },
          reopen: { state: "open" },
          ready: { ready: true },
          draft: { ready: false },
        };
        if (action !== "merge") {
          if (!Object.hasOwn(edit, action))
            throw new Error("pullRequests.act takes merge, " + Object.keys(edit).join(", ") + ".");
          return yield* track(pr, "pull_request_update", on(pr, edit[action]));
        }
        const { headSha } = yield* track(pr, "pull_request_read", on(pr));
        const method = options?.mergeMethod;
        return yield* track(pr, "pull_request_merge", on(pr, { expectedHeadSha: headSha, method }));
      }),
    wait: (name, pr, options) =>
      operation(function* () {
        const what = 'pullRequests.wait("' + name + '")';
        checkOptions(what, options, ["until", "timeout"]);
        if (!["checks", "merged", "closed"].includes(options?.until))
          throw new Error(what + " waits until checks, merged or closed.");
        const poll = {
          project: pr?.project ?? pr?.projectId,
          url: pr?.url,
          until: options.until,
          timeoutMs: timeoutOf(what, options.timeout),
        };
        const at = yield* checkpoint(name, function* () {
          return yield { poll, name };
        });
        return at[EXPIRED] ? Option.none() : Option.some(at);
      }),
  }),
  Issue: forgeItem,
  IssueDetail: forgeItem,
  PullRequest: forgeItem,
  PullRequestStanding: Schema.Struct({ state: Schema.String, checks: Schema.String, url: Schema.String }),
  wait: (name, options) =>
    operation(function* () {
      checkOptions('wait("' + name + '")', options, ["returns", "channel", "timeout"]);
      if (options?.channel != null) validName(options.channel);
      const timeoutMs = timeoutOf('wait("' + name + '")', options?.timeout);
      const wait = { channel: options?.channel, timeoutMs };
      const reply = yield* checkpoint(name, function* () {
        return yield { wait, name };
      });
      if (reply?.[EXPIRED]) return Option.none();
      try {
        return Option.some(check(options?.returns, reply, name));
      } catch (error) {
        delete state.history[name];
        return yield { wait, name, invalidSignal: String(error) };
      }
    }),
  sleep: (name, duration) =>
    operation(function* () {
      const timeoutMs = durationOf('sleep("' + name + '")', duration);
      if (timeoutMs === Infinity) throw new Error('sleep("' + name + '") needs an end.');
      yield* checkpoint(name, function* () {
        return yield { wait: { sleep: true, timeoutMs }, name };
      });
    }),
  invoke: (name, workflow, payload) =>
    checkpoint(name, function* () {
      return yield { invoke: { workflow: fileOf(workflow), input: snapshot(payload) }, name };
    }),
  start: (workflow, payload, options) =>
    operation(function* () {
      checkOptions("start", options, ["key"]);
      if (typeof options?.key !== "string" || !options.key.trim())
        throw new Error("start needs a key: the same key starts one run.");
      const input = snapshot(payload);
      return yield* call("start", { workflow: fileOf(workflow), input, key: options.key });
    }),
  runs: (options) =>
    operation(function* () {
      const allowed = ["workflow", "status", "keyPrefix", "tag", "subject", "limit", "before"];
      checkOptions("runs", options, allowed);
      return yield* call("runs", { filter: snapshot(options ?? {}) });
    }),
  cancel: (run, reason) => call("cancel", { run, reason }),
  signal: (address, value, options) =>
    operation(function* () {
      checkOptions("signal's address", address, ["runId", "wait", "workflow", "channel"]);
      checkOptions("signal", options, ["ttl"]);
      const ttlMs = timeoutOf("signal's ttl", options?.ttl);
      return yield* call("signal", { address, value: snapshot(value), ttlMs });
    }),
  signalAll: (address, value) =>
    operation(function* () {
      checkOptions("signalAll's address", address, ["workflow", "channel"]);
      return yield* call("signalAll", { address, value: snapshot(value) });
    }),
  store: strict("T3.store", {
    entry: (key, schema) => ({
      get: compute(() => read(key, schema)),
      set: (value) => compute(() => write(key, check(schema, value, key))),
      delete: compute(() => write(key, undefined)),
      update: (next) =>
        compute(() => {
          const value = next(read(key, schema));
          write(key, value === undefined ? undefined : check(schema, value, key));
          return read(key, schema);
        }),
    }),
    entries: (prefix, schema) =>
      compute(() =>
        Object.keys(shared)
          .filter((key) => key.startsWith(prefix))
          .sort()
          .map((key) => ({ key, value: check(schema, shared[key], key) })),
      ),
    // A step saves all of its writes or none, so the whole of it is a transaction already.
    transaction: (effect) => effect,
  }),
  workflow: (name, options, body) => {
    checkOptions('workflow("' + name + '")', options, [
      "version",
      "payload",
      "returns",
      "triggers",
      "asks",
      "concurrency",
      "onEnd",
      "resumeAfter",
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
  step: strict(
    "T3.step",
    Object.assign((name, options, body) => runStep(ownStep(name), options, body), {
      try: (name, options, body) => runStep(ownStep(name), options, body, true),
    }),
  ),
  agent: strict(
    "T3.agent",
    Object.assign((name, options) => runAgent(name, options), {
      try: (name, options) => runAgent(name, options, true),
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
      question.timeoutMs = timeoutOf(what, timeout);
      const reply = yield* checkpoint(name, function* () {
        return yield { question, name };
      });
      return reply == null ? Option.none() : Option.some(reply);
    }),
  stop: (reason) =>
    operation(function* () {
      return yield { stopped: String(reason) };
    }),
  skip: (reason) =>
    operation(function* () {
      return yield { skipped: String(reason) };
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
    onEnd: options.onEnd != null,
    resumeAfter: options.resumeAfter?.map((wait) => durationOf("resumeAfter", wait)),
    store: {},
  };
  if (options.onEnd != null && typeof options.onEnd !== "function")
    throw new Error("onEnd is a function.");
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
  const run = { id: input.runId };
  let end = { cancelled: input.cancelled };
  if (input.cancelled == null) {
    const result = body(payload, run)[Symbol.iterator]().next();
    if (result.done) check(options.returns, result.value, "workflow result");
    end = result.done ? { done: true, result: result.value } : result.value;
  }
  const outcome = end.done
    ? "completed"
    : ["stopped", "skipped", "cancelled"].find((outcome) => end[outcome] != null);
  if (outcome && options.onEnd) {
    state.pools = Object.create(null);
    const cleanup = options.onEnd(payload, { ...run, outcome, reason: end[outcome] });
    const cleaned = runStep("onEnd", {}, cleanup)[Symbol.iterator]().next();
    if (!cleaned.done) return { ...state, ...cleaned.value };
  }
  return { ...state, ...end };
}
