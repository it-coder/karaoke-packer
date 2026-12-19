import type { Timeline } from '../types';

function formatMs(ms: number): string {
  const totalSeconds = Math.floor(ms / 1000);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return `${minutes}:${String(seconds).padStart(2, '0')}`;
}

/** 阶段 3 只读展示： transcript 初稿的行/词，播放按钮仅占位。 */
export function LyricTrack({ timeline }: { timeline: Timeline }) {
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
          <span className="line-text">{line.text}</span>
          <div className="line-words">
            {line.words.map((word, index) => (
              <span
                key={`${line.id}-w${index}`}
                className={`lyric-word${word.reviewed ? ' reviewed' : ''}`}
                data-testid={`lyric-word-${line.id}-${index}`}
              >
                {word.text}
              </span>
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}
