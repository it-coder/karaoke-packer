import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { WaveformLyricTrack } from './WaveformLyricTrack';

afterEach(() => cleanup());

const timeline = {
  version: 1,
  language: 'zh',
  durationMs: 60_000,
  offsetMs: 0,
  lines: [
    {
      id: 'l1',
      startMs: 15_000,
      endMs: 21_000,
      text: '你好世界',
      words: [
        { text: '你好', startMs: 15_000, endMs: 18_000, reviewed: false },
        { text: '世界', startMs: 18_000, endMs: 21_000, reviewed: false },
      ],
    },
  ],
};

describe('WaveformLyricTrack (百分比对齐)', () => {
  it('词块用百分比定位，与波形共用同一时间标尺', () => {
    render(<WaveformLyricTrack timeline={timeline} durationMs={60_000} />);

    // 15s/60s = 25%，18s = 30%，词宽 5s = 8.33%。
    const w0 = screen.getByTestId('wave-word-l1-0');
    expect(w0.style.left).toBe('25%');
    const w1 = screen.getByTestId('wave-word-l1-1');
    expect(w1.style.left).toBe('30%');
  });

  it('拖拽词边界按容器宽度换算 deltaMs，缩放后仍对齐', () => {
    const onWordBoundary = vi.fn();
    // 模拟容器宽度 1000px：拖 100px = 6s（与 pxPerMs 固定值无关）。
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue({
      width: 1000, height: 40, x: 0, y: 0, top: 0, left: 0, right: 1000, bottom: 40,
      toJSON: () => ({}),
    } as DOMRect);

    render(
      <WaveformLyricTrack
        timeline={timeline}
        durationMs={60_000}
        onWordBoundary={onWordBoundary}
      />,
    );

    const edge = screen.getByTestId('wave-edge-end-l1-0');
    // jsdom 的 PointerEvent 不携带 clientX，直接构造带 clientX 的事件。
    const makeEvent = (type: string, clientX: number) => {
      const ev = new Event(type, { bubbles: true });
      Object.defineProperties(ev, {
        pointerId: { value: 1 },
        clientX: { value: clientX },
      });
      return ev;
    };
    edge.dispatchEvent(makeEvent('pointerdown', 0));
    edge.dispatchEvent(makeEvent('pointermove', 100));
    edge.dispatchEvent(makeEvent('pointerup', 100));

    expect(onWordBoundary).toHaveBeenCalledWith('l1', 0, 'end', 18_000 + 6000);
    vi.restoreAllMocks();
  });

  it('点击行文字打开片段弹窗', () => {
    const onOpenSegment = vi.fn();
    render(
      <WaveformLyricTrack timeline={timeline} durationMs={60_000} onOpenSegment={onOpenSegment} />,
    );

    fireEvent.click(screen.getByTestId('wave-word-label-l1-0'));
    expect(onOpenSegment).toHaveBeenCalledWith('l1');
  });
});
