import { useState } from 'react';

export type ReviewMode = 'edit' | 'highlight' | 'delete';
export type ReviewView = 'simple' | 'advanced' | 'waveform';

export interface ReviewToolbarProps {
  mode: ReviewMode;
  view: ReviewView;
  canUndo: boolean;
  canRedo: boolean;
  offsetMs: number;
  maxOffsetMs: number;
  compare: boolean;
  onModeChange: (mode: ReviewMode) => void;
  onViewChange: (view: ReviewView) => void;
  onUndo: () => void;
  onRedo: () => void;
  onUndoAll: () => void;
  onFindReplace: (find: string, replace: string) => void;
  onOffsetChange: (ms: number) => void;
  onToggleCompare: () => void;
}

const MODES: Array<{ value: ReviewMode; label: string; icon: string }> = [
  { value: 'edit', label: '编辑模式', icon: '✎' },
  { value: 'highlight', label: '高亮模式', icon: '◔' },
  { value: 'delete', label: '删除模式', icon: '×' },
];

const VIEWS: Array<{ value: ReviewView; label: string; icon: string }> = [
  { value: 'simple', label: '简单', icon: 'T' },
  { value: 'advanced', label: '高级', icon: '⏱' },
  { value: 'waveform', label: '波形图', icon: '〰' },
];

export function ReviewToolbar({
  mode,
  view,
  canUndo,
  canRedo,
  offsetMs,
  maxOffsetMs,
  compare,
  onModeChange,
  onViewChange,
  onUndo,
  onRedo,
  onUndoAll,
  onFindReplace,
  onOffsetChange,
  onToggleCompare,
}: ReviewToolbarProps) {
  const [find, setFind] = useState('');
  const [replace, setReplace] = useState('');

  return (
    <section className="review-toolbar" data-testid="review-toolbar" aria-label="审核工具栏">
      <div className="pill-group" aria-label="模式">
        {MODES.map((item) => (
          <button
            key={item.value}
            type="button"
            className="pill"
            aria-pressed={mode === item.value}
            onClick={() => onModeChange(item.value)}
          >
            <span aria-hidden="true">{item.icon}</span> {item.label}
          </button>
        ))}
      </div>

      <div className="pill-group" aria-label="历史">
        <button type="button" className="pill" disabled={!canUndo} onClick={onUndo}>
          <span aria-hidden="true">↶</span> 撤销
        </button>
        <button type="button" className="pill" disabled={!canRedo} onClick={onRedo}>
          <span aria-hidden="true">↷</span> 重做
        </button>
        <button type="button" className="pill undo-all" onClick={onUndoAll}>
          <span aria-hidden="true">⟲</span> 全部撤销
        </button>
      </div>

      <div className="toolbar-group" aria-label="查找替换">
        <input
          className="find-input"
          aria-label="查找"
          placeholder="查找…"
          value={find}
          onChange={(e) => setFind(e.target.value)}
        />
        <input
          className="replace-input"
          aria-label="替换为"
          placeholder="替换为…"
          value={replace}
          onChange={(e) => setReplace(e.target.value)}
        />
        <button type="button" className="btn-sm" onClick={() => onFindReplace(find, replace)}>
          替换
        </button>
      </div>

      <div className="toolbar-group" aria-label="全局校准">
        <span className="kicker" style={{ whiteSpace: 'nowrap' }}>时间偏移</span>
        <input
          className="offset-range"
          aria-label="时间偏移"
          type="range"
          min={-maxOffsetMs}
          max={maxOffsetMs}
          value={offsetMs}
          onChange={(e) => onOffsetChange(Number(e.target.value))}
        />
        <span className="mono offset-value" data-testid="offset-value">
          {offsetMs > 0 ? '+' : ''}{offsetMs} ms
        </span>
      </div>

      <button
        type="button"
        className="pill"
        aria-pressed={compare}
        onClick={onToggleCompare}
      >
        <span aria-hidden="true">◫</span> 对照模式
      </button>

      <div className="seg" aria-label="视图档位">
        {VIEWS.map((item) => (
          <button
            key={item.value}
            type="button"
            className="seg-item"
            aria-pressed={view === item.value}
            onClick={() => onViewChange(item.value)}
          >
            <span aria-hidden="true">{item.icon}</span> {item.label}
          </button>
        ))}
      </div>
    </section>
  );
}
