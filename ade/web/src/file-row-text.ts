export type Place = { row: number; column: number };
/** From one character to another; a column past its row stands for the row's end. */
export type RowSpan = { from: Place; to: Place };

export function spanText({ from, to }: RowSpan, line: (row: number) => string) {
  const lines: string[] = [];
  for (let row = from.row; row <= to.row; row++) {
    const text = line(row);
    lines.push(text.slice(row === from.row ? from.column : 0, row === to.row ? to.column : undefined));
  }
  return lines.join("\n");
}
