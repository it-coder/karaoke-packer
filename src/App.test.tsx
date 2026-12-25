import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { Timeline } from './types';

const api = vi.hoisted(() => ({
  listProjects: vi.fn(),
  createProjectConfigured: vi.fn(),
  getProject: vi.fn(),
  updateProjectConfig: vi.fn(),
  decodeAndSplit: vi.fn(),
  transcribeProject: vi.fn(),
  getPeaks: vi.fn(),
  getTimeline: vi.fn(),
  packageProject: vi.fn(),
  saveTimeline: vi.fn(),
  deleteProject: vi.fn(),
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  confirmMigration: vi.fn(),
}));
const dialogOpen = vi.hoisted(() => vi.fn());
const waveCreate = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: dialogOpen }));
vi.mock('./api', () => api);
vi.mock('wavesurfer.js', () => ({
  default: { create: (...args: unknown[]) => waveCreate(...args) },
}));

import App from './App';

function makeTimeline(): Timeline {
  return {
    version: 1,
    language: 'zh',
    durationMs: 10_000,
    offsetMs: 0,
    lines: [
      {
        id: 'l1',
        startMs: 1_000,
        endMs: 9_000,
        text: '你好世界',
        words: [{ text: '你好世界', startMs: 1_000, endMs: 9_000, reviewed: false }],
      },
    ],
  };
}

function project(stage: string) {
  return {
    id: 'p1',
    stage,
    source: '/songs/demo.mp3',
    title: '标题',
    artist: '歌手',
    model: 'medium',
    createdAt: 1_000,
    durationMs: 10_000,
    packagePath: null,
    vocalPath: null,
    instrumentalPath: null,
  };
}

const OUTPUT = '/tmp/projects/p1/work/p1.kpkg';

beforeEach(() => {
  Object.values(api).forEach((fn) => fn.mockReset());
  api.getSettings.mockResolvedValue({
    workspaceDir: '/workspace',
    defaultModel: 'medium',
    exportDir: null,
    ffmpegPath: null,
  });
  api.updateSettings.mockResolvedValue({ needsMigration: false, affected: 0 });
  api.confirmMigration.mockResolvedValue(undefined);
  api.listProjects.mockResolvedValue([{ ...project('draft'), createdAt: 1_000 }]);
  api.createProjectConfigured.mockResolvedValue(project('draft'));
  api.getProject.mockResolvedValue(project('draft'));
  api.updateProjectConfig.mockImplementation((_id, title, artist, model) =>
    Promise.resolve({ ...project('draft'), title, artist, model }),
  );
  api.decodeAndSplit.mockResolvedValue({
    vocalsPath: 'vocals.wav',
    instrumentalPath: 'instrumental.wav',
    durationMs: 10_000,
  });
  api.transcribeProject.mockResolvedValue(makeTimeline());
  api.getPeaks.mockResolvedValue([0.1, 0.2]);
  api.getTimeline.mockResolvedValue(makeTimeline());
  api.packageProject.mockResolvedValue(OUTPUT);
  api.saveTimeline.mockResolvedValue(undefined);
  api.deleteProject.mockResolvedValue(undefined);
  dialogOpen.mockReset().mockResolvedValue('/songs/demo.mp3');
  waveCreate.mockReset().mockReturnValue({ on: vi.fn(() => vi.fn()), destroy: vi.fn() });
});
afterEach(() => cleanup());

async function reachReview(firstTitle = '标题'): Promise<void> {
  render(<App />);
  await screen.findByText(firstTitle);
  fireEvent.click(screen.getByText(firstTitle));
  await screen.findByRole('button', { name: '开始解析' });
  fireEvent.click(screen.getByRole('button', { name: '开始解析' }));
  await screen.findByRole('button', { name: '进入审核' });
  fireEvent.click(screen.getByRole('button', { name: '进入审核' }));
  await screen.findByLabelText('歌词审核');
}

describe('App 应用级流程', () => {
  it('渲染暗色工作台标题栏与全局设置状态栏', async () => {
    api.getSettings.mockResolvedValue({
      workspaceDir: '/workspace',
      defaultModel: 'small',
      exportDir: '/exports',
      ffmpegPath: '/usr/bin/ffmpeg',
    });
    render(<App />);

    expect(screen.queryByTestId('app-titlebar')).toBeNull();
    expect(screen.queryByText('v0.7 · 本地工作台')).toBeNull();
    const status = await screen.findByTestId('app-statusbar');
    expect(status.textContent).toContain('/workspace');
    expect(status.textContent).toContain('small');
    expect(status.textContent).toContain('/exports');
    expect(status.textContent).toContain('/usr/bin/ffmpeg');
  });

  it('首页 → 详情 → 解析 → 进入审核 → 打包', async () => {
    await reachReview();

    fireEvent.click(screen.getByRole('button', { name: /^打包/ }));

    await waitFor(() => expect(api.packageProject).toHaveBeenCalledTimes(1));
    expect(api.packageProject).toHaveBeenCalledWith(
      'p1',
      expect.objectContaining({ durationMs: 10_000 }),
      expect.any(String),
      expect.any(String),
    );
    // 审核页内直接展示打包成功提示，无需返回详情
    const notice = await screen.findByRole('status');
    expect(notice.textContent).toContain('已打包');
    fireEvent.click(screen.getByRole('button', { name: '返回详情' }));
    expect(await screen.findByText(OUTPUT)).toBeTruthy();
    expect(screen.getByTestId('stage-packaged').getAttribute('data-active')).toBe('true');
  });

  it('模型可配置：详情配置的模型传给 transcribeProject', async () => {
    render(<App />);
    await screen.findByText('标题');
    fireEvent.click(screen.getByText('标题'));
    await screen.findByRole('button', { name: '开始解析' });

    fireEvent.change(screen.getByLabelText('识别模型'), { target: { value: 'base' } });
    fireEvent.click(screen.getByRole('button', { name: '开始解析' }));

    await screen.findByRole('button', { name: '进入审核' });
    expect(api.transcribeProject).toHaveBeenCalledWith('p1', 'base');
  });

  it('返回列表后可打开另一任务', async () => {
    api.listProjects.mockResolvedValue([
      { ...project('draft'), id: 'p1', title: '标题' },
      { ...project('reviewing'), id: 'p2', title: '第二个' },
    ]);
    api.getProject.mockImplementation((id: string) =>
      Promise.resolve(id === 'p2' ? { ...project('reviewing'), id: 'p2', title: '第二个' } : project('draft')),
    );
    await reachReview();
    fireEvent.click(screen.getByRole('button', { name: '返回详情' }));
    fireEvent.click(screen.getByRole('button', { name: '返回列表' }));

    fireEvent.click(await screen.findByText('第二个'));

    await screen.findByRole('button', { name: '进入审核' });
    expect(api.getProject).toHaveBeenCalledWith('p2');
  });

  it('命令错误展示在顶部 banner（人类可读）', async () => {
    api.packageProject.mockRejectedValue('打包失败：伴奏文件缺失');
    await reachReview();

    fireEvent.click(screen.getByRole('button', { name: /^打包/ }));

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('伴奏文件缺失');
    expect(screen.queryByRole('status')?.textContent ?? '').not.toContain('已打包');
  });
});
