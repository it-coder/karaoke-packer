import { useRef, useState } from 'react';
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
}: SegmentEditorProps) {
  const initial = useRef<ReviewState>({
    timeline: miniTimeline(line, durationMs),
    past: [],
    future: [],
  });
  const [state, setState] = useState<ReviewState>(initial.current);
  const stateRef = useRef(state);
  const actionsRef = useRef<ReviewAction[]>([]);
  const draft = state.timeline.lines[0];
  const lineId = line.id;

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
    aligned.words.forEach((word, index) => {
      const original = draft.words[index];
      if (!original || (word.startMs === original.startMs && word.endMs === original.endMs)) {
        return;
      }
      apply({
        type: 'EDIT_WORD_BOUNDS_EXACT',
        lineId,
        wordIndex: index,
        startMs: word.startMs,
        endMs: word.endMs,
      });
    });
  }

  function recheck() {
    if (!draft) return;
    draft.words.forEach((word, index) => {
      if (word.reviewed) apply({ type: 'TOGGLE_REVIEWED', lineId, wordIndex: index });
    });
  }

  function save() {
    onCommit([...actionsRef.current]);
    onClose();
  }

  const words = draft?.words ?? [];
  return (
    <section className="segment-editor" role="dialog" aria-label="片段编辑">
      <h2>片段编辑：{line.text}</h2>
      <div className="seg-ruler" data-testid="seg-ruler">
        <span>0:00</span>
        <span>{Math.round(durationMs / 1000)}s</span>
      </div>
      <div className="seg-bar" aria-label="片段条">
        {words.map((word, index) => (
          <div
            key={`block-${index}`}
            className="seg-block"
            data-testid={`seg-block-${index}`}
            style={{
              left: `${(word.startMs / durationMs) * 100}%`,
              width: `${((word.endMs - word.startMs) / durationMs) * 100}%`,
            }}
            title={`${word.text} ${word.startMs}–${word.endMs}`}
          >
            {word.text}
          </div>
        ))}
      </div>

      {words.map((word, index) => (
        <div className="seg-word-row" key={`word-${index}`}>
          <input
            className="seg-text"
            data-testid={`seg-text-${index}`}
            aria-label={`词 ${index} 文本`}
            value={word.text}
            onChange={(e) =>
              apply({ type: 'EDIT_WORD_TEXT', lineId, wordIndex: index, text: e.target.value })
            }
          />
          <input
            type="number"
            className="seg-start"
            data-testid={`seg-start-${index}`}
            aria-label={`词 ${index} 开始毫秒`}
            value={word.startMs}
            onChange={(e) =>
              apply({
                type: 'EDIT_WORD_BOUNDS_EXACT',
                lineId,
                wordIndex: index,
                startMs: numberValue(e.target.value, word.startMs),
                endMs: word.endMs,
              })
            }
          />
          <span aria-hidden="true">→</span>
          <input
            type="number"
            className="seg-end"
            data-testid={`seg-end-${index}`}
            aria-label={`词 ${index} 结束毫秒`}
            value={word.endMs}
            onChange={(e) =>
              apply({
                type: 'EDIT_WORD_BOUNDS_EXACT',
                lineId,
                wordIndex: index,
                startMs: word.startMs,
                endMs: numberValue(e.target.value, word.endMs),
              })
            }
          />
          <button type="button" onClick={() => apply({ type: 'ADD_WORD', lineId, afterIndex: index, text: '新词' })}>
            添加词-{index}
          </button>
          <button type="button" onClick={() => apply({ type: 'MERGE_WORDS', lineId, wordIndex: index })}>
            合并-{index}
          </button>
          <button type="button" onClick={() => apply({ type: 'SPLIT_WORD', lineId, wordIndex: index })}>
            拆分-{index}
          </button>
          <button type="button" onClick={() => apply({ type: 'DELETE_WORD', lineId, wordIndex: index })}>
            删除-{index}
          </button>
          <span className="seg-reviewed">{word.reviewed ? '已校对' : '待校对'}</span>
        </div>
      ))}

      <div className="seg-footer">
        <button type="button" onClick={autoAlign}>
          一键自动匹配
        </button>
        <button type="button" onClick={recheck}>
          重新校对
        </button>
        <button type="button" onClick={() => apply({ type: 'DELETE_LINE', lineId })}>
          删除片段
        </button>
        <button type="button" onClick={onClose}>
          取消
        </button>
        <button type="button" onClick={save}>
          保存
        </button>
      </div>
    </section>
  );
}
