import { describe, expect, it } from 'vitest';
import type { Timeline } from '../types';
import { createReviewState, reviewReducer } from './timeline';

function makeTimeline(): Timeline {
  return {
    version: 1,
    language: 'zh',
    durationMs: 10_000,
    offsetMs: 0,
    lines: [
      {
        id: 'l1',
        startMs: 1000,
        endMs: 4000,
        text: '你好世界',
        words: [
          { text: '你好', startMs: 1000, endMs: 2000, reviewed: false },
          { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
          { text: '！', startMs: 3000, endMs: 4000, reviewed: false },
        ],
      },
    ],
  };
}

describe('reviewReducer', () => {
  it('word_boundary_clamped', () => {
    const state = createReviewState(makeTimeline());

    const endClamped = reviewReducer(state, {
      type: 'SET_WORD_BOUNDARY',
      lineId: 'l1',
      wordIndex: 0,
      edge: 'end',
      ms: 9999,
    });
    const w0 = endClamped.timeline.lines[0].words[0];
    expect(w0.endMs).toBe(2000); // 不得超过下一词 startMs

    const startClamped = reviewReducer(endClamped, {
      type: 'SET_WORD_BOUNDARY',
      lineId: 'l1',
      wordIndex: 1,
      edge: 'start',
      ms: -500,
    });
    expect(startClamped.timeline.lines[0].words[1].startMs).toBe(2000); // 不得越过前一词 endMs

    const upperClamped = reviewReducer(state, {
      type: 'SET_WORD_BOUNDARY',
      lineId: 'l1',
      wordIndex: 1,
      edge: 'start',
      ms: 9999,
    });
    const w1 = upperClamped.timeline.lines[0].words[1];
    expect(w1.startMs).toBe(2999); // 必须严格小于本词 endMs

    for (const line of upperClamped.timeline.lines) {
      for (const word of line.words) {
        expect(word.startMs).toBeLessThan(word.endMs);
        expect(word.startMs).toBeGreaterThanOrEqual(0);
        expect(word.endMs).toBeLessThanOrEqual(upperClamped.timeline.durationMs);
      }
    }
    expect(upperClamped.timeline.lines[0].startMs).toBe(1000);
  });

  it('move_line_preserves_length', () => {
    const state = createReviewState(makeTimeline());

    const moved = reviewReducer(state, {
      type: 'MOVE_LINE',
      lineId: 'l1',
      deltaMs: 2000,
    });
    const line = moved.timeline.lines[0];
    expect(line.startMs).toBe(3000);
    expect(line.endMs).toBe(6000);
    expect(line.words.map((w) => w.endMs - w.startMs)).toEqual([1000, 1000, 1000]);
    expect(line.words.map((w) => w.startMs)).toEqual([3000, 4000, 5000]);

    const overflow = reviewReducer(state, {
      type: 'MOVE_LINE',
      lineId: 'l1',
      deltaMs: 100_000,
    });
    expect(overflow.timeline.lines[0].endMs).toBe(10_000);
    expect(overflow.timeline.lines[0].words.map((w) => w.endMs - w.startMs)).toEqual([
      1000, 1000, 1000,
    ]);

    const underflow = reviewReducer(state, {
      type: 'MOVE_LINE',
      lineId: 'l1',
      deltaMs: -100_000,
    });
    expect(underflow.timeline.lines[0].startMs).toBe(0);
  });

  it('undo_restores_previous', () => {
    const original = makeTimeline();
    const state = createReviewState(original);

    const moved = reviewReducer(state, { type: 'MOVE_LINE', lineId: 'l1', deltaMs: 500 });
    expect(moved.timeline.lines[0].startMs).toBe(1500);

    const undone = reviewReducer(moved, { type: 'UNDO' });
    expect(undone.timeline).toEqual(original);
    expect(undone.past).toHaveLength(0);

    const redone = reviewReducer(undone, { type: 'REDO' });
    expect(redone.timeline.lines[0].startMs).toBe(1500);
    expect(redone.future).toHaveLength(0);
  });

  it('offset_does_not_mutate_words', () => {
    const state = createReviewState(makeTimeline());
    const wordsBefore = state.timeline.lines[0].words;

    const offset = reviewReducer(state, { type: 'SET_OFFSET', ms: 1500 });

    expect(offset.timeline.offsetMs).toBe(1500);
    expect(offset.timeline.lines[0].words).toEqual(wordsBefore);
    expect(reviewReducer(offset, { type: 'UNDO' }).timeline.offsetMs).toBe(0);
  });
});
