// Where each line of a very large text file starts and ends, built chunk by chunk as the bytes arrive (T3's
// largeText.worker.ts). Offsets are bytes; a row is decoded only when it scrolls into view.

/** T3's `LARGE_TEXT_MAX_ROWS`. */
export const MAX_LINES = 5_000_000;

export class LineIndex {
  // The viewer caps its source at 256 MiB. A 32-bit byte offset suffices
  // even when a chunk ends exactly at the limit.
  private starts = new Uint32Array(1024);
  /** The end of each closed line, before its line break. */
  private ends = new Uint32Array(1024);
  /** Closed lines; the open last line is `closed`. */
  private closed = 0;
  private total = 0;
  /** Where a `\r` that may start a CRLF stands, or -1. */
  private cr = -1;
  truncated = false;
  private done = false;

  constructor(private readonly max = MAX_LINES) {}

  push(chunk: Uint8Array) {
    for (let i = 0; i < chunk.length && !this.truncated; i++) {
      if (this.closed >= this.max) {
        this.truncated = true;
        break;
      }
      const at = this.total + i;
      const byte = chunk[i]!;
      if (this.cr >= 0) {
        const cr = this.cr;
        this.cr = -1;
        if (byte === 0x0a) {
          this.close(cr, at + 1);
          continue;
        }
        // A lone `\r` ended the line.
        this.close(cr, cr + 1);
        if (this.closed >= this.max) {
          this.truncated = true;
          break;
        }
      }
      if (byte === 0x0a) this.close(at, at + 1);
      else if (byte === 0x0d) this.cr = at;
    }
    this.total += chunk.length;
  }

  finish() {
    if (this.cr >= 0 && !this.truncated) this.close(this.cr, this.cr + 1);
    this.cr = -1;
    this.done = true;
  }

  private close(end: number, next: number) {
    if (this.closed + 1 >= this.max) {
      // Only a subsequent byte, possibly in the next chunk, proves truncation.
      this.ends[this.closed] = end;
      this.closed++;
      return;
    }
    if (this.closed + 1 >= this.starts.length) {
      const grow = (old: Uint32Array) => {
        const next = new Uint32Array(Math.min(this.max, old.length * 2));
        next.set(old);
        return next;
      };
      this.starts = grow(this.starts);
      this.ends = grow(this.ends);
    }
    this.ends[this.closed] = end;
    this.closed++;
    this.starts[this.closed] = next;
  }

  /** Lines so far. A final line break does not open an empty last line; an empty file has one empty line. */
  get count() {
    if (this.closed >= this.max) return this.closed;
    const open = this.closed === 0 || this.starts[this.closed]! < this.total;
    return this.closed + (open ? 1 : 0);
  }

  get bytes() {
    return this.total;
  }

  get complete() {
    return this.done;
  }

  /** The byte range of line `line` without its line break. */
  range(line: number): [number, number] {
    const start = this.starts[line] ?? this.total;
    const end = line < this.closed ? this.ends[line]! : this.total;
    return [start, Math.max(start, end)];
  }
}
