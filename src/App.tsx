import { useState } from 'react';
import { ImportPanel } from './components/ImportPanel';
import { PipelineBar } from './components/PipelineBar';
import { ReviewEditor } from './components/ReviewEditor';
import { getPeaks, packageProject, transcribeProject } from './api';
import { audioFileSrc } from './audio';
import type { SplitResultDto, Stage, Timeline } from './types';

// v0.4：Whisper 模型 UI 可配置，默认仍 medium。
const DEFAULT_MODEL = 'medium';
export const WHISPER_MODELS = ['tiny', 'base', 'small', 'medium', 'large-v3'] as const;

const STAGE_TEXT: Record<Stage, string> = {
  draft: '准备导入…',
  separating: '正在分离人声与伴奏…（首次需下载分离模型）',
  transcribing: '正在转录歌词…（首次需下载 Whisper 模型）',
  reviewing: '请在下方校对歌词，完成后点击打包',
  packaged: '打包完成',
};

/** 后端命令以字符串拒绝；这里统一收敛成可直接展示给人类的文案。 */
function humanError(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;
  return '操作失败，请稍后重试';
}

export default function App() {
  const [projectId, setProjectId] = useState<string | null>(null);
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [vocalPeaks, setVocalPeaks] = useState<number[]>([]);
  const [instrumentalPeaks, setInstrumentalPeaks] = useState<number[]>([]);
  const [vocalSrc, setVocalSrc] = useState<string | undefined>(undefined);
  const [instrumentalSrc, setInstrumentalSrc] = useState<string | undefined>(undefined);
  const [stage, setStage] = useState<Stage>('draft');
  const [busy, setBusy] = useState(false);
  const [packagePath, setPackagePath] = useState<string | null>(null);
  const [title, setTitle] = useState('');
  const [artist, setArtist] = useState('');
  const [model, setModel] = useState<string>(DEFAULT_MODEL);
  const [error, setError] = useState<string | null>(null);

  function handleStageChange(next: Stage) {
    setStage(next);
    if (next === 'separating') setBusy(true);
  }

  /** v0.4：新建项目——重置全部会话状态，回到 draft，允许连续处理下一首。 */
  function handleNewProject() {
    setProjectId(null);
    setTimeline(null);
    setVocalPeaks([]);
    setInstrumentalPeaks([]);
    setVocalSrc(undefined);
    setInstrumentalSrc(undefined);
    setStage('draft');
    setBusy(false);
    setPackagePath(null);
    setTitle('');
    setArtist('');
    setError(null);
  }

  function handleError(error: unknown) {
    setError(humanError(error));
    setBusy(false);
  }

  async function handleSplit(id: string, split: SplitResultDto) {
    setError(null);
    setTimeline(null);
    setPackagePath(null);
    setProjectId(id);
    setVocalSrc(audioFileSrc(split.vocalsPath));
    setInstrumentalSrc(audioFileSrc(split.instrumentalPath));
    setStage('transcribing');
    setBusy(true);
    try {
      const result = await transcribeProject(id, model);
      setTimeline(result);
      setStage('reviewing');
      const [vocals, instrumental] = await Promise.all([
        getPeaks(id, 'vocals'),
        getPeaks(id, 'instrumental'),
      ]);
      setVocalPeaks(vocals);
      setInstrumentalPeaks(instrumental);
    } catch (e) {
      handleError(e);
    } finally {
      setBusy(false);
    }
  }

  async function handlePackage(current: Timeline) {
    if (!projectId) return;
    setError(null);
    setBusy(true);
    try {
      const path = await packageProject(
        projectId,
        current,
        title || '未命名',
        artist || '未知歌手',
      );
      setPackagePath(path);
      setStage('packaged');
    } catch (e) {
      handleError(e);
    } finally {
      setBusy(false);
    }
  }

  return (
    <main>
      <h1>Karaoke Packer</h1>
      <p>上传歌曲 → 人声分离 → 歌词时间轴 → 审核 → 打包</p>
      {error && (
        <div role="alert" className="error-banner">
          {error}
        </div>
      )}
      <PipelineBar stage={stage} />
      <div className="session-actions">
        <button type="button" className="new-project" onClick={handleNewProject} disabled={busy}>
          新建项目
        </button>
      </div>
      {busy && (
        <p className="progress" data-testid="progress">
          {STAGE_TEXT[stage]}
        </p>
      )}
      <ImportPanel
        onSplit={handleSplit}
        onStageChange={handleStageChange}
        onError={handleError}
      />
      <div className="package-meta">
        <label>
          标题
          <input aria-label="标题" value={title} onChange={(e) => setTitle(e.target.value)} />
        </label>
        <label>
          歌手
          <input aria-label="歌手" value={artist} onChange={(e) => setArtist(e.target.value)} />
        </label>
        <label>
          识别模型
          <select aria-label="识别模型" value={model} onChange={(e) => setModel(e.target.value)}>
            {WHISPER_MODELS.map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
        </label>
      </div>
      {timeline && (
        <ReviewEditor
          timeline={timeline}
          projectId={projectId ?? undefined}
          vocalPeaks={vocalPeaks}
          instrumentalPeaks={instrumentalPeaks}
          vocalSrc={vocalSrc}
          instrumentalSrc={instrumentalSrc}
          onPackage={handlePackage}
        />
      )}
      {packagePath && (
        <p className="package-path">
          已打包：<code>{packagePath}</code>
        </p>
      )}
    </main>
  );
}
