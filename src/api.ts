import { invoke } from '@tauri-apps/api/core';
import type { ProjectDto, SplitResultDto, Timeline } from './types';

export function createProject(source: string): Promise<ProjectDto> {
  return invoke<ProjectDto>('create_project', { source });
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
