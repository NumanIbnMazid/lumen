export function Spinner({ label }: { label?: string }) {
  return (
    <div className="flex items-center gap-3 text-sm text-slate-500">
      <div className="dash-spinner" aria-hidden />
      {label ? <span>{label}</span> : null}
    </div>
  );
}
