import { useEffect, useState } from 'react';
import {
  decodeAndSplit,
  deleteProject,
  getPeaks,
  getProject,
  getTimeline,
  importReferenceLyrics,
  packageProject,
  transcribeProject,
  updateProjectConfig,
} from '../api';
import { audioFileSrc } from '../audio';
import { STAGE_PROGRESS, STAGE_TEXT, WHISPER_MODELS } from '../types';
import type { ProjectDto, Stage, Timeline } from '../types';
import { PipelineBar } from './PipelineBar';
import { ReviewEditor } from './ReviewEditor';

export interface TaskDetailProps {
  projectId: string;
  onBack: () => void;
  onError: (error: unknown) => void;
}

function shortName(path: string | null | undefined): string {
  if (!path) return '—';
  const parts = path.split(/[\\/]/);
  return parts.slice(-3).join('/');
}

export function TaskDetail({ projectId, onBack, onError }: TaskDetailProps) {
  const [project, setProject] = useState<ProjectDto | null>(null);
  const [stage, setStage] = useState<Stage>('draft');
  const [title, setTitle] = useState('');
  const [artist, setArtist] = useState('');
  const [model, setModel] = useState('medium');
  const [busy, setBusy] = useState(false);
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [vocalPeaks, setVocalPeaks] = useState<number[]>([]);
  const [instrumentalPeaks, setInstrumentalPeaks] = useState<number[]>([]);
  const [originalSrc, setOriginalSrc] = useState<string | undefined>(undefined);
  const [vocalSrc, setVocalSrc] = useState<string | undefined>(undefined);
  const [instrumentalSrc, setInstrumentalSrc] = useState<string | undefined>(undefined);
  const [reviewOpen, setReviewOpen] = useState(false);
  const [packagePath, setPackagePath] = useState<string | null>(null);
  const [refDialogOpen, setRefDialogOpen] = useState(false);
  const [refText, setRefText] = useState('');
  const [refMessage, setRefMessage] = useState('');

  useEffect(() => {
    let alive = true;
    setProject(null);
    setTimeline(null);
    setReviewOpen(false);
    (async () => {
      try {
        const p = await getProject(projectId);
        if (!alive) return;
        setProject(p);
        setStage(p.stage);
        setTitle(p.title);
        setArtist(p.artist);
        setModel(p.model);
        setPackagePath(p.packagePath);
        // 重启后从落盘元数据恢复原曲与分轨播放路径。
        if (p.originalPath) setOriginalSrc(audioFileSrc(p.originalPath));
        if (p.vocalPath) setVocalSrc(audioFileSrc(p.vocalPath));
        if (p.instrumentalPath) setInstrumentalSrc(audioFileSrc(p.instrumentalPath));
      } catch (e) {
        onError(e);
      }
    })();
    return () => {
      alive = false;
    };
  }, [projectId, onError]);

  async function saveConfig() {
    setBusy(true);
    try {
      const updated = await updateProjectConfig(projectId, title, artist, model);
      setProject(updated);
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function startParsing() {
    setBusy(true);
    try {
      const split = await decodeAndSplit(projectId);
      setStage('separating');
      setVocalSrc(audioFileSrc(split.vocalsPath));
      setInstrumentalSrc(audioFileSrc(split.instrumentalPath));
      setStage('transcribing');
      await transcribeProject(projectId, model);
      setStage('reviewing');
      const fresh = await getProject(projectId);
      if (fresh.originalPath) setOriginalSrc(audioFileSrc(fresh.originalPath));
      if (fresh.vocalPath) setVocalSrc(audioFileSrc(fresh.vocalPath));
      if (fresh.instrumentalPath) setInstrumentalSrc(audioFileSrc(fresh.instrumentalPath));
      const [vocals, instrumental] = await Promise.all([
        getPeaks(projectId, 'vocals'),
        getPeaks(projectId, 'instrumental'),
      ]);
      setVocalPeaks(vocals);
      setInstrumentalPeaks(instrumental);
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function enterReview() {
    setBusy(true);
    try {
      const [fresh, tl, vocals, instrumental] = await Promise.all([
        getProject(projectId),
        getTimeline(projectId),
        vocalPeaks.length ? Promise.resolve(vocalPeaks) : getPeaks(projectId, 'vocals'),
        instrumentalPeaks.length
          ? Promise.resolve(instrumentalPeaks)
          : getPeaks(projectId, 'instrumental'),
      ]);
      if (fresh.originalPath) setOriginalSrc(audioFileSrc(fresh.originalPath));
      if (fresh.vocalPath) setVocalSrc(audioFileSrc(fresh.vocalPath));
      if (fresh.instrumentalPath) setInstrumentalSrc(audioFileSrc(fresh.instrumentalPath));
      setTimeline(tl);
      setVocalPeaks(vocals);
      setInstrumentalPeaks(instrumental);
      setReviewOpen(true);
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function handlePackage(current: Timeline) {
    setBusy(true);
    setPackagePath(null);
    try {
      const path = await packageProject(projectId, current, title || '未命名', artist || '未知歌手');
      setPackagePath(path);
      setStage('packaged');
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function handleDelete() {
    if (!window.confirm('确定删除该任务？音频与时间轴将一并移除，不可恢复。')) return;
    setBusy(true);
    try {
      await deleteProject(projectId);
      onBack();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function handleImportReference() {
    setBusy(true);
    setRefMessage('');
    try {
      const applied = await importReferenceLyrics(projectId, refText);
      if (applied) {
        setTimeline(await getTimeline(projectId));
        setRefDialogOpen(false);
        setRefText('');
      } else {
        setRefMessage('参考歌词与音频匹配度不足，未覆盖现有时间轴。');
      }
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  const editable = stage === 'draft';
  const resumable = stage === 'separating' || stage === 'transcribing';
  const progress = STAGE_PROGRESS[stage];
  const shortId = projectId.slice(0, 8);

  // 审核页按 Ardot 设计稿 03 占据整屏，隐藏任务详情头部与流水线。
  if (reviewOpen && timeline) {
    return (
      <>
        <ReviewEditor
          timeline={timeline}
          projectId={projectId}
          vocalPeaks={vocalPeaks}
          instrumentalPeaks={instrumentalPeaks}
          originalSrc={originalSrc}
          vocalSrc={vocalSrc}
          instrumentalSrc={instrumentalSrc}
          title={title}
          artist={artist}
          onBack={() => setReviewOpen(false)}
          onPackage={handlePackage}
          packagePath={packagePath}
          onImportReference={() => {
            setRefMessage('');
            setRefDialogOpen(true);
          }}
        />
        {refDialogOpen && (
          <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="导入参考歌词">
            <div className="modal reference-dialog">
              <div className="seg-header">
                <h2>参考歌词对齐</h2>
                <button type="button" className="btn-sm" onClick={() => setRefDialogOpen(false)}>
                  关闭
                </button>
              </div>
              <div className="reference-dialog-body">
                <p className="muted">
                  粘贴歌词原文（每行一句），系统按参考文本纠正错字并保留原时间轴；匹配度不足时不会覆盖。
                </p>
                <textarea
                  aria-label="参考歌词"
                  value={refText}
                  onChange={(e) => setRefText(e.target.value)}
                  placeholder="从靠近走到结局 告别的话不想听&#10;心之所想最终会成为过去"
                  rows={12}
                />
                {refMessage && <p className="reference-dialog-msg" role="alert">{refMessage}</p>}
                <div className="reference-dialog-actions">
                  <button type="button" className="btn-sm" onClick={() => setRefDialogOpen(false)}>
                    取消
                  </button>
                  <button
                    type="button"
                    className="btn-sm btn-pink"
                    disabled={busy || !refText.trim()}
                    onClick={() => void handleImportReference()}
                  >
                    导入并对齐
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
      </>
    );
  }

  return (
    <section className="task-detail" data-project-id={projectId}>
      <header className="detail-header">
        <button type="button" className="btn-sm" onClick={onBack}>
          <span aria-hidden="true">←</span> 返回列表
        </button>
        <h2>{title || project?.source || '任务'}</h2>
        <span className="muted" style={{ fontSize: 13 }}>{artist || '未知歌手'}</span>
        <span className="tag mono detail-id">id: {shortId}</span>
        <button type="button" className="btn-danger btn-sm" onClick={handleDelete} disabled={busy}>
          删除任务
        </button>
      </header>

      <div className="panel pipeline-panel">
        <div className="pipeline-panel-head">
          <span className="section-title">处理流水线</span>
          <span className="tag tag-pink">
            当前阶段 {stage} · 离散进度 {progress}%
          </span>
        </div>
        <PipelineBar stage={stage} />
        <div className="progress-row">
          <span className="stage-text" data-testid="stage-text">{STAGE_TEXT[stage]}</span>
          <div
            className="progress-bar"
            role="progressbar"
            aria-valuenow={progress}
            aria-valuemin={0}
            aria-valuemax={100}
            data-testid="task-progress"
          >
            <div className="progress-fill" style={{ width: `${progress}%` }} />
          </div>
          <span className="progress-pct mono">{progress}%</span>
        </div>
        <div className="progress-foot kicker mono">
          <span>draft 0% → separating 30% → transcribing 70% → reviewing 100% → packaged 100%</span>
          <span>阶段式离散映射，非实时回调</span>
        </div>
      </div>

      <div className="detail-body">
          <div className="detail-main">
            <div className="panel detail-config">
              <div className="panel-head">
                <span className="section-title">任务配置</span>
                <span className="tag">分离后锁定</span>
              </div>
              <div className="config-fields">
                <label className="grow">
                  <span>标题</span>
                  <input
                    aria-label="标题"
                    value={title}
                    disabled={!editable}
                    onChange={(e) => setTitle(e.target.value)}
                  />
                </label>
                <label className="w180">
                  <span>歌手</span>
                  <input
                    aria-label="歌手"
                    value={artist}
                    disabled={!editable}
                    onChange={(e) => setArtist(e.target.value)}
                  />
                </label>
                <label className="w160">
                  <span>识别模型</span>
                  <select
                    aria-label="识别模型"
                    value={model}
                    disabled={!editable}
                    onChange={(e) => setModel(e.target.value)}
                  >
                    {WHISPER_MODELS.map((m) => (
                      <option key={m} value={m}>
                        {m}
                      </option>
                    ))}
                  </select>
                </label>
                {editable && (
                  <button type="button" className="btn-pink" onClick={saveConfig} disabled={busy}>
                    保存配置
                  </button>
                )}
              </div>
              <div className="kicker" style={{ marginTop: 10 }}>
                仅 draft 阶段可修改；进入分离后模型与配置锁定以保持阶段一致。
              </div>
            </div>

            <div className="panel detail-artifacts">
              <div className="panel-head">
                <span className="section-title">任务产物</span>
                <span className={`tag ${stage === 'draft' ? '' : 'tag-green'}`}>
                  {stage === 'draft' ? '等待解析' : 'stems + timeline 就绪'}
                </span>
              </div>
              <div className="artifact-list mono">
                <div className="panel-raise artifact-row">
                  <span className="tag">input</span>
                  <span className="artifact-path">{shortName(project?.source)}</span>
                  <span className="dim">44.1kHz · stereo</span>
                </div>
                <div className="panel-raise artifact-row">
                  <span className="tag tag-blue">vocals</span>
                  <span className="artifact-path">
                    {shortName(project?.vocalPath) || `projects/${shortId}/stems/vocals.wav`}
                  </span>
                  <span className="dim">人声 · peaks 100点/秒</span>
                </div>
                <div className="panel-raise artifact-row">
                  <span className="tag tag-orange">instrumental</span>
                  <span className="artifact-path">
                    {shortName(project?.instrumentalPath) || `projects/${shortId}/stems/instrumental.wav`}
                  </span>
                  <span className="dim">伴奏 · two-stems</span>
                </div>
                <div className="panel-raise artifact-row">
                  <span className="tag tag-green">timeline</span>
                  <span className="artifact-path">projects/{shortId}/work/timeline.json</span>
                  <span className="dim">{model}</span>
                </div>
              </div>
              <div className="artifact-foot mono muted">
                <span>
                  导出目录：<span className="dim">空 → 沿用项目 work/</span>
                </span>
                <span>
                  时长 <span style={{ color: 'var(--text)' }}>{project?.durationMs ?? '—'} ms</span>
                </span>
              </div>
              {packagePath && (
                <p className="package-path" style={{ marginTop: 12 }}>
                  已打包：<code>{packagePath}</code>
                </p>
              )}
            </div>
          </div>

          <aside className="panel flow-panel">
            <div>
              <div className="section-title" style={{ fontSize: 15, marginBottom: 4 }}>
                流程操作
              </div>
              <div className="kicker" style={{ marginBottom: 12 }}>
                按阶段显式触发，不自动跳转
              </div>
            </div>
            <div className="flow-cards">
              <div className="panel-raise flow-card">
                <div className="flow-card-head">
                  <span>① 开始解析</span>
                  <span className="tag">
                    {editable ? '当前步骤' : resumable ? '可断点续跑' : 'draft 已完成'}
                  </span>
                </div>
                {(editable || resumable) && (
                  <button
                    type="button"
                    className="btn-pink"
                    onClick={startParsing}
                    disabled={busy}
                  >
                    {editable ? '开始解析' : '继续解析'}
                  </button>
                )}
                <span className="kicker">
                  decode → demucs 分离 → Whisper 转录 → peaks（已完成步骤自动跳过）
                </span>
              </div>

              <div className={`panel-raise flow-card${stage === 'reviewing' ? ' primary' : ''}`}>
                <div className="flow-card-head">
                  <span>② 进入审核</span>
                  <span className={`tag ${stage === 'reviewing' ? 'tag-pink' : ''}`}>
                    {stage === 'reviewing' ? '当前主操作' : '解析完成后可用'}
                  </span>
                </div>
                {stage === 'reviewing' && (
                  <button
                    type="button"
                    className="btn-pink"
                    onClick={enterReview}
                    disabled={busy}
                  >
                    进入审核 <span aria-hidden="true">→</span>
                  </button>
                )}
                <span className="kicker">拉取 timeline.json + peaks，打开同步歌词审核页</span>
              </div>

              <div className="panel-raise flow-card">
                <div className="flow-card-head">
                  <span>③ 打包</span>
                  <span className={`tag ${stage === 'packaged' ? 'tag-green' : ''}`}>
                    {stage === 'packaged' ? '已完成' : '审核后可用'}
                  </span>
                </div>
                {(stage === 'reviewing' || stage === 'packaged') && (
                  <button type="button" disabled>
                    打包 .kpkg
                  </button>
                )}
                <span className="kicker">强制校验单调性 / 边界 / 完整性后输出 ZIP</span>
              </div>
            </div>

            <div className="panel stage-note">
              <div className="section-title">阶段说明</div>
              <p>
                进度按 <span className="mono" style={{ color: 'var(--text)' }}>Stage</span>{' '}
                五态离散映射，非实时回调。解析完成后由用户显式点击「进入审核」，审核页内保存时间轴并打包。
              </p>
            </div>
          </aside>
        </div>
    </section>
  );
}
