import type { ColumnDef } from '@tanstack/react-table';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { AdminTable } from './AdminTable.js';

type Row = { id: string; name: string };

const data: Row[] = [{ id: 'one', name: 'One' }];
const columns: ColumnDef<Row, unknown>[] = [
  {
    accessorKey: 'name',
    header: 'Name',
  },
];

function renderTable({
  onRowClick,
  hint,
}: {
  onRowClick?: (row: Row) => void;
  hint?: string | null;
} = {}) {
  return renderToStaticMarkup(
    <AdminTable
      data={data}
      columns={columns}
      {...(onRowClick ? { onRowClick } : {})}
      {...(hint !== undefined ? { hint } : {})}
    />
  );
}

describe('AdminTable row-action hint', () => {
  it('does not advertise row details when rows are read-only', () => {
    const html = renderTable();

    expect(html).not.toContain('Click a row to view details');
    expect(html).not.toContain('tabindex="0"');
  });

  it('shows the default hint when rows are actually interactive', () => {
    const html = renderTable({ onRowClick: () => {} });

    expect(html).toContain('Click a row to view details');
    expect(html).toContain('tabindex="0"');
  });

  it('preserves an explicit informational hint', () => {
    expect(renderTable({ hint: 'Values refresh every five minutes.' })).toContain(
      'Values refresh every five minutes.'
    );
  });

  it('allows an interactive table to suppress the default hint explicitly', () => {
    expect(renderTable({ onRowClick: () => {}, hint: null })).not.toContain(
      'Click a row to view details'
    );
  });
});
