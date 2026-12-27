// What a page's world keeps for the window: the objects the host may ask for again, by number.
const kept = (globalThis.__adeKept ??= { next: 1, all: new Map() });
const keep = (value, group) => {
  const number = kept.next++;
  kept.all.set(number, { value, group });
  return number;
};
const thrown = (error) => {
  const said = error instanceof Error;
  const description = said ? `${error.name}: ${error.message}${error.stack ? `\n${error.stack}` : ""}` : String(error);
  const exception = { type: said ? "object" : typeof error, description };
  if (!said) exception.value = error;
  return JSON.stringify({ exceptionDetails: { text: "Uncaught", exception } });
};
/** `value` as the protocol writes a result: by value, or by a number the host can name it with. */
const answer = (value, byValue, group) => {
  const type = value === null ? "object" : typeof value;
  const result = { type };
  if (value === null) result.subtype = "null";
  if (type === "number" && (!Number.isFinite(value) || Object.is(value, -0))) {
    result.unserializableValue = Object.is(value, -0) ? "-0" : String(value);
  } else if (type === "bigint") {
    result.unserializableValue = `${value}n`;
  } else if (value === null || type === "string" || type === "number" || type === "boolean") {
    result.value = value;
  } else if (type === "object" || type === "function" || type === "symbol") {
    if (byValue) {
      if (type === "symbol") throw new Error("Object couldn't be returned by value");
      result.value = JSON.parse(JSON.stringify(value) ?? "{}");
    } else {
      result.number = keep(value, group);
      result.description = String(value?.constructor?.name ?? type);
    }
  }
  return JSON.stringify({ result });
};
