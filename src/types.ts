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
