import type { LyricLine, LyricWord, Timeline } from '../types';

/** 时间与文字、校对状态共用同一历史栈；上限 50 步。 */
export const HISTORY_LIMIT = 50;

export type ReviewState = {
  timeline: Timeline;
  past: Timeline[];
  future: Timeline[];
};

export type ReviewAction =
  | {
      type: 'SET_WORD_BOUNDARY';
      lineId: string;
      wordIndex: number;
      edge: 'start' | 'end';
      ms: number;
    }
  | { type: 'MOVE_LINE'; lineId: string; deltaMs: number }
  | { type: 'SET_OFFSET'; ms: number }
  | { type: 'EDIT_WORD_TEXT'; lineId: string; wordIndex: number; text: string }
  | { type: 'EDIT_LINE_TEXT'; lineId: string; text: string }
  | { type: 'TOGGLE_REVIEWED'; lineId: string; wordIndex: number }
  | { type: 'REPLACE_TEXT'; find: string; replace: string; caseSensitive: boolean }
  | { type: 'EDIT_ALL_LINES'; texts: string[] }
  | { type: 'UNDO' }
  | { type: 'REDO' };

export function createReviewState(timeline: Timeline): ReviewState {
  return { timeline, past: [], future: [] };
}

/** 新词默认待校对（与 Rust 端 `#[serde(default)] reviewed` 一致）。 */
export function createWord(text: string, startMs: number, endMs: number): LyricWord {
  return { text, startMs, endMs, reviewed: false };
}

/** 纯选择器：统计已校对词数 / 总词数，不修改状态。 */
export function reviewedCount(state: ReviewState): { done: number; total: number } {
  const words = state.timeline.lines.flatMap((line) => line.words);
  return { done: words.filter((w) => w.reviewed).length, total: words.length };
}

function finite(ms: number): number {
  return Number.isFinite(ms) ? ms : 0;
}

function clamp(ms: number, durationMs: number): number {
  return Math.max(0, Math.min(finite(ms), durationMs));
}

/** 任何产生新时间轴的 action 都清 future，并把旧快照压栈（上限 50）。 */
function commit(state: ReviewState, timeline: Timeline): ReviewState {
  if (timeline === state.timeline) return state;
  return {
    timeline,
    past: [...state.past, state.timeline].slice(-HISTORY_LIMIT),
    future: [],
  };
}

function replaceLine(timeline: Timeline, lineId: string, update: (line: LyricLine) => LyricLine): Timeline {
  let changed = false;
  const lines = timeline.lines.map((line) => {
    if (line.id !== lineId) return line;
    const next = update(line);
    if (next === line) return line;
    changed = true;
    return next;
  });
  return changed ? { ...timeline, lines } : timeline;
}

/** 词边界变动后，让行的起止跟随词范围，保持行/词单调一致。 */
function refreshLineBounds(line: LyricLine): LyricLine {
  if (line.words.length === 0) return line;
  const startMs = Math.min(...line.words.map((w) => w.startMs));
  const endMs = Math.max(...line.words.map((w) => w.endMs));
  if (startMs === line.startMs && endMs === line.endMs) return line;
  return { ...line, startMs, endMs };
}

