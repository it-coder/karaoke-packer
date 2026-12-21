import { describe, expect, it } from 'vitest';
import {
  percentToTime,
  playheadPercent,
  pxToMs,
  timeToPercent,
  wordBlockStyle,
} from './timeScale';

describe('timeScale (统一百分比坐标系)', () => {
  it('timeToPercent / percentToTime 互逆且钳制', () => {
    expect(timeToPercent(30_000, 60_000)).toBe(50);
    expect(timeToPercent(-100, 60_000)).toBe(0);
    expect(timeToPercent(99_999, 60_000)).toBe(100);
    expect(percentToTime(50, 60_000)).toBe(30_000);
    expect(percentToTime(-10, 60_000)).toBe(0);
    expect(percentToTime(120, 60_000)).toBe(60_000);
    // 同一时刻在波形与歌词得到相同百分比（对齐的核心保证）。
    expect(percentToTime(timeToPercent(12_345, 60_000), 60_000)).toBeCloseTo(12_345, -1);
  });

  it('durationMs<=0 时全部返回 0，不产生 NaN/Infinity', () => {
    expect(timeToPercent(100, 0)).toBe(0);
    expect(percentToTime(50, 0)).toBe(0);
    expect(pxToMs(10, 100, 0)).toBe(0);
    expect(playheadPercent(10, 0)).toBe(0);
  });

  it('wordBlockStyle 用 left/width 百分比定位词块', () => {
    expect(wordBlockStyle(15_000, 21_000, 60_000)).toEqual({
      left: '25%',
      width: '10%',
    });
    // 末词贴音频尾部不越界。
    expect(wordBlockStyle(55_000, 70_000, 60_000)).toEqual({
      left: '91.66666666666666%',
      width: '8.333333333333343%',
    });
  });

  it('pxToMs 按容器宽度换算，与固定 pxPerMs 无关（缩放后仍对齐）', () => {
    // 容器 1000px / 60s：拖 100px = 6s。
    expect(pxToMs(100, 1000, 60_000)).toBe(6000);
    // 容器放大到 2000px，同样拖 100px = 3s（缩放后比例正确）。
    expect(pxToMs(100, 2000, 60_000)).toBe(3000);
    // 不同时长、同容器：60s→6s，30s→3s。
    expect(pxToMs(100, 1000, 30_000)).toBe(3000);
    expect(pxToMs(0, 1000, 60_000)).toBe(0);
    expect(pxToMs(100, 0, 60_000)).toBe(0);
  });

  it('playheadPercent 与 timeToPercent 一致', () => {
    expect(playheadPercent(45_000, 60_000)).toBe(timeToPercent(45_000, 60_000));
  });
});
