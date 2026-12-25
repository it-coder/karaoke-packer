import { useEffect, useReducer, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { LyricTrack } from './LyricTrack';
import { ReviewToolbar } from './ReviewToolbar';
import type { ReviewMode, ReviewView } from './ReviewToolbar';
import { SegmentEditor } from './SegmentEditor';
import { Waveform } from './Waveform';
import { WaveformLyricTrack } from './WaveformLyricTrack';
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
  /** 审核页播放用的音轨 asset URL（由 App 转换）；缺省时播放按钮不产生声音。 */
  originalSrc?: string;
  vocalSrc?: string;
  instrumentalSrc?: string;
  /** 同步歌词副栏的歌曲标签（设计稿「青藏高原 · 李娜」）。 */
  title?: string;
  artist?: string;
  /** 提供时在底栏展示返回详情入口。 */
  onBack?: () => void;
  /** 外部可指定初始视图档位（对照模式即 waveform）。 */
  view?: ReviewView;
  mode?: ReviewMode;
  onSave?: (timeline: Timeline) => void | Promise<void>;
  /** 提供时展示打包按钮，把审核后的时间轴交给 App 调 packageProject。 */
  onPackage?: (timeline: Timeline) => void | Promise<void>;
  /** 最近一次打包产物路径，提供时在底栏展示「已打包」成功提示。 */
  packagePath?: string | null;
  /** 提供时展示「参考歌词对齐」入口。 */
  onImportReference?: () => void;
}

