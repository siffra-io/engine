import { ByteWriter, WireError } from './bytes.ts';

/** Inputs to one calculation; the offset is minutes east of UTC. */
export interface RecalcContext {
  readonly utcMillis: number;
  readonly offsetMinutes: number;
  readonly seed: bigint;
}

/** Optional part 1; existing requests without it retain their original bytes. */
export function writeRecalcContext(writer: ByteWriter, context: RecalcContext): void {
  const local = context.utcMillis + context.offsetMinutes * 60_000;
  const earliest = -719_162 * 86_400_000;
  const latest = 2_932_897 * 86_400_000;
  if (
    !Number.isInteger(context.utcMillis) ||
    !Number.isInteger(context.offsetMinutes) ||
    context.offsetMinutes < -2_147_483_648 ||
    context.offsetMinutes > 2_147_483_647 ||
    !(context.utcMillis >= earliest && context.utcMillis < latest && local >= earliest && local < latest) ||
    context.seed < 0n ||
    context.seed > 0xffff_ffff_ffff_ffffn
  ) {
    throw new WireError('recalculation context');
  }
  writer.section(1, (part) => {
    part.f64(context.utcMillis);
    part.i32(context.offsetMinutes);
    part.u64(context.seed);
  });
}
