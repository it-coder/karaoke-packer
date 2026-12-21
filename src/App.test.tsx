import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { Timeline } from './types';

const api = vi.hoisted(() => ({
  createProject: vi.fn(),
  decodeAndSplit: vi.fn(),
  transcribeProject: vi.fn(),
  getPeaks: vi.fn(),
  packageProject: vi.fn(),
  saveTimeline: vi.fn(),
}));
const dialogOpen = vi.hoisted(() => vi.fn());
const waveCreate = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: dialogOpen }));
vi.mock('./api', () => ({
  createProject: api.createProject,
  decodeAndSplit: api.decodeAndSplit,
  transcribeProject: api.transcribeProject,
  getPeaks: api.getPeaks,
  packageProject: api.packageProject,
  saveTimeline: api.saveTimeline,
}));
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

const OUTPUT = '/tmp/projects/p1/work/p1.kpkg';

beforeEach(() => {
  dialogOpen.mockReset().mockResolvedValue('/songs/demo.mp3');
  api.createProject.mockReset().mockResolvedValue({
    id: 'p1',
    stage: 'draft',
    source: '/songs/demo.mp3',
  });
  api.decodeAndSplit.mockReset().mockResolvedValue({
    vocalsPath: 'vocals.wav',
    instrumentalPath: 'instrumental.wav',
    durationMs: 10_000,
  });
  api.transcribeProject.mockReset().mockResolvedValue(makeTimeline());
  api.getPeaks.mockReset().mockResolvedValue([0.1, 0.2]);
  api.packageProject.mockReset().mockResolvedValue(OUTPUT);
  api.saveTimeline.mockReset().mockResolvedValue(undefined);
  waveCreate.mockReset().mockReturnValue({ on: vi.fn(() => vi.fn()), destroy: vi.fn() });
});
afterEach(() => cleanup());

async function reachReview(): Promise<void> {
  render(<App />);
  fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
  await screen.findByRole('button', { name: /^打包/ });
}

describe('App 端到端串联', () => {
  it('打包按钮调用 packageProject 并展示输出路径与完成阶段', async () => {
    await reachReview();

    fireEvent.click(screen.getByRole('button', { name: /^打包/ }));

    await waitFor(() => expect(api.packageProject).toHaveBeenCalledTimes(1));
    expect(api.packageProject).toHaveBeenCalledWith(
      'p1',
      expect.objectContaining({ durationMs: 10_000 }),
      expect.any(String),
      expect.any(String),
    );
    expect(await screen.findByText(OUTPUT)).toBeTruthy();
    expect(screen.getByTestId('stage-packaged').getAttribute('data-active')).toBe('true');
  });

  it('模型可配置：选择的模型传给 transcribeProject', async () => {
    render(<App />);
    fireEvent.change(screen.getByLabelText('识别模型'), { target: { value: 'base' } });
    fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
    await screen.findByRole('button', { name: /^打包/ });

    expect(api.transcribeProject).toHaveBeenCalledWith('p1', 'base');
  });

  it('新建项目重置状态，可连续处理下一首', async () => {
    await reachReview();
    fireEvent.click(screen.getByRole('button', { name: /^打包/ }));
    await screen.findByText(OUTPUT);

    fireEvent.click(screen.getByRole('button', { name: '新建项目' }));

    // 回到 draft：审核页与打包路径都消失。
    expect(screen.queryByRole('button', { name: /^打包/ })).toBeNull();
    expect(screen.queryByText(OUTPUT)).toBeNull();
    expect(screen.getByTestId('stage-draft').getAttribute('data-active')).toBe('true');

    // 再导入一首（第二个 id）仍能走到审核。
    api.createProject.mockResolvedValueOnce({
      id: 'p2', stage: 'draft', source: '/songs/next.mp3',
    });
    fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
    await screen.findByRole('button', { name: /^打包/ });
    expect(api.transcribeProject).toHaveBeenCalledWith('p2', 'medium');
  });

  it('命令错误展示在顶部 banner（人类可读）', async () => {
    api.packageProject.mockRejectedValue('打包失败：伴奏文件缺失');
    await reachReview();

    fireEvent.click(screen.getByRole('button', { name: /^打包/ }));

    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('伴奏文件缺失');
  });
});