export function reviewReducer(state: ReviewState, action: ReviewAction): ReviewState {
  const timeline = state.timeline;
  const durationMs = timeline.durationMs;

  switch (action.type) {
    case 'SET_WORD_BOUNDARY': {
      const requested = clamp(action.ms, durationMs);
      const next = replaceLine(timeline, action.lineId, (line) => {
        const word = line.words[action.wordIndex];
        if (!word) return line;
        let ms: number;
        if (action.edge === 'start') {
          // 下界：前一词的 end（首词为 0）；上界：本词 end - 1，保证 start < end。
          const prevEnd = action.wordIndex > 0 ? line.words[action.wordIndex - 1].endMs : 0;
          const lo = clamp(prevEnd, durationMs);
          const hi = Math.max(lo, word.endMs - 1);
          ms = Math.min(Math.max(requested, lo), hi);
          if (ms === word.startMs) return line;
        } else {
          // 下界：本词 start + 1；上界：后一词的 start（末词为 durationMs）。
          const nextStart =
            action.wordIndex < line.words.length - 1
              ? line.words[action.wordIndex + 1].startMs
              : durationMs;
          const lo = clamp(word.startMs + 1, durationMs);
          const hi = Math.max(lo, clamp(nextStart, durationMs));
          ms = Math.min(Math.max(requested, lo), hi);
          if (ms === word.endMs) return line;
        }
        const words = line.words.map((w, i) =>
          i === action.wordIndex
            ? { ...w, [action.edge === 'start' ? 'startMs' : 'endMs']: ms }
            : w,
        );
        return refreshLineBounds({ ...line, words });
      });
      return commit(state, next);
    }

    case 'MOVE_LINE': {
      const delta = finite(action.deltaMs);
      const next = replaceLine(timeline, action.lineId, (line) => {
        const minStart = Math.min(line.startMs, ...line.words.map((w) => w.startMs));
        const maxEnd = Math.max(line.endMs, ...line.words.map((w) => w.endMs));
        // 整行同加 delta：钳制到整行可移动范围，词间相对时间不变。
        const shiftMs = Math.max(-minStart, Math.min(delta, durationMs - maxEnd));
        if (shiftMs === 0) return line;
        const shift = (ms: number) => clamp(ms + shiftMs, durationMs);
        return {
          ...line,
          startMs: shift(line.startMs),
          endMs: shift(line.endMs),
          words: line.words.map((w) => ({
            ...w,
            startMs: shift(w.startMs),
            endMs: shift(w.endMs),
          })),
        };
      });
      return commit(state, next);
    }

    case 'SET_OFFSET': {
      const ms = clamp(action.ms, durationMs);
      if (ms === timeline.offsetMs) return state;
      return commit(state, { ...timeline, offsetMs: ms });
    }

    case 'EDIT_WORD_TEXT': {
      const next = replaceLine(timeline, action.lineId, (line) => {
        const word = line.words[action.wordIndex];
        if (!word || word.text === action.text) return line;
        return {
          ...line,
          words: line.words.map((w, i) =>
            i === action.wordIndex ? { ...w, text: action.text } : w,
          ),
        };
      });
      return commit(state, next);
    }

    case 'EDIT_LINE_TEXT': {
      // 简化策略（任务 19）：只改 line.text，不改 word.text / 词时间。
      const next = replaceLine(timeline, action.lineId, (line) =>
        line.text === action.text ? line : { ...line, text: action.text },
      );
      return commit(state, next);
    }

    case 'TOGGLE_REVIEWED': {
      // 两态切换是元数据操作：共用历史栈，但不触碰时间/文字。
      const next = replaceLine(timeline, action.lineId, (line) => {
        const word = line.words[action.wordIndex];
        if (!word) return line;
        return {
          ...line,
          words: line.words.map((w, i) =>
            i === action.wordIndex ? { ...w, reviewed: !w.reviewed } : w,
          ),
        };
      });
      return commit(state, next);
    }

    case 'REPLACE_TEXT': {
      // 空 find 视为 noop：不进历史栈（避免 String.replace 的插入语义）。
      if (action.find.length === 0) return state;
      const needle = action.caseSensitive ? action.find : action.find.toLowerCase();
      let changed = false;
      const lines = timeline.lines.map((line) => {
        let lineChanged = false;
        const words = line.words.map((word) => {
          const hay = action.caseSensitive ? word.text : word.text.toLowerCase();
          if (!hay.includes(needle)) return word;
          let text = '';
          let from = 0;
          for (;;) {
            const idx = hay.indexOf(needle, from);
            if (idx === -1) break;
            text += word.text.slice(from, idx) + action.replace;
            from = idx + needle.length;
          }
          text += word.text.slice(from);
          lineChanged = true;
          return { ...word, text };
        });
        if (!lineChanged) return line;
        changed = true;
        return { ...line, words };
      });
      return changed ? commit(state, { ...timeline, lines }) : state;
    }

    case 'EDIT_ALL_LINES': {
      // 按行索引批量改 line.text；词文本与词时间不变。
      let changed = false;
      const lines = timeline.lines.map((line, i) => {
        const text = action.texts[i];
        if (text === undefined || text === line.text) return line;
        changed = true;
        return { ...line, text };
      });
      return changed ? commit(state, { ...timeline, lines }) : state;
    }

    case 'UNDO': {
      if (state.past.length === 0) return state;
      return {
        timeline: state.past[state.past.length - 1],
        past: state.past.slice(0, -1),
        future: [timeline, ...state.future].slice(0, HISTORY_LIMIT),
      };
    }

    case 'REDO': {
      if (state.future.length === 0) return state;
      return {
        timeline: state.future[0],
        past: [...state.past, timeline].slice(-HISTORY_LIMIT),
        future: state.future.slice(1),
      };
    }
  }
}
