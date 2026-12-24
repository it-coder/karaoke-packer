import { invoke } from '@tauri-apps/api/core';
import type {
  ProjectDto,
  ProjectSummaryDto,
  SettingsChangeDto,
  SettingsDto,
  SplitResultDto,
  Timeline,
} from './types';

export function createProject(source: string): Promise<ProjectDto> {
  return invoke<ProjectDto>('create_project', { source });
}

/** v0.6：带配置创建项目（首页新增任务）。 */
export function createProjectConfigured(
  source: string,
  title: string,
  artist: string,
  model: string,
): Promise<ProjectDto> {
  return invoke<ProjectDto>('create_project_configured', { source, title, artist, model });
}

/** v0.6：首页任务列表。 */
export function listProjects(): Promise<ProjectSummaryDto[]> {
  return invoke<ProjectSummaryDto[]>('list_projects');
}

/** v0.6：加载单个项目配置与阶段。 */
export function getProject(projectId: string): Promise<ProjectDto> {
  return invoke<ProjectDto>('get_project', { projectId });
}

/** v0.6：更新项目配置（draft 阶段）。 */
export function updateProjectConfig(
  projectId: string,
  title: string,
  artist: string,
  model: string,
): Promise<ProjectDto> {
  return invoke<ProjectDto>('update_project_config', { projectId, title, artist, model });
}

/** v0.6：读取审核时间轴（支持重启后继续审核）。 */
export function getTimeline(projectId: string): Promise<Timeline> {
  return invoke<Timeline>('get_timeline', { projectId });
}

/** v0.6：删除任务。 */
export function deleteProject(projectId: string): Promise<void> {
  return invoke<void>('delete_project', { projectId });
}

export function decodeAndSplit(projectId: string): Promise<SplitResultDto> {
  return invoke<SplitResultDto>('decode_and_split', { projectId });
}

export function transcribeProject(projectId: string, model: string): Promise<Timeline> {
  return invoke<Timeline>('transcribe_project', { projectId, model });
}

export function getPeaks(projectId: string, stem: 'vocals' | 'instrumental'): Promise<number[]> {
  return invoke<number[]>('get_peaks', { projectId, stem });
}

/** 导入参考歌词并按参考文本对齐时间轴；返回是否成功应用。 */
export function importReferenceLyrics(projectId: string, text: string): Promise<boolean> {
  return invoke<boolean>('import_reference_lyrics', { projectId, text });
}

export function saveTimeline(projectId: string, timeline: Timeline): Promise<void> {
  return invoke<void>('save_timeline', { projectId, timeline });
}

export function packageProject(
  projectId: string,
  timeline: Timeline,
  title: string,
  artist: string,
): Promise<string> {
  return invoke<string>('package_project', { projectId, timeline, title, artist });
}

/** v0.7：拉取全局设置。 */
export function getSettings(): Promise<SettingsDto> {
  return invoke<SettingsDto>('get_settings');
}

/** v0.7：更新全局设置；工作目录变化时返回迁移预览，不立即生效。 */
export function updateSettings(settings: SettingsDto): Promise<SettingsChangeDto> {
  return invoke<SettingsChangeDto>('update_settings', { settings });
}

/** v0.7：确认工作目录迁移（预览确认后调用）。 */
export function confirmMigration(settings: SettingsDto): Promise<void> {
  return invoke<void>('confirm_migration', { settings });
}
