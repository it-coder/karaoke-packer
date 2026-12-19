import { useEffect, useReducer, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { LyricTrack } from './LyricTrack';
import { ReviewToolbar } from './ReviewToolbar';
import type { ReviewMode, ReviewView } from './ReviewToolbar';
import { SegmentEditor } from './SegmentEditor';
import { Waveform } from './Waveform';
import {
  createReviewState,
  reviewReducer,
  reviewedCount,
} from '../state/timeline';
import type { ReviewAction } from '../state/timeline';
import { saveTimeline } from '../api';
import type { Timeline } from '../types';

export interface ReviewEditorProps {
  timeline: Timeline;
  /** 有 projectId 时「保存」写回后端 work/timeline.json。 */
  projectId?: string;
  vocalPeaks?: number[];
  instrumentalPeaks?: number[];
  /** 外部可指定初始视图档位（对照模式即 waveform）。 */
  view?: ReviewView;
  mode?: ReviewMode;
  onSave?: (timeline: Timeline) => void | Promise<void>;
  /** 提供时展示打包按钮，把审核后的时间轴交给 App 调 packageProject。 */
  onPackage?: (timeline: Timeline) => void | Promise<void>;
}

export function ReviewEditor({
  timeline,
  projectId,
  vocalPeaks = [],
  instrumentalPeaks = [],
  view,
  mode,
  onSave,
  onPackage,
}: ReviewEditorProps) {
  const [state, dispatch] = useReducer(reviewReducer, timeline, createReviewState);
  const [modeState, setModeState] = useState<ReviewMode>(mode ?? 'edit');
  const [viewState, setViewState] = useState<ReviewView>(view ?? 'advanced');
  const [compare, setCompare] = useState(false);
  const [editingLineId, setEditingLineId] = useState<string | null>(null);
  const [editAllOpen, setEditAllOpen] = useState(false);
  const [currentMs, setCurrentMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [zoom, setZoom] = useState(1);
  const previousView = useRef<ReviewView>(view ?? 'advanced');
  const durationMs = state.timeline.durationMs;
  const progress = reviewedCount(state);

  useEffect(() => {
    if (view) setViewState(view);
  }, [view]);
  useEffect(() => {
    if (mode) setModeState(mode);
  }, [mode]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      if (event.code !== 'Space' || target?.tagName === 'INPUT' || target?.tagName === 'TEXTAREA') {
        return;
      }
      event.preventDefault();
      setPlaying((value) => !value);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => {
      setCurrentMs((value) => Math.min(durationMs, value + 100));
    }, 100);
    return () => window.clearInterval(timer);
  }, [playing, durationMs]);

  function commit(actions: ReviewAction[]) {
    dispatch({ type: 'BATCH', actions });
  }

  function changeView(next: ReviewView) {
    setViewState(next);
    setCompare(next === 'waveform');
    if (next !== 'waveform') previousView.current = next;
  }

  function toggleCompare() {
    if (compare) {
      setCompare(false);
      setViewState(previousView.current);
    } else {
      previousView.current = viewState;
      setCompare(true);
      setViewState('waveform');
    }
  }

  function undoAll() {
    for (let i = 0; i < state.past.length; i += 1) dispatch({ type: 'UNDO' });
  }

  async function save() {
    await onSave?.(state.timeline);
    if (projectId) await saveTimeline(projectId, state.timeline);
  }

  const lineForDialog = editingLineId
    ? state.timeline.lines.find((line) => line.id === editingLineId)
    : undefined;

  const toolbar = (
    <ReviewToolbar
      mode={modeState}
      view={viewState}
      canUndo={state.past.length > 0}
      canRedo={state.future.length > 0}
      offsetMs={state.timeline.offsetMs}
      maxOffsetMs={durationMs}
      compare={compare}
      onModeChange={setModeState}
      onViewChange={changeView}
      onUndo={() => dispatch({ type: 'UNDO' })}
      onRedo={() => dispatch({ type: 'REDO' })}
      onUndoAll={undoAll}
      onFindReplace={(find, replace) =>
        dispatch({ type: 'REPLACE_TEXT', find, replace, caseSensitive: false })
      }
      onEditAll={() => setEditAllOpen((open) => !open)}
      onOffsetChange={(ms) => dispatch({ type: 'SET_OFFSET', ms })}
      onToggleCompare={toggleCompare}
    />
  );

  const lyricProps = {
    timeline: state.timeline,
    onOpenSegment: (lineId: string) => setEditingLineId(lineId),
    onLinePlay: (_lineId: string, startMs: number) => {
      setCurrentMs(startMs);
      setPlaying(true);
    },
    pxPerMs: 0.08 * zoom,
  };

  let viewContent: ReactNode;
  if (viewState === 'simple') {
    viewContent = (
      <div className="view-simple">
        <p data-testid="reviewed-progress">
          已校对 {progress.done} / 总 {progress.total}
        </p>
        <LyricTrack timeline={state.timeline} />
      </div>
    );
  } else if (viewState === 'waveform') {
    viewContent = (
      <div className="view-waveform">
        <div className="wave-row">
          <span>伴奏</span>
          <Waveform
            peaks={instrumentalPeaks}
            durationMs={durationMs}
            onSeek={setCurrentMs}
            className="wave-instrumental"
          />
        </div>
        <div className="wave-row">
          <span>人声</span>
          <Waveform
            peaks={vocalPeaks}
            durationMs={durationMs}
            onSeek={setCurrentMs}
            className="wave-vocal"
          />
        </div>
        <div
          className="playhead"
          data-testid="playhead"
          style={{ left: `${durationMs > 0 ? (currentMs / durationMs) * 100 : 0}%` }}
        />
        <LyricTrack {...lyricProps} />
      </div>
    );
  } else {
    viewContent = (
      <div className="view-advanced">
        <LyricTrack
          {...lyricProps}
          onEditWord={
            modeState === 'edit'
              ? (lineId, index, text) =>
                  dispatch({ type: 'EDIT_WORD_TEXT', lineId, wordIndex: index, text })
              : undefined
          }
          onEditLine={
            modeState === 'edit'
              ? (lineId, text) => dispatch({ type: 'EDIT_LINE_TEXT', lineId, text })
              : undefined
          }
          onToggleReviewed={
            modeState === 'highlight'
              ? (lineId, index) => dispatch({ type: 'TOGGLE_REVIEWED', lineId, wordIndex: index })
              : undefined
          }
          onDeleteWord={
            modeState === 'delete'
              ? (lineId, index) => dispatch({ type: 'DELETE_WORD', lineId, wordIndex: index })
              : undefined
          }
          onWordBoundary={
            modeState === 'edit'
              ? (lineId, index, edge, ms) =>
                  dispatch({ type: 'SET_WORD_BOUNDARY', lineId, wordIndex: index, edge, ms })
              : undefined
          }
        />
      </div>
    );
  }

  return (
    <section className="review-editor" aria-label="歌词审核">
      {toolbar}
      {editAllOpen && (
        <div className="edit-all">
          {state.timeline.lines.map((line, index) => (
            <label key={line.id}>
              第 {index + 1} 行
              <input
                aria-label={`整行 ${index + 1}`}
                defaultValue={line.text}
                onChange={(e) => {
                  const texts = state.timeline.lines.map((l, i) =>
                    i === index ? e.target.value : l.text,
                  );
                  dispatch({ type: 'EDIT_ALL_LINES', texts });
                }}
              />
            </label>
          ))}
        </div>
      )}
      <p className="time-display" data-testid="time-display">
        {Math.floor(currentMs / 1000)}s / {Math.floor(durationMs / 1000)}s
      </p>
      <div className="zoom-controls">
        <button type="button" onClick={() => setZoom((z) => Math.max(0.25, z / 1.5))}>
          缩小
        </button>
        <button type="button" onClick={() => setZoom((z) => Math.min(8, z * 1.5))}>
          放大
        </button>
      </div>
      {viewContent}
      {lineForDialog && (
        <SegmentEditor
          line={lineForDialog}
          voicePeaks={vocalPeaks}
          durationMs={durationMs}
          onCommit={commit}
          onClose={() => setEditingLineId(null)}
        />
      )}
      <button type="button" className="review-save" onClick={save}>
        保存时间轴
      </button>
      {onPackage && (
        <button
          type="button"
          className="review-package"
          onClick={() => void onPackage(state.timeline)}
        >
          打包 .kpkg
        </button>
      )}
    </section>
  );
}
