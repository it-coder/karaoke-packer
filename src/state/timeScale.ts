/**
 * v0.4 §6.8：波形与歌词共用的唯一坐标系 = 百分比。
 * 所有时间↔位置换算集中在此，纯函数、可单测，避免波形（百分比）与
 * 歌词（pxPerMs）两套坐标导致缩放后漂移。
 */

/** 毫秒 → 百分比（0–100）。durationMs<=0 时返回 0。 */
export function timeToPercent(ms: number, durationMs: number): number {
  if (!Number.isFinite(ms) || !Number.isFinite(durationMs) || durationMs <= 0) return 0;
  return (Math.max(0, Math.min(ms, durationMs)) / durationMs) * 100;
}

/** 百分比（0–100）→ 毫秒，钳制到 [0, durationMs]。 */
export function percentToTime(percent: number, durationMs: number): number {
  if (!Number.isFinite(percent) || !Number.isFinite(durationMs) || durationMs <= 0) return 0;
  return Math.max(0, Math.min(durationMs, (percent / 100) * durationMs));
}

/** 词块的 left/width 百分比样式。 */
export function wordBlockStyle(
  startMs: number,
  endMs: number,
  durationMs: number,
): { left: string; width: string } {
  const left = timeToPercent(startMs, durationMs);
  const right = timeToPercent(endMs, durationMs);
  return { left: `${left}%`, width: `${Math.max(0, right - left)}%` };
}

/**
 * 像素位移 → 毫秒：以容器实际宽度为标尺，与 durationMs 无关的坐标比例。
 * 这样波形（按百分比渲染）与歌词拖拽（按容器宽度换算）始终对齐。
 */
export function pxToMs(deltaPx: number, containerWidth: number, durationMs: number): number {
  if (!Number.isFinite(deltaPx) || !Number.isFinite(containerWidth) || containerWidth <= 0) {
    return 0;
  }
  if (!Number.isFinite(durationMs) || durationMs <= 0) return 0;
  return Math.round((deltaPx / containerWidth) * durationMs);
}

/** 播放头百分比位置。 */
export function playheadPercent(currentMs: number, durationMs: number): number {
  return timeToPercent(currentMs, durationMs);
}
