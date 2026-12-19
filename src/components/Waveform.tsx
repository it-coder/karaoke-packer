import { useEffect, useRef } from 'react';
import WaveSurfer from 'wavesurfer.js';

export interface WaveformProps {
  /** 后端预计算的稀疏峰值（100 点/秒），单声道合并值。 */
  peaks: number[];
  durationMs: number;
  /** 点击波形的回调，参数为毫秒。 */
  onSeek?: (timeMs: number) => void;
  onReady?: () => void;
  className?: string;
}

/**
 * 波形图：wavesurfer.js v7 通过 `peaks` + `duration` + `media` 直接渲染，
 * 不传 url，因此不会解码大 WAV；canvas 与播放头由 wavesurfer 负责。
 */
export function Waveform({ peaks, durationMs, onSeek, onReady, className }: WaveformProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const callbacks = useRef({ onSeek, onReady });
  callbacks.current = { onSeek, onReady };

  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    const media = document.createElement('audio');
    const ws = WaveSurfer.create({
      container,
      media,
      peaks: [peaks],
      duration: durationMs / 1000,
      interact: true,
      normalize: true,
    });
    const unReady = ws.on('ready', () => callbacks.current.onReady?.());
    const unInteraction = ws.on('interaction', (time: number) =>
      callbacks.current.onSeek?.(Math.round(time * 1000)),
    );
    return () => {
      unReady();
      unInteraction();
      ws.destroy();
    };
  }, [peaks, durationMs]);

  return (
    <div
      ref={containerRef}
      className={className ?? 'waveform'}
      data-testid="waveform"
      aria-label="波形对照"
    />
  );
}
