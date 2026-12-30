/**
 * The engine's wasm: one document behind a handle. Requests go in as bytes (R110) and answers come back as bytes,
 * copied once out of linear memory into their own buffer so they can be transferred.
 */

interface Exports {
  readonly memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  engine_new(): number;
  engine_free(engine: number): void;
  engine_answer(engine: number, ptr: number, len: number, answerLen: number): number;
}

/**
 * An address in linear memory as wasm gave it. Wasm hands an address over as a signed 32-bit number, so past 2 GB it
 * arrives below zero, and memory goes to 4 GB. Every address from the engine is read through this.
 */
const address = (given: number): number => given >>> 0;

/** One engine and its document. */
export interface Engine {
  /** Answers one request's bytes with the answer's bytes. */
  answer(request: ArrayBuffer): ArrayBuffer;
  /** Linear memory in bytes. */
  readonly memoryBytes: number;
  /** Frees the document. The engine answers nothing after this. */
  free(): void;
}

/** What a formatter is asked to write (R238): which kind of value the engine's number stands for. */
export const FORMAT_NUMBER = 0;
export const FORMAT_DATE = 1;
export const FORMAT_TIME = 2;
export const FORMAT_DATE_TIME = 3;
export const FORMAT_DURATION = 4;
export const FORMAT_TEXT = 5;

/**
 * Writes a value in a number format code, for TEXT and FIXED (R238). `kind` is one of the `FORMAT_*` kinds; `value`
 * is the number (days or milliseconds, R88) and `text` the text for `FORMAT_TEXT`. `now` is the run's clock;
 * `fromCell` is true when the code is the format of the cell the value was read from. Answers `null` when the code
 * is not a format. It runs on the engine's thread and must never call the engine.
 */
export type Formatter = (
  code: string,
  kind: number,
  value: number,
  text: string,
  now: number,
  fromCell: boolean,
) => string | null;

/** What the engine asks of its host. */
export interface Host {
  /** The clock in milliseconds that times the recalculation budget and the time guard (R90, R187). */
  now?: () => number;
  /** The number formatter. Without one, TEXT and FIXED answer as if no code were a format. */
  format?: Formatter;
}

/** `env.format`'s kind, with this bit set when the code is the format of the cell the value was read from. */
const FROM_CELL = 8;

/**
 * The engine has no number formatter (R238): for TEXT and FIXED it calls `env.format` with a code and a value, and
 * reads the text back with `env.format_read`. Both answer at once and never call the engine. `memory` is the
 * instance's, known once it is made.
 */
export function formatImports(
  memory: () => WebAssembly.Memory | undefined,
  formatter: Formatter = () => null,
): {
  format(
    codeAt: number,
    codeLength: number,
    kind: number,
    value: number,
    textAt: number,
    textLength: number,
    clock: number,
  ): number;
  format_read(into: number): void;
} {
  const decoder = new TextDecoder();
  const encoder = new TextEncoder();
  let kept = new Uint8Array(0);
  const read = (at: number, length: number): string => {
    const buffer = memory()?.buffer;
    return buffer && length > 0 ? decoder.decode(new Uint8Array(buffer, address(at), length)) : '';
  };
  return {
    format(codeAt, codeLength, kind, value, textAt, textLength, clock) {
      const shown = formatter(
        read(codeAt, codeLength),
        kind & ~FROM_CELL,
        value,
        read(textAt, textLength),
        clock,
        (kind & FROM_CELL) !== 0,
      );
      if (shown === null) return -1;
      kept = encoder.encode(shown);
      return kept.byteLength;
    },
    format_read(into) {
      const buffer = memory()?.buffer;
      if (buffer) new Uint8Array(buffer, address(into), kept.byteLength).set(kept);
    },
  };
}

/** Makes an engine with an empty document from the engine's `.wasm` bytes or compiled module. */
export async function instantiateEngine(source: BufferSource | WebAssembly.Module, host: Host = {}): Promise<Engine> {
  // Known once the instance is made; the imports read it only when the engine calls them.
  const made: { memory?: WebAssembly.Memory } = {};
  const now = host.now ?? (() => performance.now());
  const imports = { env: { now, ...formatImports(() => made.memory, host.format) } };
  const instance =
    source instanceof WebAssembly.Module
      ? await WebAssembly.instantiate(source, imports)
      : (await WebAssembly.instantiate(source, imports)).instance;
  const x = instance.exports as unknown as Exports;
  made.memory = x.memory;
  let engine = x.engine_new();
  return {
    get memoryBytes() {
      return x.memory.buffer.byteLength;
    },
    answer(request) {
      if (engine === 0) throw new Error('This engine was freed.');
      const length = request.byteLength;
      const at = address(x.alloc(length));
      new Uint8Array(x.memory.buffer, at, length).set(new Uint8Array(request));
      const lengthAt = address(x.alloc(4));
      const answerAt = address(x.engine_answer(engine, at, length, lengthAt));
      // Memory can grow during the call: read the buffer again.
      const size = new DataView(x.memory.buffer).getUint32(lengthAt, true);
      const answer = x.memory.buffer.slice(answerAt, answerAt + size);
      x.dealloc(answerAt, size);
      x.dealloc(at, length);
      x.dealloc(lengthAt, 4);
      return answer;
    },
    free() {
      if (engine !== 0) x.engine_free(engine);
      engine = 0;
    },
  };
}
