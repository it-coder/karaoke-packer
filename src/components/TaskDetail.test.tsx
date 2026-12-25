import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { Timeline } from '../types';

const api = vi.hoisted(() => ({
  getProject: vi.fn(),
  updateProjectConfig: vi.fn(),
  decodeAndSplit: vi.fn(),
  transcribeProject: vi.fn(),
  getPeaks: vi.fn(),
  getTimeline: vi.fn(),
  importReferenceLyrics: vi.fn(),
  saveTimeline: vi.fn(),
  packageProject: vi.fn(),
  deleteProject: vi.fn(),
}));
const waveCreate = vi.hoisted(() => vi.fn());

vi.mock('../api', () => ({
  getProject: api.getProject,
  updateProjectConfig: api.updateProjectConfig,
  decodeAndSplit: api.decodeAndSplit,
  transcribeProject: api.transcribeProject,
  getPeaks: api.getPeaks,
  getTimeline: api.getTimeline,
  importReferenceLyrics: api.importReferenceLyrics,
  saveTimeline: api.saveTimeline,
  packageProject: api.packageProject,
  deleteProject: api.deleteProject,
}));
vi.mock('wavesurfer.js', () => ({
  default: { create: (...args: unknown[]) => waveCreate(...args) },
}));

import { TaskDetail } from './TaskDetail';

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

beforeEach(() => {
  Object.values(api).forEach((fn) => fn.mockReset());
  api.getProject.mockResolvedValue(project('draft'));
  api.updateProjectConfig.mockImplementation((_id, title, artist, model) =>
    Promise.resolve({ ...project('draft'), title, artist, model }),
  );
  api.decodeAndSplit.mockResolvedValue({
    vocalsPath: '/tmp/vocals.wav',
    instrumentalPath: '/tmp/instrumental.wav',
    durationMs: 10_000,
  });
  api.transcribeProject.mockResolvedValue(makeTimeline());
  api.getPeaks.mockResolvedValue([0.1, 0.2]);
  api.getTimeline.mockResolvedValue(makeTimeline());
  api.importReferenceLyrics.mockResolvedValue(true);
  api.saveTimeline.mockResolvedValue(undefined);
  api.packageProject.mockResolvedValue('/tmp/p1.kpkg');
  api.deleteProject.mockResolvedValue(undefined);
  waveCreate.mockReset().mockReturnValue({ on: vi.fn(() => vi.fn()), destroy: vi.fn() });
});
afterEach(() => cleanup());

