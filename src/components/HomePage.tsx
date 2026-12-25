import { useEffect, useState } from 'react';
import type { DragEvent } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { createProjectConfigured, getSettings, listProjects } from '../api';
import { STAGE_TEXT, WHISPER_MODELS } from '../types';
import type { ProjectSummaryDto, Stage } from '../types';
import { SettingsDialog } from './SettingsDialog';

export interface HomePageProps {
  onOpen: (projectId: string) => void;
  onError: (error: unknown) => void;
  /** 顶部提示条（如复用已有任务时提示）。 */
  onNotice?: (message: string) => void;
}

type Filter = 'all' | 'todo' | 'processing' | 'review' | 'packaged';

const FILTERS: Array<{ value: Filter; label: string; stages: Stage[] }> = [
  { value: 'all', label: '全部', stages: ['draft', 'separating', 'transcribing', 'reviewing', 'packaged'] },
  { value: 'todo', label: '待开始', stages: ['draft'] },
  { value: 'processing', label: '进行中', stages: ['separating', 'transcribing'] },
  { value: 'review', label: '可审核', stages: ['reviewing'] },
  { value: 'packaged', label: '已打包', stages: ['packaged'] },
];

const STAGE_TAG: Record<Stage, string> = {
  draft: 'tag',
  separating: 'tag tag-orange',
  transcribing: 'tag tag-orange',
  reviewing: 'tag tag-green',
  packaged: 'tag tag-pink',
};

