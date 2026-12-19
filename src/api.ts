import { invoke } from '@tauri-apps/api/core';
import type { ProjectDto, SplitResultDto } from './types';

export function createProject(source: string): Promise<ProjectDto> {
  return invoke<ProjectDto>('create_project', { source });
}

export function decodeAndSplit(projectId: string): Promise<SplitResultDto> {
  return invoke<SplitResultDto>('decode_and_split', { projectId });
}
