import { useRef } from 'react';
import type { PointerEvent as ReactPointerEvent } from 'react';
import type { LyricLine, Timeline } from '../types';
import { pxToMs, wordBlockStyle } from '../state/timeScale';

export interface WaveformLyricTrackProps {
  timeline: Timeline;
  durationMs: number;
  /** 点词块打开片段弹窗。 */
  onOpenSegment?: (lineId: string) => void;
  /** 拖拽词边界；毫秒值由容器宽度换算（缩放后仍对齐）。 */
  onWordBoundary?: (
    lineId: string,
    wordIndex: number,
    edge: 'start' | 'end',
    ms: number,
  ) => void;
  /** 供上层叠加播放头；本组件只渲染词块标尺。 */
  className?: string;
}

type Drag = {
  lineId: string;
  index: number;
  edge: 'start' | 'end';
  originX: number;
  originMs: number;
};

/**
 * v0.4 §6.8：波形档的歌词轨。词块按百分比定位，与 wavesurfer 波形
 * （同样按 duration 百分比渲染）共用一条时间标尺；拖拽按容器实际宽度
 * 换算 deltaMs，因此 zoom 改变容器宽度后仍与波形对齐。
 */
export function WaveformLyricTrack({
  timeline,
  durationMs,
  onOpenSegment,
  onWordBoundary,
  className,
}: WaveformLyricTrackProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<Drag | null>(null);

  function startDrag(
    event: ReactPointerEvent<HTMLSpanElement>,
    line: LyricLine,
    index: number,
    edge: 'start' | 'end',
    originMs: number,
  ) {
    if (!onWordBoundary) return;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    dragRef.current = {
      lineId: line.id,
      index,
      edge,
      originX: event.clientX,
      originMs,
    };
  }

  function moveDrag(event: ReactPointerEvent<HTMLSpanElement>) {
    const drag = dragRef.current;
    if (!drag || !onWordBoundary) return;
    const width = containerRef.current?.getBoundingClientRect().width ?? 0;
    const deltaMs = pxToMs(event.clientX - drag.originX, width, durationMs);
    onWordBoundary(drag.lineId, drag.index, drag.edge, drag.originMs + deltaMs);
  }

  function endDrag() {
    dragRef.current = null;
  }

  if (timeline.lines.length === 0) {
    return <p className="lyric-empty">未识别到歌词</p>;
  }

  return (
    <div
      ref={containerRef}
      className={className ?? 'wave-lyric-track'}
      data-testid="wave-lyric-track"
    >
      {timeline.lines.map((line) => (
        <div className="wave-lyric-line" key={line.id} data-testid={`wave-line-${line.id}`}>
          {line.words.map((word, index) => (
            <div
              className="wave-word-block"
              key={`${line.id}-w${index}`}
              data-testid={`wave-word-${line.id}-${index}`}
              style={wordBlockStyle(word.startMs, word.endMs, durationMs)}
              onClick={onOpenSegment ? () => onOpenSegment(line.id) : undefined}
            >
              <span
                className="wave-word-label"
                data-testid={`wave-word-label-${line.id}-${index}`}
                onClick={onOpenSegment ? () => onOpenSegment(line.id) : undefined}
              >
                {word.text}
              </span>
              {onWordBoundary && (
                <>
                  <span
                    className="wave-edge wave-edge-start"
                    data-testid={`wave-edge-start-${line.id}-${index}`}
                    onPointerDown={(e) => startDrag(e, line, index, 'start', word.startMs)}
                    onPointerMove={moveDrag}
                    onPointerUp={endDrag}
                  />
                  <span
                    className="wave-edge wave-edge-end"
                    data-testid={`wave-edge-end-${line.id}-${index}`}
                    onPointerDown={(e) => startDrag(e, line, index, 'end', word.endMs)}
                    onPointerMove={moveDrag}
                    onPointerUp={endDrag}
                  />
                </>
              )}
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}
