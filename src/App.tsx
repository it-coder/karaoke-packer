import { useCallback, useEffect, useState } from 'react';
import { getSettings } from './api';
import { HomePage } from './components/HomePage';
import { TaskDetail } from './components/TaskDetail';
import type { SettingsDto } from './types';

type Page = { kind: 'home' } | { kind: 'detail'; projectId: string };

/** 后端命令以字符串拒绝；这里统一收敛成可直接展示给人类的文案。 */
function humanError(error: unknown): string {
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;
  return '操作失败，请稍后重试';
}

export default function App() {
  const [page, setPage] = useState<Page>({ kind: 'home' });
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [settings, setSettings] = useState<SettingsDto | null>(null);

  const handleError = useCallback((e: unknown) => {
    setError(humanError(e));
  }, []);

  useEffect(() => {
    getSettings().then(setSettings).catch(() => {});
  }, [page.kind]);

  return (
    <div className="app-shell">
      <main className="app-main">
        {error && (
          <div
            role="alert"
            className="error-banner"
            onClick={() => setError(null)}
            title="点击关闭提示"
          >
            {error}
          </div>
        )}
        {notice && (
          <div
            role="status"
            className="notice-banner"
            onClick={() => setNotice(null)}
            title="点击关闭提示"
          >
            {notice}
          </div>
        )}
        {page.kind === 'home' ? (
          <HomePage
            onOpen={(projectId) => setPage({ kind: 'detail', projectId })}
            onError={handleError}
            onNotice={setNotice}
          />
        ) : (
          <TaskDetail
            projectId={page.projectId}
            onBack={() => {
              setNotice(null);
              setPage({ kind: 'home' });
            }}
            onError={handleError}
          />
        )}
      </main>

      <footer className="status-bar" data-testid="app-statusbar">
        <span>
          工作目录 <span className="mono muted">{settings?.workspaceDir || '—'}</span>
        </span>
        <span>
          默认模型 <span className="mono muted">{settings?.defaultModel || 'medium'}</span>
        </span>
        <span>
          导出目录 <span className="muted">{settings?.exportDir || '项目 work/'}</span>
        </span>
        <span>
          ffmpeg <span className="muted">{settings?.ffmpegPath || '系统 PATH'}</span>
        </span>
        <span className="status-note">任务数据磁盘持久化 · project.json / settings.json</span>
      </footer>
    </div>
  );
}
