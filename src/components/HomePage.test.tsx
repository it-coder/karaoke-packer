import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';

const api = vi.hoisted(() => ({
  listProjects: vi.fn(),
  createProjectConfigured: vi.fn(),
  getSettings: vi.fn(),
  updateSettings: vi.fn(),
  confirmMigration: vi.fn(),
}));
const dialogOpen = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: dialogOpen }));
vi.mock('../api', () => ({
  listProjects: api.listProjects,
  createProjectConfigured: api.createProjectConfigured,
  getSettings: api.getSettings,
  updateSettings: api.updateSettings,
  confirmMigration: api.confirmMigration,
}));

import { HomePage } from './HomePage';

const PROJECTS = [
  {
    id: 'p1',
    stage: 'draft',
    source: '/songs/a.mp3',
    title: '歌一',
    artist: '甲',
    createdAt: 2_000,
  },
  {
    id: 'p2',
    stage: 'reviewing',
    source: '/songs/b.mp3',
    title: '歌二',
    artist: '乙',
    createdAt: 1_000,
  },
];

beforeEach(() => {
  api.listProjects.mockReset().mockResolvedValue(PROJECTS);
  api.createProjectConfigured.mockReset().mockResolvedValue({
    id: 'p3',
    stage: 'draft',
    source: '/songs/c.mp3',
    title: '歌三',
    artist: '丙',
    model: 'medium',
    createdAt: 3_000,
    durationMs: null,
    packagePath: null,
    vocalPath: null,
    instrumentalPath: null,
  });
  dialogOpen.mockReset().mockResolvedValue('/songs/c.mp3');
  api.getSettings.mockReset().mockResolvedValue({
    workspaceDir: '/workspace',
    defaultModel: 'small',
    exportDir: null,
    ffmpegPath: null,
  });
  api.updateSettings.mockReset().mockResolvedValue({ needsMigration: false, affected: 0 });
  api.confirmMigration.mockReset().mockResolvedValue(undefined);
});
afterEach(() => cleanup());

