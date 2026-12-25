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
  title: string;
  artist: string;
  model: string;
  createdAt: number;
  durationMs: number | null;
  packagePath: string | null;
  vocalPath: string | null;
  instrumentalPath: string | null;
  originalPath: string | null;
  /** 创建请求是否复用了已存在的同名同歌手任务。 */
  reused?: boolean;
}

/** v0.7：全局设置 DTO。 */
export interface SettingsDto {
  workspaceDir: string;
  defaultModel: string;
  exportDir: string | null;
  ffmpegPath: string | null;
}

/** v0.7：设置变更预览（工作目录变化时返回）。 */
export interface SettingsChangeDto {
  needsMigration: boolean;
  affected: number;
}

/** v0.6：首页任务列表用的精简 DTO。 */
export interface ProjectSummaryDto {
  id: string;
  stage: Stage;
  source: string;
  title: string;
  artist: string;
  createdAt: number;
}

/** Whisper 可选模型（首页新增 / 详情配置共用）。 */
export const WHISPER_MODELS = ['tiny', 'base', 'small', 'medium', 'large-v3'] as const;

/** 阶段式进度百分比（v0.6：非实时回调）。 */
export const STAGE_PROGRESS: Record<Stage, number> = {
  draft: 0,
  separating: 30,
  transcribing: 70,
  reviewing: 100,
  packaged: 100,
};

export const STAGE_TEXT: Record<Stage, string> = {
  draft: '待开始',
  separating: '正在分离人声与伴奏…（首次需下载分离模型）',
  transcribing: '正在转录歌词…（首次需下载 Whisper 模型）',
  reviewing: '解析完成，可进入审核',
  packaged: '已打包',
};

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
