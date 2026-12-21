import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { createSheet } from './sheet.ts';

// Built by `pnpm build`.
const wasm = readFileSync(new URL('../dist/siffra_engine.wasm', import.meta.url));

describe('a sheet', () => {
  it('writes cells and reads their values back', async () => {
    const sheet = await createSheet(wasm);
    sheet.set('A1', 21);
    sheet.set('A2', '=A1*2');
    sheet.set('B1', 'hello');
    sheet.set('B2', true);
    sheet.set('C1', '=A1/0');
    expect(sheet.get('A2')).toBe(42);
    expect(sheet.get('B1')).toBe('hello');
    expect(sheet.get('B2')).toBe(true);
    expect(sheet.get('C1')).toEqual({ error: '#DIV/0!' });
    expect(sheet.get('D9')).toBe(null);
    sheet.set('A1', 1);
    expect(sheet.get('A2')).toBe(2);
  });

  it('answers lists and arrays as rows', async () => {
    const sheet = await createSheet(wasm);
    sheet.set('A1', '=SEQUENCE(2,2)');
    expect(sheet.get('A1')).toEqual([
      [1, 2],
      [3, 4],
    ]);
    expect(sheet.evaluate('SUM(A1)')).toBe(10);
    expect(sheet.evaluate('=LET(x,3,x*x)')).toBe(9);
  });

  it('refuses what is not a cell reference', async () => {
    const sheet = await createSheet(wasm);
    expect(() => sheet.set('A0', 1)).toThrow('Not a cell reference');
  });
});
