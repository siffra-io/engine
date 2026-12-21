/**
 * The engine's language, the bytes of one message (engine/SPEC.md R110):
 * a 16-byte header, the text table, then sections that each start on an
 * 8-byte line. Every number is little-endian.
 */

/** "GE2" and the format's version byte (R110, R120). */
const MARK = [0x47, 0x45, 0x32] as const;
export const VERSION = 1;
export const HEADER = 16;

/** The next multiple of 8 (R110). */
export const line = (at: number): number => (at + 7) & ~7;

/** A message that doesn't read the way R110 says. */
export class WireError extends Error {
  constructor(what: string) {
    super(`wire: ${what}`);
    this.name = 'WireError';
  }
}

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });

/** Writes one message: the body as it goes, and each piece of text once into the text table. */
export class ByteWriter {
  private body = new Uint8Array(256);
  private view = new DataView(this.body.buffer);
  private at = 0;
  private readonly texts: Uint8Array[] = [];
  private readonly seen = new Map<string, number>();

  private room(more: number): void {
    if (this.at + more <= this.body.length) return;
    const next = new Uint8Array(Math.max(this.body.length * 2, this.at + more));
    next.set(this.body);
    this.body = next;
    this.view = new DataView(next.buffer);
  }

  u8(value: number): void {
    this.room(1);
    this.view.setUint8(this.at, value);
    this.at += 1;
  }

  u32(value: number): void {
    this.room(4);
    this.view.setUint32(this.at, value, true);
    this.at += 4;
  }

  i32(value: number): void {
    this.room(4);
    this.view.setInt32(this.at, value, true);
    this.at += 4;
  }

  u64(value: bigint): void {
    this.room(8);
    this.view.setBigUint64(this.at, value, true);
    this.at += 8;
  }

  f64(value: number): void {
    this.room(8);
    this.view.setFloat64(this.at, value, true);
    this.at += 8;
  }

  bytes(bytes: Uint8Array): void {
    this.room(bytes.length);
    this.body.set(bytes, this.at);
    this.at += bytes.length;
  }

  /** A piece of text, as its 4-byte number in the text table (R111). */
  text(text: string): void {
    let number = this.seen.get(text);
    if (number === undefined) {
      number = this.texts.length;
      this.texts.push(encoder.encode(text));
      this.seen.set(text, number);
    }
    this.u32(number);
  }

  /** Zeros to the next 8-byte line; the body starts on one. */
  align(): void {
    const next = line(this.at);
    this.room(next - this.at);
    this.body.fill(0, this.at, next);
    this.at = next;
  }

  /** One section (R110): an 8-byte frame (length, part byte, three zeros), the content, then zeros to a line. */
  section(part: number, content: (w: ByteWriter) => void): void {
    this.align();
    const frame = this.at;
    this.u32(0);
    this.u8(part);
    this.u8(0);
    this.u8(0);
    this.u8(0);
    const start = this.at;
    content(this);
    this.view.setUint32(frame, this.at - start, true);
    this.align();
  }

  /** The whole message: header, text table, body (R110). */
  finish(kind: number, request: number): ArrayBuffer {
    this.align();
    const words = this.texts.reduce((n, t) => n + t.length, 0);
    const table = line(8 + 4 * this.texts.length + words);
    const length = table + this.at;
    const out = new ArrayBuffer(HEADER + length);
    const bytes = new Uint8Array(out);
    const view = new DataView(out);
    bytes.set(MARK, 0);
    view.setUint8(3, VERSION);
    view.setUint16(4, kind, true);
    view.setUint16(6, 0, true);
    view.setUint32(8, request, true);
    view.setUint32(12, length, true);
    view.setUint32(HEADER, this.texts.length, true);
    let at = HEADER + 4;
    let end = 0;
    view.setUint32(at, 0, true);
    at += 4;
    for (const text of this.texts) {
      end += text.length;
      view.setUint32(at, end, true);
      at += 4;
    }
    for (const text of this.texts) {
      bytes.set(text, at);
      at += text.length;
    }
    bytes.set(this.body.subarray(0, this.at), HEADER + table);
    return out;
  }
}

export interface Header {
  readonly kind: number;
  readonly request: number;
}

/**
 * Reads one message, every read checked. Lanes are read in place: `view`
 * hands out typed arrays over the message's own buffer.
 */
