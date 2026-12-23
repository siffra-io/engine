import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { FIXTURES } from './fixtures.ts';
import { readReply, writeRequest } from './messages.ts';

/**
 * The client and the engine write the same bytes for every request, and the app
 * reads every answer the engine wrote (`pnpm wire:fixtures` makes them).
 */
const file = (name: string) => {
  const bytes = readFileSync(new URL(`./fixtures/engine/${name}`, import.meta.url));
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
};

describe('wire fixtures', () => {
  FIXTURES.forEach(({ name, request }, i) => {
    it(`${name}: the request matches the engine's bytes`, () => {
      const ours = new Uint8Array(writeRequest(request, i + 1));
      expect(ours).toEqual(new Uint8Array(file(`${name}.request.bin`)));
    });
    it(`${name}: the answer reads back`, () => {
      const { id, reply } = readReply(file(`${name}.answer.bin`));
      expect(id).toBe(i + 1);
      expect(reply.kind).toBe(request.kind === 'recalcVolatile' ? reply.kind : request.kind);
    });
  });
  it('14-ask-error-reasons: reads each reason and the trace (R141)', () => {
    const { reply } = readReply(file('14-ask-error-reasons.answer.bin'));
    if (reply.kind !== 'ask') throw new Error('an ask');
    const errors = reply.answers.map((answer) =>
      answer.ok && answer.value.q === 'cellInfo' ? answer.value.info.error : null,
    );
    expect(errors.map((e) => e?.reason?.code)).toEqual(['unknown_name', 'unknown_name', 'a1_in_table']);
    expect(errors[0]?.reason?.values).toEqual([{ kind: 'text', value: 'SUMM' }]);
    expect(errors[2]?.reason?.values).toEqual([{ kind: 'text', value: 'A1' }]);
    expect(errors.map((e) => e?.trace.length)).toEqual([1, 3, 1]);
    expect(errors.map((e) => e?.cut)).toEqual([false, false, false]);
  });
  it('31, 32: open refuses what is not a file and opens a golden one (R199)', () => {
    const refused = readReply(file('31-open-not-a-file.answer.bin')).reply;
    if (refused.kind !== 'open') throw new Error('an open');
    expect(refused.result.ok ? null : refused.result.refused.error).toBe('not_a_grid_file');
    const opened = readReply(file('32-open.answer.bin')).reply;
    if (opened.kind !== 'open') throw new Error('an open');
    expect(opened.result).toEqual({ ok: true, value: { major: 0, minor: 6, results: 'none', kept: 0, atRisk: 0 } });
  });
  it('40-ask-outline-sheets: each sheet in tab order with hidden and colour (R217)', () => {
    const { reply } = readReply(file('40-ask-outline-sheets.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    expect(answer.value.outline.sheets).toEqual([
      { id: 1, name: 'Tabs', hidden: true, color: 'tab-blue', locked: false },
      { id: 0, name: 'Plan', hidden: false, color: null, locked: false },
    ]);
  });
  it('42-ask-outline-sizes: each block with the sizes set on its lines (R220)', () => {
    const { reply } = readReply(file('42-ask-outline-sizes.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    const sized = answer.value.outline.blocks.find((block) => block.name === 'Sized');
    expect(sized?.rowSizes).toEqual([
      [0, 6],
      [4, 255],
    ]);
    expect(sized?.columnSizes).toEqual([[2, 20]]);
    const others = answer.value.outline.blocks.filter((block) => block.name !== 'Sized');
    expect(others.every((block) => block.rowSizes.length === 0 && block.columnSizes.length === 0)).toBe(true);
  });
  it('45-ask-outline-locks: the locked block and the locked sheet (R223)', () => {
    const { reply } = readReply(file('45-ask-outline-locks.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    const { blocks, sheets } = answer.value.outline;
    expect(blocks.filter((block) => block.locked).map((block) => block.name)).toEqual(['Loan']);
    expect(sheets.filter((sheet) => sheet.locked).map((sheet) => sheet.name)).toEqual(['Rates']);
  });
  it('44 to 48: set_access answers ok, and someone else unlocking is owner_only (R221)', () => {
    for (const name of ['44-set-access-other', '47-set-access-editing', '48-set-access-owner']) {
      const { reply } = readReply(file(`${name}.answer.bin`));
      expect(reply).toEqual({ kind: 'setAccess', result: { ok: true, value: null } });
    }
    const { reply } = readReply(file('46-apply-unlock-refused.answer.bin'));
    if (reply.kind !== 'apply') throw new Error('an apply');
    expect(reply.result.ok ? null : reply.result.refused.error).toBe('owner_only');
  });
  it('49 and 50: set_settings flags the change and the outline carries the Object (R224)', () => {
    const applied = readReply(file('49-apply-settings.answer.bin')).reply;
    if (applied.kind !== 'apply' || !applied.result.ok) throw new Error('an apply');
    expect(applied.result.value.changed.settings).toBe(true);
    expect(applied.result.value.changed.blocks).toEqual([]);
    const { reply } = readReply(file('50-ask-outline-settings.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    expect(answer.value.outline.settings.map(([key]) => key)).toEqual(['colors', 'font', 'size', 'table_look']);
    expect(answer.value.outline.settings[1]).toEqual(['font', { kind: 'text', value: 'Geist' }]);
  });
  it('51 to 54: a named style, a look based on it, its uses, and its removal (R225 to R227)', () => {
    const applied = readReply(file('51-apply-named-style.answer.bin')).reply;
    if (applied.kind !== 'apply' || !applied.result.ok) throw new Error('an apply');
    expect(applied.result.value.changed.namedStyles).toBe(true);
    const named = applied.result.value.made.find((made) => made.kind === 'namedStyle');
    expect(named?.id).toBe(1n);
    const asked = readReply(file('52-ask-named-styles.answer.bin')).reply;
    if (asked.kind !== 'ask') throw new Error('an ask');
    const [outline, uses, missing] = asked.answers;
    if (!outline?.ok || outline.value.q !== 'outline') throw new Error('an outline');
    const [style] = outline.value.outline.namedStyles;
    expect(style).toMatchObject({ id: 1, name: 'Input', removed: false });
    const based = outline.value.outline.styles.filter((look) => look.basedOn === 1);
    expect(based.map((look) => look.parts[0])).toEqual([[['weight', { kind: 'text', value: 'bold' }]]]);
    expect(uses?.ok && uses.value.q === 'namedStyleUses' ? [uses.value.slots, uses.value.lines] : null).toEqual([
      1n,
      0n,
    ]);
    expect(missing?.ok ? null : missing?.refused.error).toBe('missing_named_style');
    const { reply } = readReply(file('54-ask-outline-removed-style.answer.bin'));
    const after = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!after?.ok || after.value.q !== 'outline') throw new Error('an outline');
    expect(after.value.outline.namedStyles).toEqual([{ ...style, removed: true }]);
    expect(after.value.outline.styles.filter((look) => look.basedOn === 1)).toHaveLength(1);
  });
  it('56-ask-outline-line-styles: each block with the look its lines hold themselves (R229)', () => {
    const { reply } = readReply(file('56-ask-outline-line-styles.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    const painted = answer.value.outline.blocks.find((block) => block.name === 'Painted');
    const look = painted?.rowStyles[0]?.[1];
    expect(answer.value.outline.styles.some((style) => style.id === look)).toBe(true);
    expect(painted?.rowStyles).toEqual([
      [0, look],
      [4, look],
    ]);
    // Column C holds the look; B2's own style is a cell's, so it isn't a line's.
    expect(painted?.columnStyles).toEqual([[2, look]]);
    const others = answer.value.outline.blocks.filter((block) => block.name !== 'Painted');
    expect(others.every((block) => block.rowStyles.length === 0 && block.columnStyles.length === 0)).toBe(true);
  });
  it('61 and 62: calculated fields are applied, and the outline gives each formula (R239)', () => {
    const applied = readReply(file('61-apply-field-formulas.answer.bin')).reply;
    if (applied.kind !== 'apply' || !applied.result.ok) throw new Error('an apply');
    const { reply } = readReply(file('62-ask-outline-field-formulas.answer.bin'));
    const answer = reply.kind === 'ask' ? reply.answers[0] : undefined;
    if (!answer?.ok || answer.value.q !== 'outline') throw new Error('an outline');
    const { blocks } = answer.value.outline;
    const formulas = blocks.filter((block) => block.fieldFormulas.length > 0);
    expect(formulas.map((block) => [block.name, block.fieldFormulas])).toEqual([
      ['Priced', [{ field: 2, text: '=[@Qty]*2' }]],
      ['Copied', [{ field: 2, text: '=[@Qty]+1' }]],
    ]);
    const refused = readReply(file('63-apply-calculated-field.answer.bin')).reply;
    if (refused.kind !== 'apply') throw new Error('an apply');
    expect(refused.result.ok ? null : refused.result.refused.error).toBe('calculated_field');
  });
  it('64 to 66: a running balance starts from the opening row, and a wrong distance is refused (R241, R242)', () => {
    const applied = readReply(file('64-apply-running-balance.answer.bin')).reply;
    if (applied.kind !== 'apply' || !applied.result.ok) throw new Error('an apply');
    const { reply } = readReply(file('65-ask-running-balance.answer.bin'));
    if (reply.kind !== 'ask') throw new Error('answers');
    expect(
      reply.answers.map((answer) => (answer.ok && answer.value.q === 'evaluate' ? answer.value.value : null)),
    ).toEqual([
      { kind: 'number', value: 103 },
      { kind: 'number', value: 107 },
    ]);
    const refused = readReply(file('66-apply-invalid-neighbour.answer.bin')).reply;
    if (refused.kind !== 'apply') throw new Error('an apply');
    expect(refused.result.ok ? null : refused.result.refused.error).toBe('invalid_neighbour');
  });
  it('08-save: answers the file and the parts it left out (R199)', () => {
    const { reply } = readReply(file('08-save.answer.bin'));
    if (reply.kind !== 'save' || !reply.result.ok) throw new Error('a saved file');
    expect(new TextDecoder().decode(reply.result.value.bytes.slice(0, 4))).toBe('GRID');
    expect(reply.result.value.leftOut).toBe(0);
  });
  it('refuses an answer whose text table does not start at 0', () => {
    const name = FIXTURES[0]?.name ?? '';
    const bytes = file(`${name}.answer.bin`);
    new DataView(bytes).setUint32(20, 1, true);
    expect(() => readReply(bytes)).toThrow('text table');
  });
});
