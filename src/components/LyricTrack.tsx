import { useRef, useState } from 'react';
import type { PointerEvent as ReactPointerEvent } from 'react';
import type { Timeline } from '../types';

function formatMs(ms: number): string {
  const totalSeconds = Math.floor(ms / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

export interface LyricTrackProps {
  timeline: Timeline;
  /** 不传任何回调时保持阶段 3 的只读展示。 */
  onEditWord?: (lineId: string, wordIndex: number, text: string) => void;
  onEditLine?: (lineId: string, text: string) => void;
  /** 高亮模式：点词只切校对状态，不进入文字编辑。 */
  onToggleReviewed?: (lineId: string, wordIndex: number) => void;
  /** 删除模式：点词删除该词。 */
  onDeleteWord?: (lineId: string, wordIndex: number) => void;
  /** 点行打开片段编辑弹窗。 */
  onOpenSegment?: (lineId: string) => void;
  /** 行首播放：从该行 startMs 开始。 */
  onLinePlay?: (lineId: string, startMs: number) => void;
  /** 高级视图：拖动词边界。 */
  onWordBoundary?: (
    lineId: string,
    wordIndex: number,
    edge: 'start' | 'end',
    ms: number,
  ) => void;
  /** 拖拽换算比例（像素/毫秒）。 */
  pxPerMs?: number;
}

type WordEdit = { lineId: string; index: number; value: string };
type LineEdit = { lineId: string; value: string };
type WordDrag = {
  lineId: string;
  index: number;
  edge: 'start' | 'end';
  originX: number;
  originMs: number;
};

export function LyricTrack({
  timeline,
  onEditWord,
  onEditLine,
  onToggleReviewed,
  onDeleteWord,
  onOpenSegment,
  onLinePlay,
  onWordBoundary,
  pxPerMs = 0.08,
}: LyricTrackProps) {
  const [wordEdit, setWordEdit] = useState<WordEdit | null>(null);
  const [lineEdit, setLineEdit] = useState<LineEdit | null>(null);
  const dragRef = useRef<WordDrag | null>(null);

  function startDrag(
    event: ReactPointerEvent<HTMLSpanElement>,
    lineId: string,
    index: number,
    edge: 'start' | 'end',
    originMs: number,
  ) {
    if (!onWordBoundary) return;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    dragRef.current = { lineId, index, edge, originX: event.clientX, originMs };
  }

  function moveDrag(event: ReactPointerEvent<HTMLSpanElement>) {
    const drag = dragRef.current;
    if (!drag || !onWordBoundary) return;
    const deltaMs = Math.round((event.clientX - drag.originX) / pxPerMs);
    onWordBoundary(drag.lineId, drag.index, drag.edge, drag.originMs + deltaMs);
  }

  function endDrag() {
    dragRef.current = null;
  }

  if (timeline.lines.length === 0) {
    return <p className="lyric-empty">未识别到歌词</p>;
  }

  return (
    <section className="lyric-track" aria-label="歌词时间轴初稿">
      {timeline.lines.map((line) => (
        <div
          key={line.id}
          className="lyric-line"
          data-testid={`lyric-line-${line.id}`}
        >
          <button
            type="button"
            className="line-play"
            aria-label={`播放 ${line.text}`}
            onClick={onLinePlay ? () => onLinePlay(line.id, line.startMs) : undefined}
          >
            ▶
          </button>
          {onOpenSegment && (
            <button
              type="button"
              className="line-segment"
              data-testid={`segment-open-${line.id}`}
              onClick={() => onOpenSegment(line.id)}
            >
              编辑片段
            </button>
          )}
          <span className="line-time">
            {formatMs(line.startMs)} – {formatMs(line.endMs)}
          </span>
          {lineEdit?.lineId === line.id ? (
            <input
              className="line-text-input"
              data-testid={`line-input-${line.id}`}
              value={lineEdit.value}
              onChange={(e) => setLineEdit({ ...lineEdit, value: e.target.value })}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  onEditLine?.(line.id, lineEdit.value);
                  setLineEdit(null);
                } else if (e.key === 'Escape') {
                  setLineEdit(null);
                }
              }}
            />
          ) : (
            <span
              className="line-text"
              data-testid={`line-text-${line.id}`}
              onClick={onEditLine ? () => setLineEdit({ lineId: line.id, value: line.text }) : undefined}
            >
              {line.text}
            </span>
          )}
          <div className="line-words">
            {line.words.map((word, index) =>
              wordEdit?.lineId === line.id && wordEdit.index === index ? (
                <input
                  key={`${line.id}-w${index}`}
                  className="lyric-word-input"
                  data-testid={`word-input-${line.id}-${index}`}
                  value={wordEdit.value}
                  onChange={(e) => setWordEdit({ ...wordEdit, value: e.target.value })}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      onEditWord?.(line.id, index, wordEdit.value);
                      setWordEdit(null);
                    } else if (e.key === 'Escape') {
                      setWordEdit(null);
                    }
                  }}
                />
              ) : (
                <span className="lyric-word-wrap" key={`${line.id}-w${index}`}>
                  {onWordBoundary && (
                    <span
                      className="word-edge word-edge-start"
                      data-testid={`word-edge-start-${line.id}-${index}`}
                      onPointerDown={(e) => startDrag(e, line.id, index, 'start', word.startMs)}
                      onPointerMove={moveDrag}
                      onPointerUp={endDrag}
                    />
                  )}
                  <span
                    className={`lyric-word${word.reviewed ? ' reviewed' : ''}`}
                    data-testid={`lyric-word-${line.id}-${index}`}
                    onClick={
                      onDeleteWord
                        ? () => onDeleteWord(line.id, index)
                        : onToggleReviewed
                          ? () => onToggleReviewed(line.id, index)
                          : undefined
                    }
                    onDoubleClick={
                      onEditWord && !onToggleReviewed && !onDeleteWord
                        ? () => setWordEdit({ lineId: line.id, index, value: word.text })
                        : undefined
                    }
                  >
                    {word.text}
                  </span>
                  {onWordBoundary && (
                    <span
                      className="word-edge word-edge-end"
                      data-testid={`word-edge-end-${line.id}-${index}`}
                      onPointerDown={(e) => startDrag(e, line.id, index, 'end', word.endMs)}
                      onPointerMove={moveDrag}
                      onPointerUp={endDrag}
                    />
                  )}
                </span>
              ),
            )}
          </div>
        </div>
      ))}
    </section>
  );
}
