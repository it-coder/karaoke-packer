import { ImportPanel } from './components/ImportPanel';

export default function App() {
  return (
    <main>
      <h1>Karaoke Packer</h1>
      <p>上传歌曲 → 人声分离 → 歌词时间轴 → 审核 → 打包</p>
      <ImportPanel />
    </main>
  );
}
