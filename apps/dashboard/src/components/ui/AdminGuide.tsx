import { useState } from 'react';
import {
  type AdminGuideId,
  type AdminGuideSection,
  getAdminGuide,
} from '../../lib/admin-guide-content.js';
import { Button } from './Button.js';
import { Modal } from './Modal.js';

function GuideBody({ sections }: { sections: AdminGuideSection[] }) {
  return (
    <div className="space-y-6 text-sm text-slate-700">
      {sections.map((section) => (
        <section key={section.title}>
          <h3 className="font-semibold text-slate-900">{section.title}</h3>
          {section.body.length > 0 ? (
            <div className="mt-2 space-y-2">
              {section.body.map((paragraph) => (
                <p key={paragraph.slice(0, 48)}>{paragraph}</p>
              ))}
            </div>
          ) : null}
          {section.steps ? (
            <ol className="mt-2 list-decimal space-y-1 pl-5">
              {section.steps.map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
          ) : null}
        </section>
      ))}
    </div>
  );
}

/** Inline collapsible admin guide — place below page header on complex screens. */
export function AdminGuidePanel({
  guideId,
  defaultOpen = false,
}: {
  guideId: AdminGuideId;
  defaultOpen?: boolean;
}) {
  const guide = getAdminGuide(guideId);
  const [open, setOpen] = useState(defaultOpen);

  return (
    <div className="mb-6 rounded-xl border border-indigo-100 bg-indigo-50/60">
      <button
        type="button"
        className="flex w-full items-start justify-between gap-4 px-4 py-3 text-left"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
      >
        <div>
          <p className="text-sm font-semibold text-indigo-950">{guide.title}</p>
          <p className="mt-0.5 text-sm text-indigo-900/80">{guide.summary}</p>
        </div>
        <span className="shrink-0 text-xs font-medium text-indigo-700">
          {open ? 'Hide' : 'Show'}
        </span>
      </button>
      {open ? (
        <div className="border-t border-indigo-100 px-4 pb-4 pt-3">
          <GuideBody sections={guide.sections} />
        </div>
      ) : null}
    </div>
  );
}

/** Compact “Admin guide” button — opens the same content in a modal. */
export function AdminHelpButton({ guideId }: { guideId: AdminGuideId }) {
  const guide = getAdminGuide(guideId);
  const [open, setOpen] = useState(false);

  return (
    <>
      <Button variant="secondary" onClick={() => setOpen(true)}>
        Admin guide
      </Button>
      <Modal
        open={open}
        wide
        title={guide.title}
        description={guide.summary}
        onClose={() => setOpen(false)}
        footer={
          <Button variant="secondary" onClick={() => setOpen(false)}>
            Close
          </Button>
        }
      >
        <GuideBody sections={guide.sections} />
      </Modal>
    </>
  );
}

/** Short inline callout (e.g. inside modals). */
export function AdminGuideCallout({ guideId }: { guideId: AdminGuideId }) {
  const guide = getAdminGuide(guideId);
  const [modalOpen, setModalOpen] = useState(false);

  return (
    <>
      <div className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-2 text-sm text-slate-600">
        {guide.summary}{' '}
        <button
          type="button"
          className="font-medium text-indigo-700 underline"
          onClick={() => setModalOpen(true)}
        >
          Read admin guide
        </button>
      </div>
      <Modal
        open={modalOpen}
        wide
        title={guide.title}
        onClose={() => setModalOpen(false)}
        footer={
          <Button variant="secondary" onClick={() => setModalOpen(false)}>
            Close
          </Button>
        }
      >
        <GuideBody sections={guide.sections} />
      </Modal>
    </>
  );
}
