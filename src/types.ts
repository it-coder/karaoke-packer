// 与 Rust 端 domain/job.rs、commands.rs、pipeline/split.rs 的 TS 镜像。

export type Stage = 'draft' | 'separating' | 'transcribing' | 'reviewing' | 'packaged';

export const STAGES: Stage[] = [
  'draft',
  'separating',
  'transcribing',
  'reviewing',
  'packaged',
];

export interface ProjectDto {
  id: string;
  stage: Stage;
  source: string;
}

export interface SplitResultDto {
  vocalsPath: string;
  instrumentalPath: string;
  durationMs: number;
}

// 与 Rust 端 domain/timeline.rs、pipeline/lyrics.rs 的 TS 镜像。
export interface TranscriptToken {
  text: string;
  startMs: number;
  endMs: number;
}

export interface LyricWord {
  text: string;
  startMs: number;
  endMs: number;
  reviewed: boolean;
}

export interface LyricLine {
  id: string;
  startMs: number;
  endMs: number;
  text: string;
  words: LyricWord[];
}

export interface Timeline {
  version: number;
  language: string;
  durationMs: number;
  offsetMs: number;
  lines: LyricLine[];
}
