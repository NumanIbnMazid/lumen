interface Props {
  level: number; // 0.0 – 1.0 RMS
}

const BARS = 20;

const BAR_KEYS = Array.from({ length: BARS }, (_, i) => `bar-${i}`);

export function AudioLevelMeter({ level }: Props) {
  const filled = Math.round(level * BARS);

  return (
    <div
      role="meter"
      aria-valuenow={Math.round(level * 100)}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-label="Microphone level"
      className="flex items-center gap-0.5 h-5"
    >
      {BAR_KEYS.map((key, i) => {
        const active = i < filled;
        const hue = active
          ? i < BARS * 0.6
            ? 'bg-emerald-400'
            : i < BARS * 0.85
              ? 'bg-amber-400'
              : 'bg-rose-500'
          : 'bg-white/10';
        return (
          <span
            key={key}
            className={`flex-1 rounded-sm transition-colors duration-75 ${hue}`}
            style={{ height: `${50 + (i / BARS) * 50}%` }}
          />
        );
      })}
    </div>
  );
}
