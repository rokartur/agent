/** Only internal reason codes cross the worker boundary. Document contents and input never do. */
export class PreviewError extends Error {
  readonly code: string;
  constructor({ code }: { code: string }) {
    super(code);
    this.code = code;
  }
}

export const isPreviewError = (error: unknown): error is PreviewError => error instanceof PreviewError;
