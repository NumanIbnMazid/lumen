import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import {
  adverse,
  assemble,
  assertDisjoint,
  build,
  fixtureCase,
  hash,
  trimEdges,
  wav,
} from './build-synthetic-speaker-fixture.mjs';

test('fixture generation refuses to overwrite a frozen directory before synthesis', () => {
  const directory = mkdtempSync(join(tmpdir(), 'lumen-frozen-fixture-'));
  try {
    writeFileSync(join(directory, 'manifest.json'), 'frozen');
    assert.throws(() => build(directory, 'short'), { code: 'EEXIST' });
    assert.equal(readFileSync(join(directory, 'manifest.json'), 'utf8'), 'frozen');
    assert.throws(() => fixtureCase('unknown'), /standard or short/);
    assert.notEqual(fixtureCase('standard').id, fixtureCase('short').id);
  } finally {
    rmSync(directory, { recursive: true });
  }
});

function samples(values) {
  const bytes = Buffer.alloc(values.length * 2);
  values.forEach((value, index) => bytes.writeInt16LE(value, index * 2));
  return bytes;
}

test('trim and placement preserve source samples and exact inter-turn silence', () => {
  const source = samples([0, 0, 500, -800, 300, 0]);
  const trimmed = trimEdges(source);
  assert.deepEqual([...trimmed.pcm], [...source.subarray(4, 10)]);
  assert.equal(trimmed.sourceStart, 2);
  assert.equal(trimmed.sourceEnd, 5);
  const clips = ['A', 'B'].map((speaker, i) => ({
    ...trimmed,
    speaker,
    text: 'test',
    source: `source-${i}`,
  }));
  const result = assemble(clips, [1]);
  assert.equal(result.turns[0].startSample, 3200);
  assert.equal(result.turns[0].endSample, 3203);
  assert.equal(result.turns[1].startSample, 3219);
  for (const turn of result.turns) {
    assert.equal(
      hash(result.pcm.subarray(turn.startSample * 2, turn.endSample * 2)),
      turn.pcmSha256
    );
  }
  assert.ok(result.pcm.subarray(3203 * 2, 3219 * 2).every((x) => x === 0));
});

test('enrollment/evaluation overlap is rejected even when clip hashes differ', () => {
  const enrollment = [
    { source: 'recording', sourceStart: 0, sourceEnd: 10, pcmSha256: 'enrolled' },
  ];
  assert.throws(
    () =>
      assertDisjoint(enrollment, [
        { source: 'recording', sourceStart: 9, sourceEnd: 20, pcmSha256: 'different' },
      ]),
    /ranges overlap/
  );
  assert.throws(
    () =>
      assertDisjoint(enrollment, [
        { source: 'copy', sourceStart: 0, sourceEnd: 10, pcmSha256: 'enrolled' },
      ]),
    /reused/
  );
  assert.doesNotThrow(() =>
    assertDisjoint(enrollment, [
      { source: 'recording', sourceStart: 10, sourceEnd: 20, pcmSha256: 'different' },
    ])
  );
});

test('adverse mutation is deterministic and preserves the sample clock', () => {
  const pcm = samples(Array.from({ length: 3200 }, (_, i) => Math.round(30000 * Math.sin(i / 12))));
  const first = adverse(pcm);
  assert.equal(first.length, pcm.length);
  assert.deepEqual(first, adverse(pcm));
  assert.notDeepEqual(first, pcm);
  const encoded = wav(first);
  assert.equal(encoded.readUInt32LE(24), 16000);
  assert.equal(encoded.readUInt16LE(22), 1);
  assert.equal(encoded.readUInt32LE(40), first.length);
  assert.deepEqual(encoded.subarray(44), first);
});

test('silence is not registered as an utterance', () => {
  assert.throws(() => trimEdges(Buffer.alloc(100)), /no speech/);
});
