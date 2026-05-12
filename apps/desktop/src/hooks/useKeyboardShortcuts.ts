import { useEffect } from 'react';
import { useNavigate } from 'react-router-dom';
import { useRecordingStable } from './useRecording.js';

export function useKeyboardShortcuts() {
  const navigate = useNavigate();
  const { start, status } = useRecordingStable();

  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      // Don't fire shortcuts when typing in inputs
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement ||
        e.target instanceof HTMLSelectElement
      ) {
        return;
      }

      const mod = e.metaKey || e.ctrlKey;

      if (mod && e.key === ',') {
        e.preventDefault();
        navigate('/settings');
        return;
      }
      if (mod && e.key === '1') {
        e.preventDefault();
        navigate('/');
        return;
      }
      if (mod && e.key === '2') {
        e.preventDefault();
        navigate('/sessions');
        return;
      }
      if (mod && e.key === '3') {
        e.preventDefault();
        navigate('/settings');
        return;
      }
      if (mod && e.key === 'n' && status === 'idle') {
        e.preventDefault();
        void start();
      }
    };

    window.addEventListener('keydown', handler);
    return () => window.removeEventListener('keydown', handler);
  }, [navigate, start, status]);
}
