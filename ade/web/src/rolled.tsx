import { RollingNumber } from "@rokartur/ui/rolling-number";

/** A count that changes now and then, as "3" or "99+". Never a running clock or a number that changes in a stream. */
export function Rolled({ value }: { value: number | string }) {
  const text = String(value);
  return (
    <span className="inline-flex">
      <span className="sr-only">{text}</span>
      <RollingNumber text={text} />
    </span>
  );
}
