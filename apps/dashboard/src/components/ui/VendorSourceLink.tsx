export function VendorSourceLink({ url, label }: { url: string; label: string }) {
  const href = url.trim();
  if (!href.startsWith('http://') && !href.startsWith('https://')) {
    return <span className="text-slate-600">{label}</span>;
  }
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className="inline-flex items-center gap-1 text-indigo-600 hover:text-indigo-800 hover:underline"
      onClick={(e) => e.stopPropagation()}
    >
      {label}
      <span aria-hidden className="text-xs">
        ↗
      </span>
    </a>
  );
}

export function vendorSourceLabel(source: string): string {
  if (source.startsWith('https://') || source.startsWith('http://')) {
    try {
      return new URL(source).hostname.replace(/^www\./, '');
    } catch {
      return 'Official pricing';
    }
  }
  return source;
}
