import { useState } from 'react';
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
}

type WordEdit = { lineId: string; index: number; value: string };
type LineEdit = { lineId: string; value: string };

export function LyricTrack({
  timeline,
  onEditWord,
  onEditLine,
  onToggleReviewed,
}: LyricTrackProps) {
  const [wordEdit, setWordEdit] = useState<WordEdit | null>(null);
  const [lineEdit, setLineEdit] = useState<LineEdit | null>(null);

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
          >
            ▶
          </button>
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
                <span
                  key={`${line.id}-w${index}`}
                  className={`lyric-word${word.reviewed ? ' reviewed' : ''}`}
                  data-testid={`lyric-word-${line.id}-${index}`}
                  onClick={
                    onToggleReviewed ? () => onToggleReviewed(line.id, index) : undefined
                  }
                  onDoubleClick={
                    onEditWord && !onToggleReviewed
                      ? () => setWordEdit({ lineId: line.id, index, value: word.text })
                      : undefined
                  }
                >
                  {word.text}
                </span>
              ),
            )}
          </div>
        </div>
      ))}
    </section>
  );
}
