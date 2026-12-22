import { useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import { autoAlignLine } from '../state/align';
import { reviewReducer } from '../state/timeline';
import type { ReviewAction, ReviewState } from '../state/timeline';
import type { LyricLine, Timeline } from '../types';

export interface SegmentEditorProps {
  line: LyricLine;
  voicePeaks: number[];
  durationMs: number;
  /** 上层把收到的 action 包进 BATCH 一次性 dispatch。 */
  onCommit: (actions: ReviewAction[]) => void;
  onClose: () => void;
  /** 片段号（1-based），用于标题栏。 */
  index?: number;
  /** 当前播放头位置（ms），缺省时用弹窗内的点击位置。 */
  currentMs?: number;
  /** 点击标尺 / 片段条 / 词块后 seek 并播放；第二参数为试听终点。 */
  onAudition?: (startMs: number, endMs?: number) => void;
}

function miniTimeline(line: LyricLine, durationMs: number): Timeline {
  return {
    version: 1,
    language: 'zh',
    durationMs,
    offsetMs: 0,
    lines: [line],
  };
}

function numberValue(raw: string, fallback: number): number {
  const value = Number(raw);
  return Number.isFinite(value) ? value : fallback;
}

function pct(ms: number, windowStartMs: number, spanMs: number): number {
  return spanMs > 0 ? ((ms - windowStartMs) / spanMs) * 100 : 0;
}

/**
 * 片段编辑弹窗：所有改动先用同一个 reducer 在弹窗内暂存为 action 列表，
 * 点「保存」时才把整组 action 交给上层，作为一步历史提交。
 */
export function SegmentEditor({
  line,
  voicePeaks,
  durationMs,
  onCommit,
  onClose,
  index,
  currentMs,
  onAudition,
}: SegmentEditorProps) {
  const initial = useRef<ReviewState>({
    timeline: miniTimeline(line, durationMs),
    past: [],
    future: [],
  });
  const [state, setState] = useState<ReviewState>(initial.current);
  const [cursorMs, setCursorMs] = useState<number | null>(null);
  const [lookup, setLookup] = useState('');
  const stateRef = useRef(state);
  const actionsRef = useRef<ReviewAction[]>([]);
  const draft = state.timeline.lines[0];
  const lineId = line.id;
  const words = draft?.words ?? [];

  // 标尺窗口：片段起止各留 1s 余量，最小 5s，钳制到歌曲总时长。
  const spanMs = Math.max(1000, durationMs);
  const pad = 1000;
  const minSpan = 5000;
  let windowStartMs = Math.max(0, Math.floor((line.startMs - pad) / 1000) * 1000);
  let windowEndMs = Math.min(spanMs, Math.ceil((line.endMs + pad) / 1000) * 1000);
  if (windowEndMs - windowStartMs < minSpan) {
    windowEndMs = Math.min(spanMs, windowStartMs + minSpan);
    windowStartMs = Math.max(0, windowEndMs - minSpan);
  }
  const windowSpan = Math.max(1, windowEndMs - windowStartMs);
  const ticks: number[] = [];
  for (let t = Math.ceil(windowStartMs / 1000) * 1000; t <= windowEndMs; t += 1000) {
    ticks.push(t);
  }
  const playheadMs = currentMs ?? cursorMs;
  const segmentLeft = pct(draft?.startMs ?? line.startMs, windowStartMs, windowSpan);
  const segmentWidth = pct((draft?.endMs ?? line.endMs) - (draft?.startMs ?? line.startMs), 0, windowSpan);

  function apply(action: ReviewAction) {
    const next = reviewReducer(stateRef.current, action);
    if (next.timeline === stateRef.current.timeline) return;
    stateRef.current = next;
    actionsRef.current.push(action);
    setState(next);
  }

  function autoAlign() {
    if (!draft) return;
    const aligned = autoAlignLine(draft, voicePeaks, durationMs);
    if (aligned === draft) return;
    aligned.words.forEach((word, i) => {
      const original = draft.words[i];
      if (!original || (word.startMs === original.startMs && word.endMs === original.endMs)) {
        return;
      }
      apply({
        type: 'EDIT_WORD_BOUNDS_EXACT',
        lineId,
        wordIndex: i,
        startMs: word.startMs,
        endMs: word.endMs,
      });
    });
  }

  function recheck() {
    if (!draft) return;
    draft.words.forEach((word, i) => {
      if (word.reviewed) apply({ type: 'TOGGLE_REVIEWED', lineId, wordIndex: i });
    });
  }

  function save() {
    onCommit([...actionsRef.current]);
    onClose();
  }

  function auditionFromEvent(event: MouseEvent<HTMLElement>, endMs: number) {
    const rect = event.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
    const ms = Math.round(windowStartMs + ratio * windowSpan);
    setCursorMs(ms);
    onAudition?.(ms, endMs);
  }

  const title = `编辑片段 ${index ?? ''} (${((draft?.startMs ?? line.startMs) / 1000).toFixed(2)} – ${((draft?.endMs ?? line.endMs) / 1000).toFixed(2)})`;

  return (
    <div className="modal-backdrop" role="presentation">
      <section className="modal segment-editor" role="dialog" aria-label="片段编辑">
        <header className="seg-header">
          <div className="seg-header-left">
            <h2>
              {title} <span aria-hidden="true">▶</span>
            </h2>
            <span className="tag tag-blue">点击试听</span>
          </div>
          <div className="seg-header-right">
            <button
              type="button"
              className="btn-sm btn-pink"
              aria-label="一键自动匹配"
              onClick={() => {
                autoAlign();
                onAudition?.(draft?.startMs ?? line.startMs, draft?.endMs ?? line.endMs);
              }}
            >
              <span aria-hidden="true">⚡</span> 自动匹配时
            </button>
            <button
              type="button"
              className="btn-sm btn-icon"
              aria-label="关闭"
              onClick={onClose}
            >
              ✕
            </button>
          </div>
        </header>

        <div className="seg-ruler-area">
          <div
            className="seg-ruler"
            data-testid="seg-ruler"
            onClick={(e) => auditionFromEvent(e, draft?.endMs ?? line.endMs)}
          >
            {ticks.map((t) => (
              <span key={t}>
                <span className="seg-tick" style={{ left: `${pct(t, windowStartMs, windowSpan)}%` }} />
                <span className="seg-tick-label" style={{ left: `${pct(t, windowStartMs, windowSpan)}%` }}>
                  {Math.round(t / 1000)}s
                </span>
              </span>
            ))}
          </div>
          <div className="kicker" style={{ margin: '2px 0 10px' }}>
            点标尺跳转并播放 · 点片段条试听整段 · 点词块试听该词区间
          </div>

          <div
            className="seg-bar"
            aria-label="片段条"
            onClick={(e) => auditionFromEvent(e, draft?.endMs ?? line.endMs)}
          >
            <div
              className="seg-range"
              style={{ left: `${segmentLeft}%`, width: `${segmentWidth}%` }}
            />
            {words.map((word, i) => (
              <div
                key={`block-${i}`}
                className="seg-block"
                data-testid={`seg-block-${i}`}
                style={{
                  left: `${pct(word.startMs, windowStartMs, windowSpan)}%`,
                  width: `${pct(word.endMs - word.startMs, 0, windowSpan)}%`,
                }}
                title={`${word.text} ${word.startMs}–${word.endMs}ms`}
                onClick={(e) => {
                  e.stopPropagation();
                  setCursorMs(word.startMs);
                  onAudition?.(word.startMs, word.endMs);
                }}
              >
                {word.text}
              </div>
            ))}
            {playheadMs !== null && (
              <div
                className="playhead"
                style={{ left: `${pct(playheadMs, windowStartMs, windowSpan)}%` }}
              />
            )}
          </div>
        </div>

        <div className="seg-colheads kicker">
          <span>文本</span>
          <span>词操作</span>
          <span>开始 (ms)</span>
          <span />
          <span>结束 (ms)</span>
          <span />
          <span>校对点</span>
        </div>

        <div className="seg-word-list">
          {words.map((word, i) => (
            <div className="seg-word-row" key={`word-${i}`}>
              <input
                className="seg-text"
                data-testid={`seg-text-${i}`}
                aria-label={`词 ${i} 文本`}
                value={word.text}
                onChange={(e) =>
                  apply({ type: 'EDIT_WORD_TEXT', lineId, wordIndex: i, text: e.target.value })
                }
              />
              <div className="seg-word-actions">
                <button
                  type="button"
                  className="link link-pink"
                  onClick={() => apply({ type: 'ADD_WORD', lineId, afterIndex: i, text: '新词' })}
                >
                  + Add Word
                </button>
                <button
                  type="button"
                  className="link link-green"
                  onClick={() => apply({ type: 'ADD_WORD', lineId, afterIndex: i, text: '' })}
                >
                  + Add Segment
                </button>
                <button
                  type="button"
                  className="link link-orange"
                  onClick={() => apply({ type: 'MERGE_WORDS', lineId, wordIndex: i })}
                >
                  Merge Segment
                </button>
                <button
                  type="button"
                  className="link link-yellow"
                  onClick={() => apply({ type: 'SPLIT_WORD', lineId, wordIndex: i })}
                >
                  Split Segment
                </button>
              </div>
              <input
                type="number"
                className="seg-start"
                data-testid={`seg-start-${i}`}
                aria-label={`词 ${i} 开始毫秒`}
                value={word.startMs}
                onChange={(e) =>
                  apply({
                    type: 'EDIT_WORD_BOUNDS_EXACT',
                    lineId,
                    wordIndex: i,
                    startMs: numberValue(e.target.value, word.startMs),
                    endMs: word.endMs,
                  })
                }
              />
              <span className="seg-arrow" aria-hidden="true">→</span>
              <input
                type="number"
                className="seg-end"
                data-testid={`seg-end-${i}`}
                aria-label={`词 ${i} 结束毫秒`}
                value={word.endMs}
                onChange={(e) =>
                  apply({
                    type: 'EDIT_WORD_BOUNDS_EXACT',
                    lineId,
                    wordIndex: i,
                    startMs: word.startMs,
                    endMs: numberValue(e.target.value, word.endMs),
                  })
                }
              />
              <button
                type="button"
                className="seg-delete"
                aria-label={`删除词 ${i}`}
                onClick={() => apply({ type: 'DELETE_WORD', lineId, wordIndex: i })}
              >
                ✕
              </button>
              <span
                className={`seg-reviewed${word.reviewed ? ' is-reviewed' : ''}`}
                onClick={() => apply({ type: 'TOGGLE_REVIEWED', lineId, wordIndex: i })}
                style={{ cursor: 'pointer' }}
                title="点击切换校对状态"
              >
                <span className="dot" />
                {word.reviewed ? '已校对' : '待校对'}
              </span>
            </div>
          ))}
        </div>

        <footer className="seg-footer">
          <input
            className="seg-lookup"
            aria-label="键盘查词"
            placeholder="键盘查词…"
            value={lookup}
            onChange={(e) => setLookup(e.target.value)}
          />
          <button type="button" className="btn-sm" onClick={recheck}>
            重新校对
          </button>
          <button type="button" className="btn-sm btn-danger" onClick={() => apply({ type: 'DELETE_LINE', lineId })}>
            删除片段
          </button>
          <span className="spacer" />
          <button type="button" className="btn-sm" onClick={onClose}>
            取消
          </button>
          <button type="button" className="btn-sm btn-pink" style={{ padding: '0 20px' }} onClick={save}>
            保存
          </button>
        </footer>
      </section>
    </div>
  );
}
