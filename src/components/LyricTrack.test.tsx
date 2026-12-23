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

  it('渲染蓝/橙时间胶囊、词块两态与词数，点词块打开片段编辑弹窗', () => {
    const onOpenSegment = vi.fn();
    const line = {
      ...singleLineTimeline.lines[0],
      words: [
        { text: '你好', startMs: 1000, endMs: 2000, reviewed: true },
        { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
      ],
    };
    render(
      <LyricTrack
        timeline={{ ...singleLineTimeline, lines: [line] }}
        onOpenSegment={onOpenSegment}
      />,
    );

    expect(screen.getByText('« 1.0s »')).toBeTruthy();
    expect(screen.getByText('⏱2.0s')).toBeTruthy();
    expect(screen.getByText('2 词')).toBeTruthy();
    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('reviewed');
    fireEvent.click(screen.getByTestId('lyric-word-l1-1'));
    expect(onOpenSegment).toHaveBeenCalledWith('l1');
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

  it('cancels word edit on Escape; line text is read-only (no whole-line edit)', () => {
    const onEditWord = vi.fn();
    render(<LyricTrack timeline={singleLineTimeline} onEditWord={onEditWord} />);

    fireEvent.doubleClick(screen.getByTestId('lyric-word-l1-1'));
    fireEvent.keyDown(screen.getByTestId('word-input-l1-1'), { key: 'Escape' });
    expect(onEditWord).not.toHaveBeenCalled();

    // v0.4：整行文字不可编辑，点击不产生输入框。
    fireEvent.click(screen.getByTestId('line-text-l1'));
    expect(screen.queryByTestId('line-input-l1')).toBeNull();
  });

  const twoLineTimeline = {
    ...singleLineTimeline,
    lines: [
      ...singleLineTimeline.lines,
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

  it('does not render a ruler or a full-height playhead in list views', () => {
    render(<LyricTrack timeline={twoLineTimeline} durationMs={60_000} currentMs={1500} />);

    expect(screen.queryByTestId('lyric-ruler')).toBeNull();
    expect(screen.queryByTestId('lyric-playhead')).toBeNull();
  });

  it('fills the currently playing word karaoke-style and marks played words', () => {
    render(<LyricTrack timeline={twoLineTimeline} durationMs={60_000} currentMs={1500} />);

    expect(screen.getByTestId('lyric-line-l1').className).toContain('is-active');
    expect(screen.getByTestId('lyric-line-l2').className).not.toContain('is-active');
    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('is-playing');
    expect((screen.getByTestId('word-fill-l1-0') as HTMLElement).style.width).toBe('50%');
    expect(screen.getByTestId('lyric-word-l1-1').className).not.toContain('is-past');
  });

  it('keeps the previous word filled after its end and moves fill to the next word', () => {
    const { rerender } = render(
      <LyricTrack timeline={twoLineTimeline} durationMs={60_000} currentMs={2500} />,
    );

    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('is-past');
    expect((screen.getByTestId('word-fill-l1-0') as HTMLElement).style.width).toBe('100%');
    expect(screen.getByTestId('lyric-word-l1-1').className).toContain('is-playing');
    expect((screen.getByTestId('word-fill-l1-1') as HTMLElement).style.width).toBe('50%');

    rerender(<LyricTrack timeline={twoLineTimeline} durationMs={60_000} currentMs={3500} />);
    expect(screen.getByTestId('lyric-line-l1').className).toContain('is-active');
    expect(screen.getByTestId('lyric-word-l1-1').className).toContain('is-past');
    expect((screen.getByTestId('word-fill-l1-1') as HTMLElement).style.width).toBe('100%');
  });

  it('scrolls the active line into view', () => {
    const scrollIntoView = vi.fn();
    Element.prototype.scrollIntoView = scrollIntoView;
    render(<LyricTrack timeline={twoLineTimeline} durationMs={60_000} currentMs={4500} />);

    expect(scrollIntoView).toHaveBeenCalled();
    expect(screen.getByTestId('lyric-line-l2').className).toContain('is-active');
    delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  });
});
