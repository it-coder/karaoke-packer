import { useEffect, useRef, useState } from 'react';
import type { PointerEvent as ReactPointerEvent } from 'react';
import type { Timeline } from '../types';

export interface LyricTrackProps {
  timeline: Timeline;
  /** 不传任何回调时保持只读展示。 */
  onEditWord?: (lineId: string, wordIndex: number, text: string) => void;
  /** 高亮模式：点词只切校对状态，不进入文字编辑。 */
  onToggleReviewed?: (lineId: string, wordIndex: number) => void;
  /** 删除模式：点词删除该词。 */
  onDeleteWord?: (lineId: string, wordIndex: number) => void;
  /** 点行/词块打开片段编辑弹窗。 */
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
  /** 拖拽换算比例（像素/毫秒，容器宽度未知时的回退）。 */
  pxPerMs?: number;
  /** 总时长：提供时按容器宽度百分比换算拖拽（§6.8 统一坐标系）。 */
  durationMs?: number;
  /** 高级档显示词块起止时间。 */
  showWordTimes?: boolean;
  /** 当前播放时间（毫秒）：驱动行强高亮与卡拉 OK 逐词进度填充。 */
  currentMs?: number;
}

type WordEdit = { lineId: string; index: number; value: string };
type WordDrag = {
  lineId: string;
  index: number;
  edge: 'start' | 'end';
  originX: number;
  originMs: number;
};

function formatSeconds(ms: number): string {
  return `${(ms / 1000).toFixed(1)}s`;
}

/** 播放时定位当前行：行间空隙保持上一行高亮，避免闪灭。 */
function activeLineIndexFor(lines: Timeline['lines'], currentMs?: number): number {
  if (currentMs === undefined) return -1;
  let found = -1;
  for (let i = 0; i < lines.length; i += 1) {
    const upper = lines[i + 1]?.startMs ?? lines[i].endMs;
    if (currentMs >= lines[i].startMs && currentMs <= upper) found = i;
  }
  return found;
}

/** 当前行内最后一个已开始的词；词间空隙保持上一个词满格。 */
function activeWordIndexFor(
  words: Timeline['lines'][number]['words'],
  currentMs: number,
): number {
  let found = -1;
  for (let i = 0; i < words.length; i += 1) {
    if (currentMs >= words[i].startMs) found = i;
  }
  return found;
}

export function LyricTrack({
  timeline,
  onEditWord,
  onToggleReviewed,
  onDeleteWord,
  onOpenSegment,
  onLinePlay,
  onWordBoundary,
  pxPerMs = 0.08,
  durationMs,
  showWordTimes = false,
  currentMs,
}: LyricTrackProps) {
  const [wordEdit, setWordEdit] = useState<WordEdit | null>(null);
  const dragRef = useRef<WordDrag | null>(null);
  const wordsRef = useRef<HTMLDivElement | null>(null);
  const activeLineRef = useRef<HTMLDivElement | null>(null);

  const activeLineIndex = activeLineIndexFor(timeline.lines, currentMs);

  useEffect(() => {
    if (activeLineIndex >= 0) {
      activeLineRef.current?.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' });
    }
  }, [activeLineIndex]);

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
    const deltaPx = event.clientX - drag.originX;
    const width = wordsRef.current?.getBoundingClientRect().width ?? 0;
    const deltaMs =
      durationMs && width > 0 ? Math.round((deltaPx / width) * durationMs) : Math.round(deltaPx / pxPerMs);
    onWordBoundary(drag.lineId, drag.index, drag.edge, drag.originMs + deltaMs);
  }

  function endDrag() {
    dragRef.current = null;
  }

  if (timeline.lines.length === 0) {
    return <p className="lyric-empty">未识别到歌词</p>;
  }

  return (
    <section
      className={`lyric-track${activeLineIndex >= 0 ? ' has-active' : ''}`}
      aria-label="歌词时间轴初稿"
    >
      {timeline.lines.map((line, lineIdx) => {
        const isActiveLine = lineIdx === activeLineIndex;
        const lineActiveWordIndex =
          isActiveLine && currentMs !== undefined ? activeWordIndexFor(line.words, currentMs) : -1;
        return (
        <div
          key={line.id}
          ref={isActiveLine ? activeLineRef : undefined}
          className={`lyric-line${isActiveLine ? ' is-active' : ''}`}
          data-testid={`lyric-line-${line.id}`}
        >
          <button
            type="button"
            className="line-play playtri"
            aria-label={`播放 ${line.text}`}
            onClick={onLinePlay ? () => onLinePlay(line.id, line.startMs) : undefined}
          >
            ▷
          </button>
          <div className="line-capsules">
            <span className="cap-start">« {formatSeconds(line.startMs)} »</span>
            <span className="cap-dur">⏱{formatSeconds(line.endMs - line.startMs)}</span>
          </div>
          <span
            className={`line-text sr-only${onOpenSegment ? ' line-text-open' : ''}`}
            data-testid={`line-text-${line.id}`}
            onClick={onOpenSegment ? () => onOpenSegment(line.id) : undefined}
          >
            {line.text}
          </span>
          <div className="line-words" ref={wordsRef}>
            {line.words.map((word, index) => {
              const wordPlaying =
                isActiveLine && currentMs !== undefined && currentMs >= word.startMs && currentMs <= word.endMs;
              const wordPast =
                isActiveLine && currentMs !== undefined && lineActiveWordIndex >= 0 &&
                (index < lineActiveWordIndex || (index === lineActiveWordIndex && currentMs > word.endMs));
              const fillPercent =
                isActiveLine && currentMs !== undefined
                  ? wordPast
                    ? 100
                    : lineActiveWordIndex === index
                      ? Math.min(100, Math.max(0, ((currentMs - word.startMs) / Math.max(1, word.endMs - word.startMs)) * 100))
                      : 0
                  : 0;
              return wordEdit?.lineId === line.id && wordEdit.index === index ? (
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
                <span
                  className={`lyric-word-wrap${showWordTimes ? ' has-times' : ''}`}
                  key={`${line.id}-w${index}`}
                >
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
                    className={`lyric-word word${word.reviewed ? ' reviewed word-reviewed' : ''}${wordPlaying ? ' is-playing' : ''}${wordPast ? ' is-past' : ''}`}
                    data-testid={`lyric-word-${line.id}-${index}`}
                    onClick={
                      onDeleteWord
                        ? () => onDeleteWord(line.id, index)
                        : onToggleReviewed
                          ? () => onToggleReviewed(line.id, index)
                          : onOpenSegment
                            ? () => onOpenSegment(line.id)
                            : undefined
                    }
                    onDoubleClick={
                      onEditWord && !onToggleReviewed && !onDeleteWord
                        ? () => setWordEdit({ lineId: line.id, index, value: word.text })
                        : undefined
                    }
                  >
                    <span
                      className="word-fill"
                      data-testid={`word-fill-${line.id}-${index}`}
                      style={{ width: `${fillPercent}%` }}
                    />
                    <span className="word-label">{word.text}</span>
                  </span>
                  {showWordTimes && (
                    <span className="word-time">
                      {(word.startMs / 1000).toFixed(1)}–{(word.endMs / 1000).toFixed(1)}
                    </span>
                  )}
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
              );
            })}
          </div>
          <span className="line-count mono dim">{line.words.length} 词</span>
        </div>
        );
      })}
    </section>
  );
}
