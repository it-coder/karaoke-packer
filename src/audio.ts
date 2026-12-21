import { convertFileSrc } from '@tauri-apps/api/core';

/**
 * 把后端返回的本地文件路径转成 webview 可直接用于 `<audio src>` 的 asset URL。
 * 非 Tauri 环境（如 vitest/jsdom）下没有注入 internals，原样返回路径避免抛错。
 */
export function audioFileSrc(path: string): string {
  if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
    return convertFileSrc(path);
  }
  return path;
}