describe('HomePage 任务列表', () => {
  it('加载时展示任务列表并点击进入详情', async () => {
    const onOpen = vi.fn();
    render(<HomePage onOpen={onOpen} onError={vi.fn()} />);

    expect(await screen.findByText('歌一')).toBeTruthy();
    expect(screen.getByText('歌二')).toBeTruthy();
    fireEvent.click(screen.getByText('歌一'));
    expect(onOpen).toHaveBeenCalledWith('p1');
  });

  it('首页标题与阶段标签可见', async () => {
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);

    expect(await screen.findByRole('heading', { name: /任务列表/ })).toBeTruthy();
    expect(screen.getByTestId('task-stage-p1').textContent).toContain('待开始');
  });

  it('新增任务：上传+配置，创建后刷新列表', async () => {
    api.listProjects
      .mockResolvedValueOnce(PROJECTS)
      .mockResolvedValueOnce([...PROJECTS, { ...PROJECTS[0], id: 'p3', title: '歌三' }]);
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '新增解析任务' }));
    fireEvent.change(screen.getByLabelText('标题'), { target: { value: '歌三' } });
    fireEvent.change(screen.getByLabelText('歌手'), { target: { value: '丙' } });
    fireEvent.change(screen.getByLabelText('识别模型'), { target: { value: 'base' } });
    fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
    expect(await screen.findByText('/songs/c.mp3')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: '创建任务' }));

    await waitFor(() =>
      expect(api.createProjectConfigured).toHaveBeenCalledWith(
        '/songs/c.mp3',
        '歌三',
        '丙',
        'base',
      ),
    );
    expect(api.listProjects).toHaveBeenCalledTimes(2);
    expect(await screen.findByText('歌三')).toBeTruthy();
  });

  it('同名同歌手复用已有任务：提示并直接打开该任务', async () => {
    api.createProjectConfigured.mockResolvedValue({
      id: 'p2',
      stage: 'reviewing',
      source: '/songs/b.mp3',
      title: '歌二',
      artist: '乙',
      model: 'medium',
      createdAt: 1_000,
      durationMs: 10_000,
      packagePath: null,
      vocalPath: null,
      instrumentalPath: null,
      originalPath: '/songs/b.mp3',
      reused: true,
    });
    const onOpen = vi.fn();
    const onNotice = vi.fn();
    render(<HomePage onOpen={onOpen} onError={vi.fn()} onNotice={onNotice} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '新增解析任务' }));
    fireEvent.change(screen.getByLabelText('标题'), { target: { value: '歌二' } });
    fireEvent.change(screen.getByLabelText('歌手'), { target: { value: '乙' } });
    fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
    await screen.findByText('/songs/c.mp3');
    fireEvent.click(screen.getByRole('button', { name: '创建任务' }));

    await waitFor(() => expect(onOpen).toHaveBeenCalledWith('p2'));
    expect(onNotice).toHaveBeenCalledWith(
      expect.stringContaining('已复用同名同歌手任务「歌二 - 乙」'),
    );
    expect(api.listProjects).toHaveBeenCalledTimes(1);
  });

  it('解析中的任务被复用时提示正在解析中', async () => {
    api.createProjectConfigured.mockResolvedValue({
      id: 'p2',
      stage: 'transcribing',
      source: '/songs/b.mp3',
      title: '歌二',
      artist: '乙',
      model: 'medium',
      createdAt: 1_000,
      durationMs: 10_000,
      packagePath: null,
      vocalPath: null,
      instrumentalPath: null,
      originalPath: '/songs/b.mp3',
      reused: true,
    });
    const onNotice = vi.fn();
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} onNotice={onNotice} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '新增解析任务' }));
    fireEvent.change(screen.getByLabelText('标题'), { target: { value: '歌二' } });
    fireEvent.change(screen.getByLabelText('歌手'), { target: { value: '乙' } });
    fireEvent.click(screen.getByRole('button', { name: '选择音频文件' }));
    await screen.findByText('/songs/c.mp3');
    fireEvent.click(screen.getByRole('button', { name: '创建任务' }));

    await waitFor(() =>
      expect(onNotice).toHaveBeenCalledWith(
        expect.stringContaining('正在解析中'),
      ),
    );
  });

  it('新增任务的模型预填来自全局设置', async () => {
    api.getSettings.mockResolvedValue({
      workspaceDir: '/workspace',
      defaultModel: 'small',
      exportDir: null,
      ffmpegPath: null,
    });
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '新增解析任务' }));
    await waitFor(() =>
      expect((screen.getByLabelText('识别模型') as HTMLSelectElement).value).toBe('small'),
    );
  });

  it('阶段筛选 pills 按状态过滤任务列表', async () => {
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '可审核' }));
    expect(screen.getByText('歌二')).toBeTruthy();
    expect(screen.queryByText('歌一')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: '全部' }));
    expect(screen.getByText('歌一')).toBeTruthy();
  });

  it('新增表单支持拖入音频文件', async () => {
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);
    await screen.findByText('歌一');
    fireEvent.click(screen.getByRole('button', { name: '新增解析任务' }));

    const zone = screen.getByTestId('audio-dropzone');
    fireEvent.drop(zone, { dataTransfer: { files: [{ name: '拖入歌曲.flac' }] } });

    expect(await screen.findByText('拖入歌曲.flac')).toBeTruthy();
  });

  it('点击设置按钮打开设置弹窗', async () => {
    render(<HomePage onOpen={vi.fn()} onError={vi.fn()} />);
    await screen.findByText('歌一');

    fireEvent.click(screen.getByRole('button', { name: '设置' }));

    expect(screen.getByRole('dialog', { name: '全局设置' })).toBeTruthy();
  });

  it('列表加载失败上报错误', async () => {
    api.listProjects.mockRejectedValue('读取任务列表失败');
    const onError = vi.fn();
    render(<HomePage onOpen={vi.fn()} onError={onError} />);

    await waitFor(() => expect(onError).toHaveBeenCalled());
  });
});
