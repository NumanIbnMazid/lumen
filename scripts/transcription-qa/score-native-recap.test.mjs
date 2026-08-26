import assert from 'node:assert/strict';
import { test } from 'node:test';
import { deflateSync } from 'node:zlib';
import { scoreNativeRecap } from './score-native-recap.mjs';

const EXPECTATIONS = {
  schemaVersion: 1,
  fixtureId: 'recap-test',
  claims: [
    {
      id: 'final-choice',
      category: 'decision',
      surface: 'decision',
      requiredAny: [['universal'], ['decided', 'agreed']],
      evidenceRequired: true,
      evidenceRangesMs: [{ startMs: 10_000, endMs: 20_000 }],
    },
    {
      id: 'owned-task',
      category: 'action',
      surface: 'action',
      requiredAny: [['marketing'], ['research'], ['user requirements']],
      evidenceRequired: true,
      evidenceRangesMs: [{ startMs: 30_000, endMs: 40_000 }],
    },
  ],
  forbiddenLineCombinations: [
    {
      id: 'choice-left-open',
      allAny: [['universal'], ['open question', 'design question']],
      unlessAny: ['decided', 'agreed'],
    },
  ],
};

test('passes complete, cited decision and owned-action surfaces', () => {
  const score = scoreNativeRecap({
    expectations: EXPECTATIONS,
    sections: [
      {
        title: 'Decisions',
        content: '- The group decided the product will be universal. [00:12-00:14]',
      },
      {
        title: 'Actions',
        content: '- Marketing will research user requirements. [00:32-00:36]',
      },
    ],
    actions: ['Marketing will research user requirements. [00:32-00:36]'],
  });
  assert.equal(score.passed, true);
  assert.equal(score.dimensions.decisionCoverage, 100);
  assert.equal(score.dimensions.actionCoverage, 100);
  assert.deepEqual(score.findings, []);
});

test('fails missing claims, wrong evidence and a decision-as-question contradiction', () => {
  const score = scoreNativeRecap({
    expectations: EXPECTATIONS,
    sections: [
      {
        title: 'Discussion',
        content: '- Universal compatibility remains a design question. [00:12]',
      },
      {
        title: 'Actions',
        content: '- Marketing will research user requirements. [01:32]',
      },
    ],
    actions: [],
  });
  assert.equal(score.passed, false);
  assert.equal(score.dimensions.decisionCoverage, 0);
  assert.equal(score.dimensions.actionCoverage, 100);
  assert.equal(score.dimensions.evidenceQuality, 0);
  assert.deepEqual(score.contradictions, ['choice-left-open']);
  assert.ok(score.findings.includes('missing:final-choice'));
  assert.ok(score.findings.includes('invalid_evidence:owned-task'));
});

test('decodes persisted LZ1 sections and reports labelled false-decision precision', () => {
  const content = [
    '- The group decided the product will be universal. [00:12-00:14]',
    '- Marketing will research user requirements. [00:32-00:36]',
    '- The €25 selling target was approved. [00:15]',
  ].join('\n');
  const expectations = {
    ...EXPECTATIONS,
    forbiddenLineCombinations: [
      ...EXPECTATIONS.forbiddenLineCombinations,
      {
        id: 'selling-target-as-decision',
        kind: 'false_decision',
        surface: 'decision',
        allAny: [['25 eur', 'eur 25'], ['target']],
      },
    ],
  };
  const score = scoreNativeRecap({
    expectations,
    sections: [
      {
        title: 'Decisions',
        content: `LZ1:${deflateSync(Buffer.from(content)).toString('base64')}`,
      },
    ],
    actions: [],
  });
  assert.equal(score.dimensions.decisionCoverage, 100);
  assert.equal(score.dimensions.actionCoverage, 100);
  assert.equal(score.dimensions.decisionPrecision, 50);
  assert.equal(score.counts.falseDecisionCount, 1);
  assert.ok(score.findings.includes('contradiction:selling-target-as-decision'));
});

test('fails closed on corrupt LZ1 persisted content', () => {
  assert.throws(
    () =>
      scoreNativeRecap({
        expectations: EXPECTATIONS,
        sections: [{ title: 'Discussion', content: 'LZ1:not-zlib' }],
        actions: [],
      }),
    /invalid LZ1 recap content/u
  );
});
