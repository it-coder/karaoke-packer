import { describe, expect, it } from 'vitest';
import type { Timeline } from '../types';
import {
  createReviewState,
  createWord,
  reviewReducer,
  reviewedCount,
} from './timeline';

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

  it('edit_word_text_is_undoable', () => {
    const state = createReviewState(makeTimeline());

    const edited = reviewReducer(state, {
      type: 'EDIT_WORD_TEXT',
      lineId: 'l1',
      wordIndex: 0,
      text: '您好',
    });
    expect(edited.timeline.lines[0].words[0].text).toBe('您好');
    expect(edited.timeline.lines[0].text).toBe('你好世界');
    expect(
      reviewReducer(edited, { type: 'UNDO' }).timeline.lines[0].words[0].text,
    ).toBe('你好');
    expect(reviewReducer(edited, { type: 'REDO' }).timeline.lines[0].words[0].text).toBe(
      '您好',
    );
  });

  it('edit_line_text_keeps_word_timings', () => {
    const state = createReviewState(makeTimeline());
    const timingsBefore = state.timeline.lines[0].words.map((w) => [w.startMs, w.endMs]);

    // 简化策略：EDIT_LINE_TEXT 只改 line.text，词文本与词时间均不变。
    const edited = reviewReducer(state, {
      type: 'EDIT_LINE_TEXT',
      lineId: 'l1',
      text: '修订后的整行',
    });
    expect(edited.timeline.lines[0].text).toBe('修订后的整行');
    expect(edited.timeline.lines[0].words.map((w) => [w.startMs, w.endMs])).toEqual(
      timingsBefore,
    );
    expect(edited.timeline.lines[0].words.map((w) => w.text)).toEqual(['你好', '世界', '！']);
  });

  it('toggle_reviewed_is_undoable', () => {
    const state = createReviewState(makeTimeline());

    const toggled = reviewReducer(state, {
      type: 'TOGGLE_REVIEWED',
      lineId: 'l1',
      wordIndex: 1,
    });
    expect(toggled.timeline.lines[0].words[1].reviewed).toBe(true);
    expect(reviewedCount(toggled)).toEqual({ done: 1, total: 3 });
    expect(
      reviewReducer(toggled, { type: 'UNDO' }).timeline.lines[0].words[1].reviewed,
    ).toBe(false);
  });

  it('reviewed_defaults_false_on_new_word', () => {
    const word = createWord('新词', 500, 900);
    expect(word.reviewed).toBe(false);
    expect(word).toEqual({ text: '新词', startMs: 500, endMs: 900, reviewed: false });
  });

  it('highlight_mode_leaves_timing_untouched', () => {
    const state = createReviewState(makeTimeline());
    const timingsBefore = state.timeline.lines.map((line) => ({
      line: [line.startMs, line.endMs],
      words: line.words.map((w) => [w.startMs, w.endMs]),
    }));
    const textsBefore = state.timeline.lines[0].words.map((w) => w.text);

    const toggled = reviewReducer(state, {
      type: 'TOGGLE_REVIEWED',
      lineId: 'l1',
      wordIndex: 0,
    });

    expect(toggled.timeline.lines.map((line) => ({
      line: [line.startMs, line.endMs],
      words: line.words.map((w) => [w.startMs, w.endMs]),
    }))).toEqual(timingsBefore);
    expect(toggled.timeline.lines[0].words.map((w) => w.text)).toEqual(textsBefore);
  });

  it('edited_text_survives_export', () => {
    const state = createReviewState(makeTimeline());
    const wordEdited = reviewReducer(state, {
      type: 'EDIT_WORD_TEXT',
      lineId: 'l1',
      wordIndex: 0,
      text: '改成',
    });
    const lineEdited = reviewReducer(wordEdited, {
      type: 'EDIT_LINE_TEXT',
      lineId: 'l1',
      text: '改成世界',
    });

    const exported = JSON.parse(JSON.stringify(lineEdited.timeline)) as Timeline;
    expect(exported.lines[0].words[0].text).toBe('改成');
    expect(exported.lines[0].text).toBe('改成世界');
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
