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
      {STAGES.map((s, i) => (
        <div
          key={s}
          role="listitem"
          data-testid={`stage-${s}`}
          data-active={i === current ? 'true' : 'false'}
          className={`pipeline-segment${i === current ? ' active' : ''}`}
        >
          {LABELS[s]}
        </div>
      ))}
    </div>
  );
}
