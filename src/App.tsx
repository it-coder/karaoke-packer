import { useState } from 'react';
import { ImportPanel } from './components/ImportPanel';
import { ReviewEditor } from './components/ReviewEditor';
import { getPeaks, transcribeProject } from './api';
import type { Timeline } from './types';

// 阶段 3 默认模型；后续阶段可改为用户可配置（base / medium 等）。
const DEFAULT_MODEL = 'medium';

export default function App() {
  const [projectId, setProjectId] = useState<string | null>(null);
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [vocalPeaks, setVocalPeaks] = useState<number[]>([]);
  const [instrumentalPeaks, setInstrumentalPeaks] = useState<number[]>([]);
  const [transcribing, setTranscribing] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function handleSplit(id: string) {
    setError(null);
    setTimeline(null);
    setProjectId(id);
    setTranscribing(true);
    try {
      const result = await transcribeProject(id, DEFAULT_MODEL);
      setTimeline(result);
      const [vocals, instrumental] = await Promise.all([
        getPeaks(id, 'vocals'),
        getPeaks(id, 'instrumental'),
      ]);
      setVocalPeaks(vocals);
      setInstrumentalPeaks(instrumental);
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
      {timeline && (
        <ReviewEditor
          timeline={timeline}
          projectId={projectId ?? undefined}
          vocalPeaks={vocalPeaks}
          instrumentalPeaks={instrumentalPeaks}
        />
      )}
    </main>
  );
}
