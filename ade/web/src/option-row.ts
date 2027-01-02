/** A row that answers a question, as T3 Code draws its options. */
export const OPTION_ROW = "flex w-full items-start gap-2.5 rounded-md py-1.5 ps-1.5 text-start transition-colors";

export const optionTone = (selected: boolean, busy: boolean) => [
  selected ? "text-foreground" : "text-foreground/70 hover:bg-surface-muted/60",
  busy ? "cursor-not-allowed opacity-50" : "cursor-pointer",
];
