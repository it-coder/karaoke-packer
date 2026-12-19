import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/react';
import { LyricTrack } from './LyricTrack';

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
});
