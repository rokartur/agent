declare module "ade-heif-decoder" {
  interface Frame {
    is_primary(): boolean;
    get_width(): number;
    get_height(): number;
    display(buffer: ImageData, done: (result: ImageData | null) => void): void;
    free(): void;
  }
  export default function build(): {
    HeifDecoder: new () => { decoder: number; decode(bytes: ArrayBuffer): Frame[] };
    heif_context_free(handle: number): void;
  };
}
