/**
 * Server-side batch transcription proxy. The desktop uploads (or references)
 * decrypted audio to `apps/api`, which submits a Speechmatics batch job using
 * the master key and returns a job handle the client can poll.
 *
 * Batch is gated on the minutes quota and is the credit-metered "high-accuracy
 * re-transcription" action; it is NOT auto-run on every stop (the COGS fix).
 */
export interface BatchTranscribeRequest {
  meetingId: string;
  durationSeconds: number;
  accuracy: 'standard' | 'enhanced';
  language: string;
}

export interface BatchTranscribeJob {
  jobId: string;
  status: 'submitted';
}

export interface BatchTranscriber {
  submit(req: BatchTranscribeRequest): Promise<BatchTranscribeJob>;
}

export class FakeBatchTranscriber implements BatchTranscriber {
  public calls = 0;
  async submit(req: BatchTranscribeRequest): Promise<BatchTranscribeJob> {
    this.calls += 1;
    return { jobId: `fake-batch-${req.meetingId}-${this.calls}`, status: 'submitted' };
  }
}
