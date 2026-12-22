import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ReviewToolbar } from './ReviewToolbar';
import type { ReviewMode, ReviewView } from './ReviewToolbar';

afterEach(() => cleanup());

function setup(overrides: Record<string, unknown> = {}) {
  const props = {
    mode: 'edit' as ReviewMode,
    view: 'advanced' as ReviewView,
    canUndo: true,
    canRedo: false,
    offsetMs: 0,
    maxOffsetMs: 10_000,
    compare: false,
    onModeChange: vi.fn(),
    onViewChange: vi.fn(),
    onUndo: vi.fn(),
    onRedo: vi.fn(),
    onUndoAll: vi.fn(),
    onFindReplace: vi.fn(),
    onOffsetChange: vi.fn(),
    onToggleCompare: vi.fn(),
    ...overrides,
  };
  render(<ReviewToolbar {...props} />);
  return props;
}

describe('ReviewToolbar', () => {
  it('reports mode switches', () => {
    const props = setup();

    fireEvent.click(screen.getByRole('button', { name: '高亮模式' }));
    expect(props.onModeChange).toHaveBeenCalledWith('highlight');
    fireEvent.click(screen.getByRole('button', { name: '删除模式' }));
    expect(props.onModeChange).toHaveBeenCalledWith('delete');
  });

  it('reports view switches', () => {
    const props = setup();

    fireEvent.click(screen.getByRole('button', { name: '简单' }));
    expect(props.onViewChange).toHaveBeenCalledWith('simple');
    fireEvent.click(screen.getByRole('button', { name: '波形图' }));
    expect(props.onViewChange).toHaveBeenCalledWith('waveform');
  });

  it('wires history, find/replace, offset and compare controls', () => {
    const props = setup();

    fireEvent.click(screen.getByRole('button', { name: '撤销' }));
    expect(props.onUndo).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: '全部撤销' }));
    expect(props.onUndoAll).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: '对照模式' }));
    expect(props.onToggleCompare).toHaveBeenCalledTimes(1);

    fireEvent.change(screen.getByLabelText('查找'), { target: { value: '你' } });
    fireEvent.change(screen.getByLabelText('替换为'), { target: { value: '您' } });
    fireEvent.click(screen.getByRole('button', { name: '替换' }));
    expect(props.onFindReplace).toHaveBeenCalledWith('你', '您');

    const offsetSlider = screen.getByLabelText('时间偏移');
    expect(offsetSlider.getAttribute('min')).toBe('-10000');
    fireEvent.change(offsetSlider, { target: { value: '500' } });
    expect(props.onOffsetChange).toHaveBeenCalledWith(500);
  });

  it('展示负向时间偏移数值与三档分段控件', () => {
    setup({ offsetMs: -120 });
    expect(screen.getByTestId('offset-value').textContent).toContain('-120 ms');
    expect(screen.getByRole('button', { name: '高级' }).getAttribute('aria-pressed')).toBe('true');
  });
});
