import { afterEach, describe, it, expect, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { LyricTrack } from './LyricTrack';

afterEach(() => cleanup());

const singleLineTimeline = {
  version: 1,
  language: 'zh',
  durationMs: 60_000,
  offsetMs: 0,
  lines: [
    {
      id: 'l1',
      startMs: 1000,
      endMs: 3000,
      text: '你好世界',
      words: [
        { text: '你好', startMs: 1000, endMs: 2000, reviewed: false },
        { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
      ],
    },
  ],
};

describe('LyricTrack', () => {
  it('renders one line node per timeline line', () => {
    const timeline = {
      version: 1,
      language: 'zh',
      durationMs: 60_000,
      offsetMs: 0,
      lines: [
        {
          id: 'l1',
          startMs: 1000,
          endMs: 3000,
          text: '你好世界',
          words: [
            { text: '你好', startMs: 1000, endMs: 2000, reviewed: false },
            { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
          ],
        },
        {
          id: 'l2',
          startMs: 4000,
          endMs: 6000,
          text: '再次见面',
          words: [
            { text: '再次', startMs: 4000, endMs: 5000, reviewed: false },
            { text: '见面', startMs: 5000, endMs: 6000, reviewed: false },
          ],
        },
      ],
    };

    render(<LyricTrack timeline={timeline} />);

    const lines = screen.getAllByTestId(/^lyric-line-/);
    expect(lines).toHaveLength(2);
    expect(screen.getByText('你好世界')).toBeTruthy();
    expect(screen.getByText('再次见面')).toBeTruthy();
  });

  it('edits word text on double click and commits on Enter', () => {
    const onEditWord = vi.fn();
    render(<LyricTrack timeline={singleLineTimeline} onEditWord={onEditWord} />);

    fireEvent.doubleClick(screen.getByTestId('lyric-word-l1-0'));
    const input = screen.getByTestId('word-input-l1-0') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '您好' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    expect(onEditWord).toHaveBeenCalledWith('l1', 0, '您好');
  });

  it('highlight mode clicks toggle reviewed without entering text edit', () => {
    const onToggleReviewed = vi.fn();
    const onEditWord = vi.fn();
    render(
      <LyricTrack
        timeline={singleLineTimeline}
        onToggleReviewed={onToggleReviewed}
        onEditWord={onEditWord}
      />,
    );

    fireEvent.click(screen.getByTestId('lyric-word-l1-0'));

    expect(onToggleReviewed).toHaveBeenCalledWith('l1', 0);
    expect(onEditWord).not.toHaveBeenCalled();
    expect(screen.queryByTestId('word-input-l1-0')).toBeNull();
  });

  it('cancels word edit on Escape and edits line text on click', () => {
    const onEditWord = vi.fn();
    const onEditLine = vi.fn();
    render(
      <LyricTrack
        timeline={singleLineTimeline}
        onEditWord={onEditWord}
        onEditLine={onEditLine}
      />,
    );

    fireEvent.doubleClick(screen.getByTestId('lyric-word-l1-1'));
    fireEvent.keyDown(screen.getByTestId('word-input-l1-1'), { key: 'Escape' });
    expect(onEditWord).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('line-text-l1'));
    const input = screen.getByTestId('line-input-l1') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '新的整行' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onEditLine).toHaveBeenCalledWith('l1', '新的整行');
  });
});
