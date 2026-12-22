import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';

const api = vi.hoisted(() => ({
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  confirmMigration: vi.fn(),
}));
const dialogOpen = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: dialogOpen }));
vi.mock('../api', () => ({
  getSettings: api.getSettings,
  updateSettings: api.updateSettings,
  confirmMigration: api.confirmMigration,
}));

import { SettingsDialog } from './SettingsDialog';

const SETTINGS = {
  workspaceDir: '/old/workspace',
  defaultModel: 'medium',
  exportDir: null,
  ffmpegPath: null,
};

afterEach(() => cleanup());

beforeEach(() => {
  api.getSettings.mockReset().mockResolvedValue(SETTINGS);
  api.updateSettings.mockReset().mockResolvedValue({ needsMigration: false, affected: 0 });
  api.confirmMigration.mockReset().mockResolvedValue(undefined);
  dialogOpen.mockReset();
});

describe('SettingsDialog', () => {
  it('加载并渲染四项设置', async () => {
    render(<SettingsDialog onClose={vi.fn()} onError={vi.fn()} />);

    expect(await screen.findByDisplayValue('/old/workspace')).toBeTruthy();
    expect((screen.getByLabelText('默认识别模型') as HTMLSelectElement).value).toBe('medium');
    expect(screen.getByLabelText('导出目录')).toBeTruthy();
    expect(screen.getByLabelText('ffmpeg 路径')).toBeTruthy();
    expect(screen.getByRole('button', { name: '关闭设置' })).toBeTruthy();
    expect(screen.getByTestId('settings-config-dir-note').textContent).toContain('settings.json');
  });

  it('工作目录变化时先预览再确认迁移', async () => {
    api.updateSettings.mockResolvedValue({ needsMigration: true, affected: 3 });
    const onClose = vi.fn();
    render(<SettingsDialog onClose={onClose} onError={vi.fn()} />);
    await screen.findByDisplayValue('/old/workspace');

    fireEvent.change(screen.getByLabelText('工作目录'), {
      target: { value: '/new/workspace' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存设置' }));

    expect(await screen.findByText(/将迁移 3 个任务/)).toBeTruthy();
    expect(api.confirmMigration).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: '确认迁移' }));
    await waitFor(() => expect(api.confirmMigration).toHaveBeenCalledTimes(1));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('取消迁移不执行 confirmMigration', async () => {
    api.updateSettings.mockResolvedValue({ needsMigration: true, affected: 2 });
    const onClose = vi.fn();
    render(<SettingsDialog onClose={onClose} onError={vi.fn()} />);
    await screen.findByDisplayValue('/old/workspace');

    fireEvent.change(screen.getByLabelText('工作目录'), {
      target: { value: '/new/workspace' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存设置' }));
    expect(await screen.findByText(/将迁移 2 个任务/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: '取消迁移' }));
    expect(api.confirmMigration).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('无迁移时直接保存关闭', async () => {
    const onClose = vi.fn();
    render(<SettingsDialog onClose={onClose} onError={vi.fn()} />);
    await screen.findByDisplayValue('/old/workspace');

    fireEvent.change(screen.getByLabelText('默认识别模型'), {
      target: { value: 'small' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存设置' }));

    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(api.confirmMigration).not.toHaveBeenCalled();
    expect(api.updateSettings).toHaveBeenCalledWith(
      expect.objectContaining({ defaultModel: 'small' }),
    );
  });

  it('迁移失败上报 onError 且不关闭', async () => {
    api.updateSettings.mockResolvedValue({ needsMigration: true, affected: 1 });
    api.confirmMigration.mockRejectedValue(new Error('磁盘空间不足'));
    const onError = vi.fn();
    const onClose = vi.fn();
    render(<SettingsDialog onClose={onClose} onError={onError} />);
    await screen.findByDisplayValue('/old/workspace');

    fireEvent.change(screen.getByLabelText('工作目录'), {
      target: { value: '/new/workspace' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存设置' }));
    fireEvent.click(await screen.findByRole('button', { name: '确认迁移' }));

    await waitFor(() => expect(onError).toHaveBeenCalled());
    expect(onClose).not.toHaveBeenCalled();
  });
});
