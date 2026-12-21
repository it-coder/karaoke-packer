import { useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { createProject, decodeAndSplit } from '../api';
import type { ProjectDto, SplitResultDto, Stage } from '../types';

export interface ImportPanelProps {
  /** 分离完成后回调，带上分轨结果（审核页播放要用 stems 路径）。 */
  onSplit?: (projectId: string, split: SplitResultDto) => void;
  /** 阶段变化上报给 App，由 App 统一驱动 PipelineBar 与进度文案。 */
  onStageChange?: (stage: Stage) => void;
  /** 命令错误上报给 App，统一展示在顶部 banner。 */
  onError?: (error: unknown) => void;
}

export function ImportPanel({
  onSplit,
  onStageChange,
  onError,
}: ImportPanelProps = {}) {
  const [project, setProject] = useState<ProjectDto | null>(null);
  const [split, setSplit] = useState<SplitResultDto | null>(null);
  const [busy, setBusy] = useState(false);

  async function onImport() {
    setBusy(true);
    try {
      const selected = await open({
        multiple: false,
        filters: [{ name: 'Audio', extensions: ['mp3', 'wav', 'flac', 'ogg', 'm4a', 'aac'] }],
      });
      if (!selected || typeof selected !== 'string') return;
      const created = await createProject(selected);
      setProject(created);
      onStageChange?.(created.stage);
      const result = await decodeAndSplit(created.id);
      setSplit(result);
      onStageChange?.('separating');
      onSplit?.(created.id, result);
    } catch (e) {
      onError?.(e);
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
    </section>
  );
}
