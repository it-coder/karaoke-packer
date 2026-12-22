import { STAGES, type Stage } from '../types';

const LABELS: Record<Stage, string> = {
  draft: '导入',
  separating: '分离',
  transcribing: '转录',
  reviewing: '校对',
  packaged: '打包',
};

export function PipelineBar({ stage }: { stage: Stage }) {
  const current = STAGES.indexOf(stage);
  return (
    <div className="pipeline-bar" role="list" aria-label="流水线阶段">
      {STAGES.map((s, i) => {
        const done = i < current;
        const active = i === current;
        const stateClass = done ? ' done' : active ? ' active' : '';
        return (
          <div
            key={s}
            role="listitem"
            data-testid={`stage-${s}`}
            data-active={active ? 'true' : 'false'}
            data-done={done ? 'true' : 'false'}
            className={`pipeline-segment${stateClass}`}
          >
            <div className="seg-top">
              <span>
                {i + 1}. {LABELS[s]}
              </span>
              <span aria-hidden="true">{done ? '✓' : active ? '●' : '○'}</span>
            </div>
            <div className="seg-key">{s}</div>
          </div>
        );
      })}
    </div>
  );
}
