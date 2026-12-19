import { describe, expect, it } from 'vitest';
import type { LyricLine } from '../types';
import { autoAlignLine } from './align';

function makeLine(): LyricLine {
  return {
    id: 'l1',
    startMs: 1000,
    endMs: 4000,
    text: '你好世界！',
    words: [
      { text: '你好', startMs: 1000, endMs: 2000, reviewed: true },
      { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
      { text: '！', startMs: 3000, endMs: 4000, reviewed: false },
    ],
  };
}

/** durationMs=10000, peaks.length=101 ⇒ 索引 i 对应 i*100ms。 */
function flatPeaks(value = 0.9): number[] {
  return new Array<number>(101).fill(value);
}

describe('autoAlignLine', () => {
  it('snaps_to_energy_valley', () => {
    const peaks = flatPeaks();
    peaks[13] = 0.05; // 1300ms：词 0 前半段低谷
    peaks[27] = 0.02; // 2700ms：词 1 后半段低谷

    const aligned = autoAlignLine(makeLine(), peaks, 10_000);

    expect(aligned.words[0].startMs).toBe(1300);
    expect(aligned.words[1].endMs).toBe(2700);
    // 吸附不改变校对状态，仍需人工确认。
    expect(aligned.words.map((w) => w.reviewed)).toEqual([true, false, false]);
    expect(aligned.words.map((w) => w.text)).toEqual(['你好', '世界', '！']);
  });

  it('respects_max_shift', () => {
    const peaks = flatPeaks();
    peaks[18] = 0; // 1800ms，距原 start=1000 有 800ms > 300ms

    const aligned = autoAlignLine(makeLine(), peaks, 10_000, { maxShiftMs: 300 });

    expect(aligned.words[0].startMs).toBe(1000);
  });

  it('keeps_monotonic_and_bounded', () => {
    const peaks = flatPeaks();
    peaks[15] = 0; // 前后半段都吸到同一点，不能让 start >= end

    const aligned = autoAlignLine(makeLine(), peaks, 10_000);

    for (let i = 0; i < aligned.words.length; i += 1) {
      const word = aligned.words[i];
      expect(word.startMs).toBeLessThan(word.endMs);
      expect(word.startMs).toBeGreaterThanOrEqual(0);
      expect(word.endMs).toBeLessThanOrEqual(10_000);
      if (i > 0) expect(word.startMs).toBeGreaterThanOrEqual(aligned.words[i - 1].endMs);
    }
    expect(aligned.startMs).toBeLessThan(aligned.endMs);
  });

  it('empty_peaks_is_noop', () => {
    const line = makeLine();
    expect(autoAlignLine(line, [], 10_000)).toBe(line);
  });
});
