export interface MetricCounter {
  name: string;
  help: string;
  labels: Record<string, string>;
  value: number;
}

export interface MetricHistogram {
  name: string;
  help: string;
  labels: Record<string, string>;
  buckets: Map<number, number>;
  sum: number;
  count: number;
}

export class MetricsRegistry {
  private counters = new Map<string, MetricCounter>();
  private histograms = new Map<string, MetricHistogram>();

  private counterKey(name: string, labels: Record<string, string>): string {
    return `${name}|${JSON.stringify(labels)}`;
  }

  incCounter(name: string, help: string, labels: Record<string, string>, delta = 1): void {
    const key = this.counterKey(name, labels);
    const existing = this.counters.get(key);
    if (existing) {
      existing.value += delta;
      return;
    }
    this.counters.set(key, { name, help, labels, value: delta });
  }

  observeHistogram(
    name: string,
    help: string,
    labels: Record<string, string>,
    valueMs: number,
    bucketUpperBounds: number[] = [25, 50, 100, 250, 500, 1000, 2500, 5000, 10_000, 30_000]
  ): void {
    const key = this.counterKey(name, labels);
    let hist = this.histograms.get(key);
    if (!hist) {
      hist = {
        name,
        help,
        labels,
        buckets: new Map(bucketUpperBounds.map((b) => [b, 0])),
        sum: 0,
        count: 0,
      };
      this.histograms.set(key, hist);
    }
    hist.sum += valueMs;
    hist.count += 1;
    for (const bound of hist.buckets.keys()) {
      if (valueMs <= bound) {
        hist.buckets.set(bound, (hist.buckets.get(bound) ?? 0) + 1);
      }
    }
  }

  renderPrometheus(): string {
    const lines: string[] = [];
    const counterNames = new Set<string>();
    for (const c of this.counters.values()) counterNames.add(c.name);
    for (const name of counterNames) {
      const sample = [...this.counters.values()].find((c) => c.name === name);
      if (sample) lines.push(`# HELP ${name} ${sample.help}`, `# TYPE ${name} counter`);
      for (const c of this.counters.values()) {
        if (c.name !== name) continue;
        lines.push(`${name}${formatLabels(c.labels)} ${c.value}`);
      }
    }
    const histNames = new Set<string>();
    for (const h of this.histograms.values()) histNames.add(h.name);
    for (const name of histNames) {
      const sample = [...this.histograms.values()].find((h) => h.name === name);
      if (sample) lines.push(`# HELP ${name} ${sample.help}`, `# TYPE ${name} histogram`);
      for (const h of this.histograms.values()) {
        if (h.name !== name) continue;
        const labelStr = formatLabels(h.labels);
        for (const [bound, count] of [...h.buckets.entries()].sort((a, b) => a[0] - b[0])) {
          lines.push(`${name}_bucket${labelStr},le="${bound}" ${count}`);
        }
        lines.push(`${name}_bucket${labelStr},le="+Inf" ${h.count}`);
        lines.push(`${name}_sum${labelStr} ${h.sum}`);
        lines.push(`${name}_count${labelStr} ${h.count}`);
      }
    }
    return `${lines.join('\n')}\n`;
  }

  reset(): void {
    this.counters.clear();
    this.histograms.clear();
  }
}

function formatLabels(labels: Record<string, string>): string {
  const keys = Object.keys(labels).sort();
  if (keys.length === 0) return '';
  return `{${keys.map((k) => `${k}="${escapeLabel(labels[k] ?? '')}"`).join(',')}}`;
}

function escapeLabel(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n');
}

export const API_CALLS_TOTAL = 'lumen_api_calls_total';
export const API_CALL_DURATION_MS = 'lumen_api_call_duration_ms';
