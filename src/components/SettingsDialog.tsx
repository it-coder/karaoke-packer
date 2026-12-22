import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { confirmMigration, getSettings, updateSettings } from '../api';
import { WHISPER_MODELS } from '../types';
import type { SettingsDto } from '../types';

export interface SettingsDialogProps {
  onClose: () => void;
  onError: (error: unknown) => void;
}

const EMPTY: SettingsDto = {
  workspaceDir: '',
  defaultModel: 'medium',
  exportDir: null,
  ffmpegPath: null,
};

export function SettingsDialog({ onClose, onError }: SettingsDialogProps) {
  const [draft, setDraft] = useState<SettingsDto>(EMPTY);
  const [originalWorkspace, setOriginalWorkspace] = useState('');
  const [pendingAffected, setPendingAffected] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    getSettings()
      .then((s) => {
        if (!alive) return;
        setDraft(s);
        setOriginalWorkspace(s.workspaceDir);
      })
      .catch(onError);
    return () => {
      alive = false;
    };
  }, [onError]);

  async function pickDirectory(field: 'workspaceDir' | 'exportDir') {
    try {
      const selected = await open({ directory: true, multiple: false });
      if (selected && typeof selected === 'string') {
        setDraft((d) => ({ ...d, [field]: selected }));
      }
    } catch (e) {
      onError(e);
    }
  }

  async function pickFfmpeg() {
    try {
      const selected = await open({ multiple: false, filters: [{ name: 'ffmpeg', extensions: ['', 'exe'] }] });
      if (selected && typeof selected === 'string') {
        setDraft((d) => ({ ...d, ffmpegPath: selected }));
      }
    } catch (e) {
      onError(e);
    }
  }

  async function save() {
    setBusy(true);
    try {
      const result = await updateSettings(draft);
      if (result.needsMigration) {
        setPendingAffected(result.affected);
        return;
      }
      onClose();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  async function doMigrate() {
    setBusy(true);
    try {
      await confirmMigration(draft);
      onClose();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  const workspaceChanged = draft.workspaceDir !== originalWorkspace && originalWorkspace !== '';

  return (
    <div className="modal-backdrop" role="presentation">
      <div className="modal settings-dialog" role="dialog" aria-label="全局设置">
        <header className="settings-header">
          <div className="settings-header-top">
            <h3>全局设置</h3>
            <button
              type="button"
              className="btn-sm btn-icon"
              aria-label="关闭设置"
              onClick={onClose}
            >
              ✕
            </button>
          </div>
          <div className="kicker" data-testid="settings-config-dir-note">
            settings.json 存应用配置目录，与工作目录解耦 · 缺字段自动回退默认值
          </div>
        </header>

        <div className="settings-body">
          <div className="settings-field">
            <div className="field-head">
              <span className="section-title">工作目录</span>
              {workspaceChanged && <span className="tag tag-orange">已更改 · 需迁移</span>}
            </div>
            <div className="field-row">
              <input
                className="mono"
                aria-label="工作目录"
                readOnly
                value={draft.workspaceDir}
              />
              <button type="button" className="btn-sm" onClick={() => pickDirectory('workspaceDir')} disabled={busy}>
                选择工作目录
              </button>
            </div>
            <div className="kicker">
              项目数据根目录（projects/ 与模型缓存 models/ 的父目录）· 原值{' '}
              <span className="mono">{originalWorkspace || '—'}</span>
            </div>
          </div>

          <div className="settings-field">
            <div className="field-head">
              <span className="section-title">默认识别模型</span>
            </div>
            <div className="field-row">
              <select
                aria-label="默认识别模型"
                value={draft.defaultModel}
                onChange={(e) => setDraft((d) => ({ ...d, defaultModel: e.target.value }))}
              >
                {WHISPER_MODELS.map((m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ))}
              </select>
            </div>
            <div className="kicker">
              仅预填首页新增任务的模型下拉 · tiny / base / small / medium / large-v3
            </div>
          </div>

          <div className="settings-field">
            <div className="field-head">
              <span className="section-title">导出目录</span>
            </div>
            <div className="field-row">
              <input
                className="mono"
                aria-label="导出目录"
                readOnly
                value={draft.exportDir ?? ''}
                placeholder="留空则用项目目录"
              />
              <button type="button" className="btn-sm" onClick={() => pickDirectory('exportDir')} disabled={busy}>
                选择导出目录
              </button>
              <button
                type="button"
                className="btn-sm"
                onClick={() => setDraft((d) => ({ ...d, exportDir: null }))}
                disabled={busy}
              >
                清空导出目录
              </button>
            </div>
            <div className="kicker">.kpkg 输出目录</div>
          </div>

          <div className="settings-field">
            <div className="field-head">
              <span className="section-title">ffmpeg 路径</span>
            </div>
            <div className="field-row">
              <input
                className="mono"
                aria-label="ffmpeg 路径"
                value={draft.ffmpegPath ?? ''}
                placeholder="留空则用系统 PATH"
                onChange={(e) =>
                  setDraft((d) => ({ ...d, ffmpegPath: e.target.value || null }))
                }
              />
              <button type="button" className="btn-sm" onClick={pickFfmpeg} disabled={busy}>
                选择 ffmpeg
              </button>
              <button
                type="button"
                className="btn-sm"
                onClick={() => setDraft((d) => ({ ...d, ffmpegPath: null }))}
                disabled={busy}
              >
                清空 ffmpeg
              </button>
            </div>
            <div className="kicker">导唱轨 vocal.m4a 编码用可执行文件</div>
          </div>

          {pendingAffected !== null && (
            <div className="migration-confirm" role="alert">
              <div className="migration-head">
                <span aria-hidden="true">⚠</span> 工作目录迁移二次确认
                <span className="tag tag-orange">迁移 {pendingAffected} 个任务</span>
              </div>
              <div>
                {`工作目录已更改，将迁移 ${pendingAffected} 个任务到新目录，确认？`}
              </div>
              <div className="kicker" style={{ marginTop: 5 }}>
                任一步失败整体回滚到旧目录，settings 保持旧值并报错；迁移成功后旧目录留空壳不删除。
              </div>
              <div className="migration-actions">
                <button type="button" className="btn-sm btn-pink" onClick={doMigrate} disabled={busy}>
                  确认迁移
                </button>
                <button
                  type="button"
                  className="btn-sm"
                  onClick={() => {
                    setPendingAffected(null);
                    setDraft((d) => ({ ...d, workspaceDir: originalWorkspace }));
                  }}
                  disabled={busy}
                >
                  取消迁移
                </button>
              </div>
            </div>
          )}
        </div>

        <footer className="settings-footer">
          <button type="button" className="btn-sm" onClick={onClose} disabled={busy}>
            取消
          </button>
          <button type="button" className="btn-sm btn-pink" style={{ padding: '0 20px' }} onClick={save} disabled={busy}>
            保存设置
          </button>
        </footer>
      </div>
    </div>
  );
}