export class ByteReader {
  private constructor(
    private readonly buffer: ArrayBuffer,
    private readonly view: DataView,
    private at: number,
    private readonly end: number,
    readonly texts: readonly string[],
  ) {}

  /** Reads the header and the text table, leaving the reader at the first section. */
  static open(buffer: ArrayBuffer): { header: Header; reader: ByteReader } {
    const view = new DataView(buffer);
    const bytes = new Uint8Array(buffer);
    if (
      buffer.byteLength < HEADER ||
      bytes[0] !== MARK[0] ||
      bytes[1] !== MARK[1] ||
      bytes[2] !== MARK[2] ||
      bytes[3] !== VERSION
    )
      throw new WireError('not a GE2 message');
    const kind = view.getUint16(4, true);
    const flags = view.getUint16(6, true);
    const request = view.getUint32(8, true);
    const length = view.getUint32(12, true);
    if (flags !== 0 || HEADER + length !== buffer.byteLength) throw new WireError('bad header');
    const count = view.getUint32(HEADER, true);
    const words = HEADER + 8 + 4 * count;
    if (words > buffer.byteLength) throw new WireError('text table');
    // The offsets start at 0 (R111): the first text begins right after them.
    if (view.getUint32(HEADER + 4, true) !== 0) throw new WireError('text table');
    const texts: string[] = [];
    let start = 0;
    for (let i = 0; i < count; i++) {
      const stop = view.getUint32(HEADER + 8 + 4 * i, true);
      if (stop < start || words + stop > buffer.byteLength) throw new WireError('text table');
      texts.push(decoder.decode(bytes.subarray(words + start, words + stop)));
      start = stop;
    }
    const total = count === 0 ? 0 : view.getUint32(HEADER + 4 * count + 4, true);
    const reader = new ByteReader(buffer, view, line(words + total), buffer.byteLength, texts);
    return { header: { kind, request }, reader };
  }

  get left(): number {
    return this.end - this.at;
  }

  get done(): boolean {
    return this.at === this.end;
  }

  private take(count: number): number {
    if (count > this.left) throw new WireError('short message');
    const at = this.at;
    this.at += count;
    return at;
  }

  u8(): number {
    return this.view.getUint8(this.take(1));
  }

  peek(): number {
    if (this.left === 0) throw new WireError('short message');
    return this.view.getUint8(this.at);
  }

  u16(): number {
    return this.view.getUint16(this.take(2), true);
  }

  u32(): number {
    return this.view.getUint32(this.take(4), true);
  }

  i32(): number {
    return this.view.getInt32(this.take(4), true);
  }

  u64(): bigint {
    return this.view.getBigUint64(this.take(8), true);
  }

  f64(): number {
    return this.view.getFloat64(this.take(8), true);
  }

  bytes(count: number): Uint8Array {
    return new Uint8Array(this.buffer.slice(this.take(count), this.at));
  }

  text(): string {
    const number = this.u32();
    const text = this.texts[number];
    if (text === undefined) throw new WireError(`no text ${String(number)}`);
    return text;
  }

  /** A count of things, each at least `each` bytes long. */
  count(each = 1): number {
    const count = this.u32();
    if (count * Math.max(each, 1) > this.left) throw new WireError('count past the message');
    return count;
  }

  skipToLine(): void {
    const next = line(this.at);
    if (next > this.end) throw new WireError('short message');
    this.at = next;
  }

  /** `count` 4-byte numbers read in place (the reader sits on an 8-byte line). */
  u32s(count: number): Uint32Array {
    return new Uint32Array(this.buffer, this.take(count * 4), count);
  }

  u8s(count: number): Uint8Array {
    return new Uint8Array(this.buffer, this.take(count), count);
  }

  f64s(count: number): Float64Array {
    return new Float64Array(this.buffer, this.take(count * 8), count);
  }

  /** The next section: its part byte and a reader for its content alone. */
  section(): { part: number; content: ByteReader } | null {
    if (this.done) return null;
    const length = this.u32();
    const part = this.u8();
    if (this.u8() !== 0 || this.u8() !== 0 || this.u8() !== 0 || length > this.left) throw new WireError('bad section');
    const content = new ByteReader(this.buffer, this.view, this.at, this.at + length, this.texts);
    this.at = Math.min(line(this.at + length), this.end);
    return { part, content };
  }

  /** Every byte of a section's content must have been read. */
  finish(): void {
    if (!this.done) throw new WireError('bytes left in a section');
  }
}
