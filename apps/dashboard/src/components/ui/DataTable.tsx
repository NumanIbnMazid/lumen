export function UsageBar({
  label,
  used,
  included,
  unit,
}: {
  label: string;
  used: number;
  included: number;
  unit: string;
}) {
  const pct =
    included > 0 ? Math.min(100, Math.round((used / included) * 100)) : used > 0 ? 100 : 0;
  const barClass =
    pct >= 90 ? 'dash-progress danger' : pct >= 75 ? 'dash-progress warn' : 'dash-progress';
  return (
    <div>
      <div className="flex justify-between text-xs text-slate-600">
        <span>{label}</span>
        <span>
          {used.toLocaleString()} / {included > 0 ? included.toLocaleString() : '—'} {unit}
        </span>
      </div>
      <div className={`mt-1 ${barClass}`}>
        <span style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