function clock(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`;
}

/** 底部播放头读数，精确到 0.01 秒（设计稿「播放头 00:25.72」）。 */
function clockPrecise(ms: number): string {
  const total = Math.floor(ms / 10);
  const centis = total % 100;
  return `${clock(Math.floor(total / 100) * 10)}.${String(centis).padStart(2, '0')}`;
}

export function ReviewEditor({
  timeline,
  projectId,
  vocalPeaks = [],
  instrumentalPeaks = [],
  originalSrc,
  vocalSrc,
  instrumentalSrc,
  title,
  artist,
  onBack,
  view,
  mode,
  onSave,
  onPackage,
  packagePath,
  onImportReference,
}: ReviewEditorProps) {
  const [state, dispatch] = useReducer(reviewReducer, timeline, createReviewState);
  const [modeState, setModeState] = useState<ReviewMode>(mode ?? 'edit');
  const [viewState, setViewState] = useState<ReviewView>(view ?? 'advanced');
  const [compare, setCompare] = useState(false);
  const [editingLineId, setEditingLineId] = useState<string | null>(null);
  const [currentMs, setCurrentMs] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [audioTrack, setAudioTrack] = useState<'original' | 'instrumental' | 'vocal'>('original');
  const [zoom, setZoom] = useState(1);
  const [auditionEndMs, setAuditionEndMs] = useState<number | null>(null);
  const previousView = useRef<ReviewView>(view ?? 'advanced');
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const durationMs = state.timeline.durationMs;
  const progress = reviewedCount(state);
  const currentMsRef = useRef(currentMs);
  currentMsRef.current = currentMs;
  const playingRef = useRef(playing);
  playingRef.current = playing;
  const activeSrc =
    (audioTrack === 'original' && originalSrc) ||
    (audioTrack === 'vocal' && vocalSrc) ||
    (audioTrack === 'instrumental' && instrumentalSrc) ||
    originalSrc ||
    instrumentalSrc ||
    vocalSrc;

  useEffect(() => {
    if (view) setViewState(view);
  }, [view]);
  useEffect(() => {
    if (mode) setModeState(mode);
  }, [mode]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName;
      if (
        event.code !== 'Space' ||
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        tag === 'BUTTON'
      ) {
        return;
      }
      event.preventDefault();
      setPlaying((value) => !value);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  // 播放状态 → 真实音频元素。
  useEffect(() => {
    const audio = audioRef.current;
    if (!audio) return;
    if (!playing) {
      audio.pause();
      return;
    }
    // 已播到结尾再点播放：从头开始。
    if (audio.ended || currentMsRef.current >= durationMs) {
      audio.currentTime = 0;
      setCurrentMs(0);
    } else if (Math.abs(audio.currentTime * 1000 - currentMsRef.current) > 200) {
      audio.currentTime = currentMsRef.current / 1000;
    }
    try {
      const result = audio.play();
      if (result && typeof result.catch === 'function') {
        result.catch(() => setPlaying(false));
      }
    } catch {
      setPlaying(false);
    }
  }, [playing, durationMs]);

  // 切换音轨（伴奏/人声）后保持播放位置，原本在播则继续播。
  useEffect(() => {
    const audio = audioRef.current;
    if (!audio || !activeSrc) return;
    const resume = playingRef.current;
    const posMs = currentMsRef.current;
    const onLoaded = () => {
      audio.currentTime = posMs / 1000;
      if (!resume) return;
      try {
        const result = audio.play();
        if (result && typeof result.catch === 'function') {
          result.catch(() => setPlaying(false));
        }
      } catch {
        setPlaying(false);
      }
    };
    audio.addEventListener('loadedmetadata', onLoaded, { once: true });
    return () => audio.removeEventListener('loadedmetadata', onLoaded);
  }, [activeSrc]);

  // 播放中以音频真实进度驱动播放头；试听区间到达终点时停止。
  useEffect(() => {
    if (!playing) return;
    const timer = window.setInterval(() => {
      const audio = audioRef.current;
      if (!audio || audio.paused) return;
      const ms = Math.min(durationMs, Math.round(audio.currentTime * 1000));
      if (auditionEndMs !== null && ms >= auditionEndMs) {
        audio.pause();
        setPlaying(false);
        setCurrentMs(auditionEndMs);
        setAuditionEndMs(null);
        return;
      }
      setCurrentMs(ms);
    }, 100);
    return () => window.clearInterval(timer);
  }, [playing, durationMs, auditionEndMs]);

  function seekTo(ms: number, endMs?: number) {
    const clamped = Math.max(0, Math.min(durationMs, Math.round(ms)));
    setCurrentMs(clamped);
    setAuditionEndMs(endMs !== undefined ? Math.min(durationMs, Math.round(endMs)) : null);
    const audio = audioRef.current;
    if (!audio) return;
    try {
      audio.currentTime = clamped / 1000;
    } catch {
      // 音频尚未加载元数据时设置失败，loadedmetadata 后会自动定位。
    }
    setPlaying(true);
  }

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
      onOffsetChange={(ms) => dispatch({ type: 'SET_OFFSET', ms })}
      onToggleCompare={toggleCompare}
    />
  );

  const lyricProps = {
    timeline: state.timeline,
    durationMs,
    currentMs,
    onOpenSegment: (lineId: string) => setEditingLineId(lineId),
    onLinePlay: (_lineId: string, startMs: number) => seekTo(startMs),
    pxPerMs: 0.08 * zoom,
  };

  let viewContent: ReactNode;
  if (viewState === 'simple') {
    viewContent = (
      <div className="view-simple">
        <LyricTrack {...lyricProps} />
      </div>
    );
  } else if (viewState === 'waveform') {
    // v0.4 §6.8：波形、歌词、播放头共用一条百分比时间轴；zoom 作用于容器宽度。
    viewContent = (
      <div className="view-waveform">
        <div className="wave-scroll">
          <div className="wave-grid">
            <div className="wave-labels">
              <span>伴奏</span>
              <span>人声</span>
              <span>歌词</span>
            </div>
            <div className="wave-timeline" style={{ width: `${zoom * 100}%` }}>
              <Waveform
                peaks={instrumentalPeaks}
                durationMs={durationMs}
                onSeek={(ms) => seekTo(ms)}
                className="wave-instrumental"
              />
              <Waveform
                peaks={vocalPeaks}
                durationMs={durationMs}
                onSeek={(ms) => seekTo(ms)}
                className="wave-vocal"
              />
              <WaveformLyricTrack
                timeline={state.timeline}
                durationMs={durationMs}
                onOpenSegment={(lineId) => setEditingLineId(lineId)}
                onWordBoundary={
                  modeState === 'edit'
                    ? (lineId, index, edge, ms) =>
                        dispatch({ type: 'SET_WORD_BOUNDARY', lineId, wordIndex: index, edge, ms })
                    : undefined
                }
              />
              <div
                className="playhead"
                data-testid="playhead"
                style={{ left: `${durationMs > 0 ? (currentMs / durationMs) * 100 : 0}%` }}
              />
            </div>
          </div>
        </div>
      </div>
    );
  } else {
    viewContent = (
      <div className="view-advanced">
        <LyricTrack
          {...lyricProps}
          showWordTimes
          onEditWord={
            modeState === 'edit'
              ? (lineId, index, text) =>
                  dispatch({ type: 'EDIT_WORD_TEXT', lineId, wordIndex: index, text })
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

  const songLabel = [title, artist].filter(Boolean).join(' · ');
  const progressPercent = durationMs > 0 ? (currentMs / durationMs) * 100 : 0;

  return (
    <section className="review-editor" aria-label="歌词审核">
      {toolbar}
      <audio
        ref={audioRef}
        src={activeSrc}
        preload="auto"
        data-testid="review-audio"
        onEnded={() => {
          setPlaying(false);
          setCurrentMs(durationMs);
          setAuditionEndMs(null);
        }}
      />
      <div className="review-subbar" data-testid="review-subbar">
        <div className="review-subbar-left">
          <span className="section-title">同步歌词</span>
          {songLabel && <span className="tag">{songLabel}</span>}
          <span className="legend">
            <span className="word" aria-hidden="true" style={{ height: 18, padding: '1px 6px', fontSize: 11 }}>
              待校对
            </span>
            橙棕
          </span>
          <span className="legend">
            <span
              className="word word-reviewed"
              aria-hidden="true"
              style={{ height: 18, padding: '1px 6px', fontSize: 11 }}
            >
              已校对
            </span>
            绿
          </span>
          <p className="reviewed-progress mono" data-testid="reviewed-progress">
            已校对 {progress.done} / 总 {progress.total}
          </p>
        </div>
        <div className="review-subbar-right">
          <button
            type="button"
            className="btn btn-sm btn-pink"
            aria-label={playing ? '暂停' : '播放'}
            onClick={() => setPlaying((value) => !value)}
          >
            <span aria-hidden="true">{playing ? '⏸' : '▶'}</span> {playing ? '暂停' : '播放'}
          </button>
          {originalSrc && (instrumentalSrc || vocalSrc) && (
            <label className="track-select">
              <select
                aria-label="播放音轨"
                value={audioTrack}
                onChange={(e) => setAudioTrack(e.target.value as 'original' | 'instrumental' | 'vocal')}
              >
                <option value="original">原曲</option>
                {instrumentalSrc && <option value="instrumental">伴奏</option>}
                {vocalSrc && <option value="vocal">人声</option>}
              </select>
              <span aria-hidden="true">▾</span>
            </label>
          )}
          <p className="time-display" data-testid="time-display">
            {clock(currentMs)} / {clock(durationMs)}
          </p>
          <div className="pill zoom-controls">
            <button type="button" aria-label="缩小" onClick={() => setZoom((z) => Math.max(0.25, z / 1.5))}>
              −
            </button>
            <span className="mono">{Math.round(zoom * 100)}%</span>
            <button type="button" aria-label="放大" onClick={() => setZoom((z) => Math.min(8, z * 1.5))}>
              +
            </button>
          </div>
        </div>
      </div>
      <div className="review-content">
        {viewContent}
        <div className="review-hints kicker">
          <span>
            {viewState === 'simple'
              ? '简单档：只读词块序列 · 点 ▷ 从行首播放 · 点行内文字/词块打开片段编辑弹窗'
              : '点 ▷ 从行首播放 · 点行内文字/词块打开片段编辑弹窗'}
          </span>
          <span>空格播放/暂停 · offset 范围 [−durationMs, +durationMs]</span>
        </div>
      </div>
      <div className="review-actions" data-testid="review-actions">
        <div className="review-actions-left">
          {onBack && (
            <button type="button" className="review-back" onClick={onBack}>
              <span aria-hidden="true">←</span> 返回详情
            </button>
          )}
          <span className="mono dim" data-testid="review-progress">
            播放头 {clockPrecise(currentMs)}
          </span>
          <button
            type="button"
            className="review-progress-track"
            aria-label="播放进度"
            onClick={(e) => {
              const rect = e.currentTarget.getBoundingClientRect();
              const width = rect.width || 220;
              const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / width));
              seekTo(ratio * durationMs);
            }}
          >
            <span
              className="review-progress-fill"
              data-testid="review-progress-fill"
              style={{ width: `${progressPercent}%` }}
            />
          </button>
          <span className="kicker">Ctrl+Z / Ctrl+Shift+Z · 栈上限 50</span>
        </div>
        <div className="review-actions-right">
          {onImportReference && (
            <button type="button" className="btn review-save" onClick={onImportReference}>
              参考歌词对齐
            </button>
          )}
          <button type="button" className="btn review-save" onClick={save}>
            保存时间轴
          </button>
          {packagePath && (
            <span className="review-package-done" role="status" title={packagePath}>
              ✓ 已打包 · {packagePath.split(/[\\/]/).pop()}
            </span>
          )}
          {onPackage && (
            <button
              type="button"
              className="btn review-package"
              onClick={() => void onPackage(state.timeline)}
            >
              打包 .kpkg
            </button>
          )}
        </div>
      </div>
      {lineForDialog && (
        <SegmentEditor
          line={lineForDialog}
          index={state.timeline.lines.findIndex((l) => l.id === lineForDialog.id) + 1}
          currentMs={currentMs}
          voicePeaks={vocalPeaks}
          durationMs={durationMs}
          onCommit={commit}
          onClose={() => setEditingLineId(null)}
          onAudition={seekTo}
        />
      )}
    </section>
  );
}
