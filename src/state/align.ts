import type { LyricLine, LyricWord } from '../types';

export interface AlignOptions {
  /** 单次边界吸附允许的最大位移（毫秒），默认 300。 */
  maxShiftMs?: number;
}

export const DEFAULT_MAX_SHIFT_MS = 300;

function clampTime(ms: number, durationMs: number): number {
  if (!Number.isFinite(ms)) return 0;
  return Math.max(0, Math.min(ms, durationMs));
}

/** peaks 索引换算：idx = round(t_ms / durationMs * (peaks.length - 1))。 */
function peakIndex(timeMs: number, durationMs: number, length: number): number {
  return Math.round((timeMs / durationMs) * (length - 1));
}

function timeAtIndex(index: number, durationMs: number, length: number): number {
  return Math.round((index / (length - 1)) * durationMs);
}

/** 在 [loMs, hiMs] 映射到的 peak 索引区间里找能量最低点，返回其对应毫秒。 */
function valleyTime(
  loMs: number,
  hiMs: number,
  peaks: number[],
  durationMs: number,
): number | null {
  const from = Math.max(0, Math.min(peakIndex(loMs, durationMs, peaks.length), peaks.length - 1));
  const to = Math.max(0, Math.min(peakIndex(hiMs, durationMs, peaks.length), peaks.length - 1));
  if (from > to) return null;
  let best = from;
  for (let i = from + 1; i <= to; i += 1) {
    if (peaks[i] < peaks[best]) best = i;
  }
  return timeAtIndex(best, durationMs, peaks.length);
}

/**
 * 一键自动匹配（本地能量吸附）：把每个词的前半段谷值作为 start 候选、
 * 后半段谷值作为 end 候选；位移超过 maxShiftMs 则保留原值。
 * 只建议时间，不修改 reviewed；行边界随词刷新。
 */
export function autoAlignLine(
  line: LyricLine,
  voicePeaks: number[],
  durationMs: number,
  opts: AlignOptions = {},
): LyricLine {
  if (voicePeaks.length === 0 || durationMs <= 0) return line;
  const maxShift = opts.maxShiftMs ?? DEFAULT_MAX_SHIFT_MS;
  let changed = false;

  const words = line.words.map((word: LyricWord, i: number): LyricWord => {
    const origStart = word.startMs;
    const origEnd = word.endMs;
    const mid = Math.floor((origStart + origEnd) / 2);

    let startMs = origStart;
    let endMs = origEnd;
    const startValley = valleyTime(origStart, mid, voicePeaks, durationMs);
    if (startValley !== null && Math.abs(startValley - origStart) <= maxShift) {
      startMs = startValley;
    }
    const endValley = valleyTime(mid, origEnd, voicePeaks, durationMs);
    if (endValley !== null && Math.abs(endValley - origEnd) <= maxShift) {
      endMs = endValley;
    }

    // 钳制到 [0, durationMs]，且不得越过相邻词的既有边界。
    const lo = prevEnd(line, i, durationMs);
    const hi = Math.min(durationMs, nextStart(line, i, durationMs));
    startMs = clampTime(startMs, durationMs);
    endMs = clampTime(endMs, durationMs);
    if (startMs < lo) startMs = lo;
    if (endMs > hi) endMs = hi;

    // 谷值重合或越界时整词回退，保证 start < end 与单调性。
    if (startMs >= endMs || startMs < lo || endMs > hi) {
      startMs = origStart;
      endMs = origEnd;
    }
    startMs = clampTime(startMs, durationMs);
    endMs = clampTime(endMs, durationMs);
    if (startMs >= endMs) return word;

    if (startMs === origStart && endMs === origEnd) return word;
    changed = true;
    return { ...word, startMs, endMs };
  });

  if (!changed || words.length === 0) return line;
  const startMs = Math.min(...words.map((w) => w.startMs));
  const endMs = Math.max(...words.map((w) => w.endMs));
  return { ...line, words, startMs, endMs };
}

function prevEnd(line: LyricLine, index: number, durationMs: number): number {
  return index > 0 ? Math.min(line.words[index - 1].endMs, durationMs) : 0;
}

function nextStart(line: LyricLine, index: number, durationMs: number): number {
  return index < line.words.length - 1
    ? Math.max(line.words[index + 1].startMs, 0)
    : durationMs;
}