function basename(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function formatTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function HomePage({ onOpen, onError, onNotice }: HomePageProps) {
  const [projects, setProjects] = useState<ProjectSummaryDto[]>([]);
  const [filter, setFilter] = useState<Filter>('all');
  const [showNew, setShowNew] = useState(false);
  const [source, setSource] = useState<string | null>(null);
  const [title, setTitle] = useState('');
  const [artist, setArtist] = useState('');
  const [model, setModel] = useState<string>('medium');
  const [busy, setBusy] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);

  async function refresh() {
    try {
      setProjects(await listProjects());
    } catch (e) {
      onError(e);
    }
  }

  useEffect(() => {
    void refresh();
    getSettings()
      .then((s) => setModel(s.defaultModel))
      .catch(onError);
  }, []);

  async function chooseFile() {
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Audio', extensions: ['mp3', 'wav', 'flac', 'ogg', 'm4a', 'aac'] }],
      });
      if (selected && typeof selected === 'string') setSource(selected);
    } catch (e) {
      onError(e);
    }
  }

  function handleDrop(event: DragEvent<HTMLDivElement>) {
    event.preventDefault();
    setDragOver(false);
    const file = event.dataTransfer.files?.[0];
    if (!file) return;
    const withPath = file as File & { path?: string };
    setSource(withPath.path || file.name);
  }

  async function createTask() {
    if (!source) return;
    setBusy(true);
    try {
      const created = await createProjectConfigured(source, title, artist, model);
      setShowNew(false);
      setSource(null);
      setTitle('');
      setArtist('');
      if (created.reused) {
        // 同名同歌手且同音源：复用已有任务及其已完成流程，直接进入详情。
        const label = `${created.title || '未命名'} - ${created.artist || '未知歌手'}`;
        const processing = created.stage === 'separating' || created.stage === 'transcribing';
        onNotice?.(
          processing
            ? `已复用同名同歌手任务「${label}」，该任务正在解析中`
            : `已复用同名同歌手任务「${label}」（当前阶段：${STAGE_TEXT[created.stage]}）`,
        );
        onOpen(created.id);
        return;
      }
      await refresh();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  const activeFilter = FILTERS.find((f) => f.value === filter) ?? FILTERS[0];
  const visible = projects.filter((p) => activeFilter.stages.includes(p.stage));

  return (
    <section className="home-page">
      <header className="home-header">
        <h2>任务列表</h2>
        <span className="tag">{projects.length} 个任务</span>
        <div className="home-actions">
          <button type="button" onClick={() => setSettingsOpen(true)}>
            <span aria-hidden="true">⚙</span> 设置
          </button>
          <button
            type="button"
            className="btn-pink"
            onClick={() => setShowNew((v) => !v)}
          >
            <span aria-hidden="true">＋</span> 新增解析任务
          </button>
        </div>
      </header>

      {showNew && (
        <div className="panel new-task-form">
          <div className="new-task-head">
            <div className="new-task-head-left">
              <span className="section-title">新增解析任务</span>
              <span className="tag tag-pink">展开态</span>
            </div>
            <span className="kicker">创建后仅落盘为 draft，需手动点「开始解析」</span>
          </div>
          <div className="new-task-body">
            <div
              className={`dropzone${dragOver ? ' over' : ''}`}
              data-testid="audio-dropzone"
              onDragOver={(e) => {
                e.preventDefault();
                setDragOver(true);
              }}
              onDragLeave={() => setDragOver(false)}
              onDrop={handleDrop}
            >
              <div className="dropzone-row">
                <span>
                  音频文件 <span className="dim">（选择 / 拖拽）</span>
                </span>
                <button type="button" className="btn-sm" onClick={chooseFile} disabled={busy}>
                  选择音频文件
                </button>
              </div>
              {source ? (
                <div className="dropzone-path">{source}</div>
              ) : (
                <div className="kicker">拖入音频文件，或点击右侧按钮选择</div>
              )}
              <div className="kicker">支持 mp3 / m4a / flac / ogg / wav / aac · Symphonia 预解码</div>
            </div>
            <div className="new-task-fields">
              <label>
                <span className="kicker">标题</span>
                <input aria-label="标题" value={title} onChange={(e) => setTitle(e.target.value)} />
              </label>
              <label className="narrow">
                <span className="kicker">歌手</span>
                <input aria-label="歌手" value={artist} onChange={(e) => setArtist(e.target.value)} />
              </label>
              <label className="narrow">
                <span className="kicker">识别模型</span>
                <select aria-label="识别模型" value={model} onChange={(e) => setModel(e.target.value)}>
                  {WHISPER_MODELS.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
              </label>
              <div className="new-task-actions">
                <button type="button" className="btn-pink" onClick={createTask} disabled={busy || !source}>
                  创建任务
                </button>
                <button type="button" onClick={() => setShowNew(false)} disabled={busy}>
                  取消
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      <div className="filter-bar">
        <span className="section-title">全部任务</span>
        {FILTERS.map((f) => (
          <button
            key={f.value}
            type="button"
            className="pill"
            aria-pressed={filter === f.value}
            onClick={() => setFilter(f.value)}
          >
            {f.label}{' '}
            <span aria-hidden="true">
              {f.stages.reduce((n, s) => n + projects.filter((p) => p.stage === s).length, 0)}
            </span>
          </button>
        ))}
        <span className="kicker">按创建时间倒序 · 点击任一任务进入详情</span>
      </div>

      <ul className="task-list">
        {visible.map((p, index) => (
          <li key={p.id} className="task-item">
            <button type="button" className="task-open" onClick={() => onOpen(p.id)}>
              <span className="task-index mono dim">{String(index + 1).padStart(2, '0')}</span>
              <span className="task-identity">
                <span className="task-title">{p.title || p.source}</span>
                <span className="task-artist">{p.artist || '未知歌手'}</span>
              </span>
              <span className="task-source mono muted">
                {basename(p.source)} · {p.id.slice(0, 8)}
              </span>
              <span className={`task-stage ${STAGE_TAG[p.stage]}`} data-testid={`task-stage-${p.id}`}>
                {STAGE_TEXT[p.stage]}
              </span>
              <span className="task-time mono dim">{formatTime(p.createdAt)}</span>
              <span className="task-chevron" aria-hidden="true">›</span>
            </button>
          </li>
        ))}
      </ul>
      {visible.length === 0 && <p className="empty-hint">暂无符合条件的任务。</p>}
      {settingsOpen && (
        <SettingsDialog
          onClose={() => {
            setSettingsOpen(false);
            void getSettings().then((s) => setModel(s.defaultModel));
          }}
          onError={onError}
        />
      )}
    </section>
  );
}
