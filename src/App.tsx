import { useState } from 'react';
import { ImportPanel } from './components/ImportPanel';
import { LyricTrack } from './components/LyricTrack';
import { transcribeProject } from './api';
import type { Timeline } from './types';

// 阶段 3 默认模型；后续阶段可改为用户可配置（base / medium 等）。
const DEFAULT_MODEL = 'medium';

export default function App() {
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [transcribing, setTranscribing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSplit(projectId: string) {
    setError(null);
    setTimeline(null);
    setTranscribing(true);
    try {
      const result = await transcribeProject(projectId, DEFAULT_MODEL);
      setTimeline(result);
    } catch (e) {
      setError(String(e));
    } finally {
      setTranscribing(false);
    }
  }

  return (
    <main>
      <h1>Karaoke Packer</h1>
      <p>上传歌曲 → 人声分离 → 歌词时间轴 → 审核 → 打包</p>
      <ImportPanel onSplit={handleSplit} />
      {transcribing && (
        <p className="transcribing">
          正在转录歌词…（首次需下载 Whisper 模型，请耐心等待）
        </p>
      )}
      {error && <p className="error">{error}</p>}
      {timeline && <LyricTrack timeline={timeline} />}
    </main>
  );
}
