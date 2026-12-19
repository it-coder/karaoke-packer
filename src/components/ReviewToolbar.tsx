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
  onEditAll: () => void;
  onOffsetChange: (ms: number) => void;
  onToggleCompare: () => void;
}

const MODES: Array<{ value: ReviewMode; label: string }> = [
  { value: 'edit', label: '编辑模式' },
  { value: 'highlight', label: '高亮模式' },
  { value: 'delete', label: '删除模式' },
];

const VIEWS: Array<{ value: ReviewView; label: string }> = [
  { value: 'simple', label: '简单' },
  { value: 'advanced', label: '高级' },
  { value: 'waveform', label: '波形图' },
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
  onEditAll,
  onOffsetChange,
  onToggleCompare,
}: ReviewToolbarProps) {
  const [find, setFind] = useState('');
  const [replace, setReplace] = useState('');

  return (
    <section className="review-toolbar" aria-label="审核工具栏">
      <div className="toolbar-group" aria-label="模式">
        {MODES.map((item) => (
          <button
            key={item.value}
            type="button"
            aria-pressed={mode === item.value}
            onClick={() => onModeChange(item.value)}
          >
            {item.label}
          </button>
        ))}
      </div>

      <div className="toolbar-group" aria-label="历史">
        <button type="button" disabled={!canUndo} onClick={onUndo}>
          撤销
        </button>
        <button type="button" disabled={!canRedo} onClick={onRedo}>
          重做
        </button>
        <button type="button" onClick={onUndoAll}>
          全部撤销
        </button>
      </div>

      <div className="toolbar-group" aria-label="查找替换">
        <input aria-label="查找" value={find} onChange={(e) => setFind(e.target.value)} />
        <input aria-label="替换为" value={replace} onChange={(e) => setReplace(e.target.value)} />
        <button type="button" onClick={() => onFindReplace(find, replace)}>
          替换
        </button>
        <button type="button" onClick={onEditAll}>
          编辑全部
        </button>
      </div>

      <div className="toolbar-group" aria-label="全局校准">
        <input
          aria-label="时间偏移"
          type="range"
          min={0}
          max={maxOffsetMs}
          value={offsetMs}
          onChange={(e) => onOffsetChange(Number(e.target.value))}
        />
      </div>

      <div className="toolbar-group" aria-label="对照">
        <button type="button" aria-pressed={compare} onClick={onToggleCompare}>
          对照模式
        </button>
      </div>

      <div className="toolbar-group" aria-label="视图档位">
        {VIEWS.map((item) => (
          <button
            key={item.value}
            type="button"
            aria-pressed={view === item.value}
            onClick={() => onViewChange(item.value)}
          >
            {item.label}
          </button>
        ))}
      </div>
    </section>
  );
}
