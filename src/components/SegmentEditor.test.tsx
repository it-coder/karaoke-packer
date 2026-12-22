import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { LyricLine } from '../types';
import { SegmentEditor } from './SegmentEditor';

afterEach(() => cleanup());

function makeLine(): LyricLine {
  return {
    id: 'l1',
    startMs: 1000,
    endMs: 3000,
    text: '你好世界',
    words: [
      { text: '你好', startMs: 1000, endMs: 2000, reviewed: true },
      { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
    ],
  };
}

function setup(line = makeLine(), peaks: number[] = []) {
  const onCommit = vi.fn();
  const onClose = vi.fn();
  render(
    <SegmentEditor
      line={line}
      voicePeaks={peaks}
      durationMs={10_000}
      onCommit={onCommit}
      onClose={onClose}
    />,
  );
  return { onCommit, onClose };
}

describe('SegmentEditor', () => {
  it('stages text and bounds edits locally and commits them on save', () => {
    const { onCommit, onClose } = setup();

    fireEvent.change(screen.getByTestId('seg-text-0'), { target: { value: '您好' } });
    fireEvent.change(screen.getByTestId('seg-end-0'), { target: { value: '1800' } });
    expect(onCommit).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    expect(onCommit).toHaveBeenCalledTimes(1);
    expect(onCommit.mock.calls[0][0]).toEqual([
      { type: 'EDIT_WORD_TEXT', lineId: 'l1', wordIndex: 0, text: '您好' },
      { type: 'EDIT_WORD_BOUNDS_EXACT', lineId: 'l1', wordIndex: 0, startMs: 1000, endMs: 1800 },
    ]);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('auto align stages boundary suggestions without touching reviewed', () => {
    const peaks = new Array<number>(101).fill(0.9);
    peaks[13] = 0.05; // 1300ms
    const { onCommit } = setup(makeLine(), peaks);

    fireEvent.click(screen.getByRole('button', { name: '一键自动匹配' }));
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    const actions = onCommit.mock.calls[0][0];
    expect(actions).toContainEqual({
      type: 'EDIT_WORD_BOUNDS_EXACT',
      lineId: 'l1',
      wordIndex: 0,
      startMs: 1300,
      endMs: 2000,
    });
    expect(actions.some((a: { type: string }) => a.type === 'TOGGLE_REVIEWED')).toBe(false);
  });

  it('recheck stages toggle actions only for reviewed words', () => {
    const { onCommit } = setup();

    fireEvent.click(screen.getByRole('button', { name: '重新校对' }));
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    expect(onCommit.mock.calls[0][0]).toEqual([
      { type: 'TOGGLE_REVIEWED', lineId: 'l1', wordIndex: 0 },
    ]);
  });

  it('点击标尺/片段条/词块触发实时试听（seek + 播放区间）', () => {
    const onAudition = vi.fn();
    render(
      <SegmentEditor
        line={makeLine()}
        voicePeaks={[]}
        durationMs={10_000}
        onCommit={vi.fn()}
        onClose={vi.fn()}
        onAudition={onAudition}
      />,
    );

    const ruler = screen.getByTestId('seg-ruler');
    // jsdom 默认 rect 宽高为 0；显式提供宽度以便计算点击位置。
    ruler.getBoundingClientRect = () => ({ left: 0, width: 5000, right: 5000, top: 0, bottom: 38, height: 38, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.click(ruler, { clientX: 2500 });
    expect(onAudition).toHaveBeenLastCalledWith(2500, 3000);

    const bar = screen.getByLabelText('片段条');
    bar.getBoundingClientRect = () => ({ left: 0, width: 5000, right: 5000, top: 0, bottom: 44, height: 44, x: 0, y: 0, toJSON: () => ({}) });
    fireEvent.click(bar, { clientX: 3000 });
    expect(onAudition).toHaveBeenLastCalledWith(3000, 3000);

    fireEvent.click(screen.getByTestId('seg-block-0'));
    expect(onAudition).toHaveBeenLastCalledWith(1000, 2000);
  });

  it('cancel does not commit', () => {
    const { onCommit, onClose } = setup();
    fireEvent.change(screen.getByTestId('seg-text-0'), { target: { value: '不保存' } });
    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    expect(onCommit).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