describe('TaskDetail 任务详情', () => {
  it('draft 阶段显示阶段条与进度条，可返回列表', async () => {
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);

    expect(await screen.findByTestId('stage-draft')).toBeTruthy();
    expect(screen.getByTestId('stage-separating')).toBeTruthy();
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('0');
    expect(screen.getByRole('button', { name: '返回列表' })).toBeTruthy();
  });

  it('draft：配置可改并写盘（updateProjectConfig）', async () => {
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByTestId('stage-draft');

    fireEvent.change(screen.getByLabelText('标题'), { target: { value: '新标题' } });
    fireEvent.change(screen.getByLabelText('歌手'), { target: { value: '新歌手' } });
    fireEvent.change(screen.getByLabelText('识别模型'), { target: { value: 'small' } });
    fireEvent.click(screen.getByRole('button', { name: '保存配置' }));

    await waitFor(() =>
      expect(api.updateProjectConfig).toHaveBeenCalledWith('p1', '新标题', '新歌手', 'small'),
    );
  });

  it('点开始解析：分离→转录→peaks，完成后显示进入审核按钮', async () => {
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '开始解析' });

    fireEvent.click(screen.getByRole('button', { name: '开始解析' }));

    expect(await screen.findByRole('button', { name: '进入审核' })).toBeTruthy();
    expect(api.decodeAndSplit).toHaveBeenCalledWith('p1');
    expect(api.transcribeProject).toHaveBeenCalledWith('p1', 'medium');
    expect(api.getPeaks).toHaveBeenCalledWith('p1', 'vocals');
    expect(api.getPeaks).toHaveBeenCalledWith('p1', 'instrumental');
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('100');
  });

  it('中断在 transcribing 的任务显示继续解析，点击后断点续跑', async () => {
    api.getProject.mockResolvedValue(project('transcribing'));
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    const resume = await screen.findByRole('button', { name: '继续解析' });
    expect(screen.getByText('可断点续跑')).toBeTruthy();

    fireEvent.click(resume);

    expect(await screen.findByRole('button', { name: '进入审核' })).toBeTruthy();
    expect(api.decodeAndSplit).toHaveBeenCalledWith('p1');
    expect(api.transcribeProject).toHaveBeenCalledWith('p1', 'medium');
  });

  it('reviewing：右侧流程操作三卡展示且进入审核为当前主操作', async () => {
    api.getProject.mockResolvedValue(project('reviewing'));
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '进入审核' });

    expect(screen.getByText('流程操作')).toBeTruthy();
    expect(screen.getByText('② 进入审核')).toBeTruthy();
    expect(screen.getByText('当前主操作')).toBeTruthy();
    expect(screen.getByText('③ 打包')).toBeTruthy();
  });

  it('reviewing：显式进入审核才渲染审核页', async () => {
    api.getProject.mockResolvedValue(project('reviewing'));
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '进入审核' });

    expect(screen.queryByLabelText('歌词审核')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '进入审核' }));

    expect(await screen.findByLabelText('歌词审核')).toBeTruthy();
    expect(api.getTimeline).toHaveBeenCalledWith('p1');
  });

  it('审核页可导入参考歌词并刷新对齐后的时间轴', async () => {
    api.getProject.mockResolvedValue(project('reviewing'));
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '进入审核' });
    fireEvent.click(screen.getByRole('button', { name: '进入审核' }));
    await screen.findByLabelText('歌词审核');

    fireEvent.click(screen.getByRole('button', { name: '参考歌词对齐' }));
    fireEvent.change(screen.getByLabelText('参考歌词'), {
      target: { value: '从靠近走到结局 告别的话不想听' },
    });
    fireEvent.click(screen.getByRole('button', { name: '导入并对齐' }));

    await waitFor(() =>
      expect(api.importReferenceLyrics).toHaveBeenCalledWith('p1', '从靠近走到结局 告别的话不想听'),
    );
    expect(api.getTimeline).toHaveBeenCalledTimes(2);
  });

  it('进入审核后以全屏审核页替代详情头部与流水线，并可返回详情', async () => {
    api.getProject.mockResolvedValue(project('reviewing'));
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '进入审核' });

    fireEvent.click(screen.getByRole('button', { name: '进入审核' }));
    expect(await screen.findByLabelText('歌词审核')).toBeTruthy();
    expect(screen.queryByText('处理流水线')).toBeNull();
    expect(screen.queryByRole('button', { name: '返回列表' })).toBeNull();
    expect(screen.getByText('标题 · 歌手')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: '返回详情' }));
    expect(screen.getByText('处理流水线')).toBeTruthy();
    expect(screen.getByRole('button', { name: '返回列表' })).toBeTruthy();
  });

  it('重启后从落盘元数据恢复 stems 播放路径', async () => {
    api.getProject.mockResolvedValue({
      ...project('reviewing'),
      vocalPath: '/tmp/stems/vocals.wav',
      instrumentalPath: '/tmp/stems/instrumental.wav',
    });
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={vi.fn()} />);
    await screen.findByRole('button', { name: '进入审核' });

    fireEvent.click(screen.getByRole('button', { name: '进入审核' }));

    const audio = await screen.findByTestId('review-audio');
    expect(audio.getAttribute('src')).toBe('/tmp/stems/instrumental.wav');
  });

  it('错误上报到 onError', async () => {
    api.decodeAndSplit.mockRejectedValue('分离失败');
    const onError = vi.fn();
    render(<TaskDetail projectId="p1" onBack={vi.fn()} onError={onError} />);
    await screen.findByRole('button', { name: '开始解析' });

    fireEvent.click(screen.getByRole('button', { name: '开始解析' }));

    await waitFor(() => expect(onError).toHaveBeenCalled());
  });
});
