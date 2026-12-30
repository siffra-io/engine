import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FORMAT_NUMBER, formatImports, instantiateEngine, type Host } from './engine.ts';
import { createSheet } from './sheet.ts';

// Built by `pnpm build`.
const wasm = readFileSync(new URL('../dist/siffra_engine.wasm', import.meta.url));

const PAGE = 65_536;
const HALF = 2 ** 31;

/**
 * Makes the next engines hold 2 GB before they allocate anything, so every address they give is past 2 GB. The pages
 * are never written, so the system lends them without taking real memory.
 */
function pastHalf(): void {
  const instantiate = WebAssembly.instantiate as (
    module: WebAssembly.Module,
    imports: object,
  ) => Promise<WebAssembly.Instance>;
  vi.spyOn(WebAssembly, 'instantiate').mockImplementation((async (module: WebAssembly.Module, imports: object) => {
    const instance = await instantiate(module, imports);
    (instance.exports['memory'] as WebAssembly.Memory).grow(HALF / PAGE);
    return instance;
  }) as unknown as typeof WebAssembly.instantiate);
}

const host: Host = {
  format: (code, kind, value, text) => `${code}|${kind === FORMAT_NUMBER ? value.toFixed(2) : text}|é`,
};

/** What a person could ask of a sheet: values, formulas, a list and text written by the formatter. */
async function answers(module: WebAssembly.Module): Promise<unknown[]> {
  const sheet = await createSheet(module, host);
  sheet.set('A1', 21);
  sheet.set('A2', '=A1*2');
  sheet.set('B1', 'hello');
  sheet.set('B2', '=TEXT(A1,"0.00")');
  sheet.set('B3', '=TEXT(B1,"@")');
  sheet.set('C1', '=SEQUENCE(200,3)');
  return ['A1', 'A2', 'B1', 'B2', 'B3', 'C1'].map((cell) => sheet.get(cell));
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('an engine with more than 2 GB', () => {
  it('answers as one with little memory does', async () => {
    const module = await WebAssembly.compile(wasm);
    const small = await answers(module);
    expect(small.slice(0, 5)).toEqual([21, 42, 'hello', '0.00|21.00|é', '@|hello|é']);
    pastHalf();
    expect(await answers(module)).toEqual(small);
    expect((await instantiateEngine(module)).memoryBytes).toBeGreaterThan(HALF);
  });

  it('reads and writes the formatter’s text past 2 GB', () => {
    const memory = new WebAssembly.Memory({ initial: HALF / PAGE + 1 });
    const { format, format_read } = formatImports(
      () => memory,
      (code) => `<${code}>`,
    );
    const bytes = new Uint8Array(memory.buffer);
    bytes.set(new TextEncoder().encode('0.0'), HALF + 8);
    // Wasm hands an address over as a signed number: past 2 GB it is below zero.
    const signed = (address: number): number => address | 0;
    expect(signed(HALF + 8)).toBeLessThan(0);
    const length = format(signed(HALF + 8), 3, FORMAT_NUMBER, 1, signed(HALF), 0, 0);
    expect(length).toBe(5);
    format_read(signed(HALF + 64));
    expect(new TextDecoder().decode(bytes.subarray(HALF + 64, HALF + 69))).toBe('<0.0>');
  });
});
