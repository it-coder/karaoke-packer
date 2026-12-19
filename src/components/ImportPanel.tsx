import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { createProject, decodeAndSplit } from '../api';
import type { ProjectDto, SplitResultDto, Stage } from '../types';
import { PipelineBar } from './PipelineBar';

export function ImportPanel({
  onSplit,
}: {
  onSplit?: (projectId: string) => void;
} = {}) {
  const [project, setProject] = useState<ProjectDto | null>(null);
  const [stage, setStage] = useState<Stage>('draft');
  const [split, setSplit] = useState<SplitResultDto | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function onImport() {
    setError(null);
    setBusy(true);
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Audio', extensions: ['mp3', 'wav', 'flac', 'ogg', 'm4a', 'aac'] }],
      });
      if (!selected || typeof selected !== 'string') return;
      const created = await createProject(selected);
      setProject(created);
      setStage(created.stage);
      const result = await decodeAndSplit(created.id);
      setSplit(result);
      setStage('separating');
      onSplit?.(created.id);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section className="import-panel">
      <h2>导入歌曲</h2>
      <button onClick={onImport} disabled={busy}>
        {busy ? '处理中…' : '选择音频文件'}
      </button>
      {error && <p className="error">{error}</p>}
      {project && (
        <p className="source">
          已导入：{project.source}（{project.id}）
        </p>
      )}
      {split && (
        <p className="split-result">
          分离完成：时长 {Math.round(split.durationMs / 1000)}s
        </p>
      )}
      <PipelineBar stage={stage} />
    </section>
  );
}
