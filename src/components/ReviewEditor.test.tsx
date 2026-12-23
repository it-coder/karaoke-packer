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
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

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
    expect(screen.getByTestId('lyric-word-l1-0').textContent).toBe('世界');
  });

  it('highlight mode toggles reviewed without removing the word', () => {
    render(<ReviewEditor timeline={makeTimeline()} mode="highlight" />);

    fireEvent.click(screen.getByTestId('lyric-word-l1-0'));

    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('reviewed');
  });

  it('渲染同步歌词副栏：图例、校对完成度与播放控制', () => {
    render(<ReviewEditor timeline={makeTimeline()} />);

    expect(screen.getByText('同步歌词')).toBeTruthy();
    expect(screen.getByText('待校对')).toBeTruthy();
    expect(screen.getByText('已校对')).toBeTruthy();
    expect(screen.getByTestId('reviewed-progress').textContent).toContain('已校对 0 / 总 2');
  });

  it('opens the segment dialog from clicking line text (simple and advanced)', () => {
    const { unmount } = render(<ReviewEditor timeline={makeTimeline()} view="simple" />);

    fireEvent.click(screen.getByTestId('line-text-l1'));
    expect(screen.getByRole('dialog', { name: '片段编辑' })).toBeTruthy();
    unmount();

    render(<ReviewEditor timeline={makeTimeline()} view="advanced" />);
    fireEvent.click(screen.getByTestId('line-text-l1'));
    expect(screen.getByRole('dialog', { name: '片段编辑' })).toBeTruthy();
  });

  it('plays the original music by default when line play is clicked', async () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        originalSrc="asset://localhost/input.wav"
        instrumentalSrc="asset://localhost/instrumental.wav"
        vocalSrc="asset://localhost/vocals.wav"
      />,
    );
    const audio = screen.getByTestId('review-audio') as HTMLAudioElement;
    expect(audio.getAttribute('src')).toBe('asset://localhost/input.wav');
    expect((screen.getByLabelText('播放音轨') as HTMLSelectElement).value).toBe('original');
    vi.mocked(HTMLMediaElement.prototype.play).mockClear();
    vi.mocked(HTMLMediaElement.prototype.pause).mockClear();

    fireEvent.click(screen.getByRole('button', { name: '播放 你好世界' }));

    await waitFor(() => expect(HTMLMediaElement.prototype.play).toHaveBeenCalledTimes(1));
    expect(HTMLMediaElement.prototype.pause).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: '暂停' }));
    await waitFor(() => expect(HTMLMediaElement.prototype.pause).toHaveBeenCalled());
  });

  it('falls back to instrumental when originalSrc is absent', () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        instrumentalSrc="asset://localhost/instrumental.wav"
        vocalSrc="asset://localhost/vocals.wav"
      />,
    );
    const audio = screen.getByTestId('review-audio') as HTMLAudioElement;
    expect(audio.getAttribute('src')).toBe('asset://localhost/instrumental.wav');
  });

  it('switches audio source between original, instrumental and vocal', () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        originalSrc="asset://localhost/input.wav"
        instrumentalSrc="asset://localhost/instrumental.wav"
        vocalSrc="asset://localhost/vocals.wav"
      />,
    );
    const audio = screen.getByTestId('review-audio') as HTMLAudioElement;

    fireEvent.change(screen.getByLabelText('播放音轨'), { target: { value: 'vocal' } });
    expect(audio.getAttribute('src')).toBe('asset://localhost/vocals.wav');

    fireEvent.change(screen.getByLabelText('播放音轨'), { target: { value: 'instrumental' } });
    expect(audio.getAttribute('src')).toBe('asset://localhost/instrumental.wav');

    fireEvent.change(screen.getByLabelText('播放音轨'), { target: { value: 'original' } });
    expect(audio.getAttribute('src')).toBe('asset://localhost/input.wav');
  });

  it('hides the list ruler/playhead and highlights the active line and word', () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        originalSrc="asset://localhost/input.wav"
        view="advanced"
      />,
    );

    expect(screen.queryByTestId('lyric-ruler')).toBeNull();
    expect(screen.queryByTestId('lyric-playhead')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: '播放 你好世界' }));

    expect(screen.getByTestId('time-display').textContent).toContain('00:01');
    expect(screen.getByTestId('lyric-line-l1').className).toContain('is-active');
    expect(screen.getByTestId('lyric-word-l1-0').className).toContain('is-playing');
  });

  it('keeps the aligned ruler and playhead in waveform view', () => {
    render(<ReviewEditor timeline={makeTimeline()} view="waveform" />);
    expect(screen.getByTestId('playhead')).toBeTruthy();
    expect(screen.getByTestId('wave-lyric-track')).toBeTruthy();
  });

  it('按 Ardot 设计稿渲染双栏、歌曲标签、列表提示与操作底栏', () => {
    render(
      <ReviewEditor
        timeline={makeTimeline()}
        view="simple"
        title="青藏高原"
        artist="李娜"
      />,
    );

    expect(screen.getByTestId('review-toolbar').className).toContain('review-toolbar');
    expect(screen.getByTestId('review-subbar').className).toContain('review-subbar');
    expect(screen.getByTestId('review-actions').className).toContain('review-actions');
    expect(screen.getByText('青藏高原 · 李娜')).toBeTruthy();
    expect(screen.getByTestId('review-progress').textContent).toContain('播放头 00:00.00');
    expect(screen.getByText('Ctrl+Z / Ctrl+Shift+Z · 栈上限 50')).toBeTruthy();
    expect(screen.getByText(/点 ▷ 从行首播放/)).toBeTruthy();
    expect(screen.getByText(/空格播放\/暂停/)).toBeTruthy();
  });

  it('底栏播放头进度条可点击定位', () => {
    render(<ReviewEditor timeline={makeTimeline()} originalSrc="asset://localhost/input.wav" />);

    const bar = screen.getByTestId('review-progress-fill');
    expect(bar).toBeTruthy();
    fireEvent.click(bar, { clientX: 110 });

    expect(screen.getByTestId('time-display').textContent).toContain('00:05');
  });

  it('save button writes the timeline through saveTimeline', async () => {
    const timeline = makeTimeline();
    render(<ReviewEditor timeline={timeline} projectId="p1" />);

    fireEvent.click(screen.getByRole('button', { name: '保存时间轴' }));

    await waitFor(() => expect(saveTimeline).toHaveBeenCalledWith('p1', timeline));
  });
});
