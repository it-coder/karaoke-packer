import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/react';
import { PipelineBar } from './PipelineBar';

describe('PipelineBar', () => {
  it('highlights the 4th segment when stage is reviewing', () => {
    render(<PipelineBar stage="reviewing" />);

    const segments = screen.getAllByTestId(/^stage-/);
    expect(segments).toHaveLength(5);
    expect(segments[3].getAttribute('data-active')).toBe('true');
    expect(segments[0].getAttribute('data-active')).toBe('false');
    expect(segments[0].getAttribute('data-done')).toBe('true');
    expect(segments[3].getAttribute('data-done')).toBe('false');
    expect(segments[4].getAttribute('data-done')).toBe('false');
  });
});
