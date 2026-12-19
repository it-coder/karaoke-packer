import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { Timeline } from '../types';

const { create, saveTimeline } = vi.hoisted(() => ({
  create: vi.fn(),
  saveTimeline: vi.fn(),
}));
vi.mock('wavesurfer.js', () => ({
  default: { create: (...args: unknown[]) => create(...args) },
}));
vi.mock('../api', () => ({
  saveTimeline: (...args: unknown[]) => saveTimeline(...args),
}));

import { ReviewEditor } from './ReviewEditor';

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
        endMs: 3000,
        text: '你好世界',
        words: [
          { text: '你好', startMs: 1000, endMs: 2000, reviewed: false },
          { text: '世界', startMs: 2000, endMs: 3000, reviewed: false },
        ],
      },
    ],
  };
}

beforeEach(() => {
  create.mockReset();
  create.mockReturnValue({ on: vi.fn(() => vi.fn()), destroy: vi.fn() });
  saveTimeline.mockReset();
  saveTimeline.mockResolvedValue(undefined);
});
afterEach(() => cleanup());

describe('ReviewEditor', () => {
  it('renders two waveforms (instrumental + vocal) in waveform view', () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        view="waveform"
        vocalPeaks={[0.1, 0.2, 0.3]}
        instrumentalPeaks={[0.4, 0.5, 0.6]}
      />,
    );

    expect(screen.getAllByTestId('waveform')).toHaveLength(2);
    expect(screen.getByText('伴奏')).toBeTruthy();
    expect(screen.getByText('人声')).toBeTruthy();
  });

  it('delete mode removes the clicked word', () => {
    render(<ReviewEditor timeline={makeTimeline()} mode="delete" />);

    fireEvent.click(screen.getByTestId('lyric-word-l1-0'));

    expect(screen.queryByText('你好')).toBeNull();
    expect(screen.getAllByTestId(/^lyric-word-l1-/)).toHaveLength(1);
    expect(screen.getByText('世界')).toBeTruthy();
  });

  it('highlight mode toggles reviewed without removing the word', () => {
    render(<ReviewEditor timeline={makeTimeline()} mode="highlight" />);

    fireEvent.click(screen.getByTestId('lyric-word-l1-0'));

    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('reviewed');
  });

  it('opens the segment dialog from a line', () => {
    render(<ReviewEditor timeline={makeTimeline()} />);

    fireEvent.click(screen.getByTestId('segment-open-l1'));

    expect(screen.getByRole('dialog', { name: '片段编辑' })).toBeTruthy();
  });

  it('save button writes the timeline through saveTimeline', async () => {
    const timeline = makeTimeline();
    render(<ReviewEditor timeline={timeline} projectId="p1" />);

    fireEvent.click(screen.getByRole('button', { name: '保存时间轴' }));

    await waitFor(() => expect(saveTimeline).toHaveBeenCalledWith('p1', timeline));
  });
});
