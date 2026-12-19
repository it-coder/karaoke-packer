import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

const { create } = vi.hoisted(() => ({ create: vi.fn() }));

vi.mock('wavesurfer.js', () => ({
  default: { create: (...args: unknown[]) => create(...args) },
}));

import { Waveform } from './Waveform';

describe('Waveform', () => {
  beforeEach(() => {
    create.mockReset();
    create.mockReturnValue({ on: vi.fn(() => vi.fn()), destroy: vi.fn() });
  });

  it('passes precomputed peaks and duration to wavesurfer without decoding', () => {
    const peaks = new Array<number>(100).fill(0.5);

    render(<Waveform peaks={peaks} durationMs={10_000} />);

    expect(create).toHaveBeenCalledTimes(1);
    const options = create.mock.calls[0][0];
    expect(options.peaks).toHaveLength(1);
    expect(options.peaks[0]).toHaveLength(100);
    expect(options.peaks[0][0]).toBe(0.5);
    expect(options.duration).toBe(10);
    expect(options.media).toBeInstanceOf(HTMLMediaElement);
  });

  it('maps interaction seconds to onSeek milliseconds and reports onReady', () => {
    const on = vi.fn((_event: string, _handler: (time: number) => void) => vi.fn());
    create.mockReturnValue({ on, destroy: vi.fn() });
    const onSeek = vi.fn();
    const onReady = vi.fn();

    render(
      <Waveform peaks={[0.1]} durationMs={10_000} onSeek={onSeek} onReady={onReady} />,
    );

    expect(on).toHaveBeenCalledWith('ready', expect.any(Function));
    const interaction = on.mock.calls.find((call) => call[0] === 'interaction');
    expect(interaction).toBeTruthy();
    interaction?.[1]?.(2.5);
    expect(onSeek).toHaveBeenCalledWith(2500);
    const ready = on.mock.calls.find((call) => call[0] === 'ready');
    ready?.[1]?.(10);
    expect(onReady).toHaveBeenCalledTimes(1);
  });
});
