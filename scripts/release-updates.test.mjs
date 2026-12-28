import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { manifest, stage, verifySignature } from './release-updates.mjs';

const version = '1.2.3';
const repo = 'example/lumen';
const { publicKey, privateKey } = generateKeyPairSync('ed25519');
const keyId = Buffer.from('0102030405060708', 'hex');
const rawKey = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url');
const base64 = (value) => Buffer.from(value).toString('base64');

function publicPacket(algorithm = 'Ed') {
  const packet = Buffer.concat([Buffer.from(algorithm), keyId, rawKey]);
  return base64(`untrusted comment: synthetic public key\n${base64(packet)}\n`);
}

function signaturePacket(bytes, algorithm = 'ED', id = keyId) {
  const message = algorithm === 'ED' ? createHash('blake2b512').update(bytes).digest() : bytes;
  const signature = sign(null, message, privateKey);
  const packet = Buffer.concat([Buffer.from(algorithm), id, signature]);
  const comment = 'timestamp:1';
  const global = sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey);
  return base64(
    `untrusted comment: synthetic signature\n${base64(packet)}\ntrusted comment: ${comment}\n${base64(global)}\n`
  );
}

test('verifies both direct and BLAKE2b-prehashed Ed25519 signatures', () => {
  const bytes = Buffer.from('synthetic installer');
  for (const algorithm of ['Ed', 'ED']) {
    const signature = signaturePacket(bytes, algorithm);
    verifySignature(bytes, signature, publicPacket());
    assert.throws(() => verifySignature(Buffer.from('changed'), signature, publicPacket()));
  }
});

test('rejects invalid algorithm tags and mismatched key IDs', () => {
  const bytes = Buffer.from('synthetic installer');
  const signature = signaturePacket(bytes);
  for (const invalid of [Buffer.from('XX'), Buffer.from([0xc5, 0x64])]) {
    assert.throws(() => verifySignature(bytes, signature, publicPacket(invalid)));
    assert.throws(() => verifySignature(bytes, signaturePacket(bytes, invalid), publicPacket()));
  }
  assert.throws(() =>
    verifySignature(bytes, signaturePacket(bytes, 'ED', Buffer.alloc(8)), publicPacket())
  );
});

test('rejects changed trusted comments and invalid global signatures', () => {
  const bytes = Buffer.from('synthetic installer');
  const text = Buffer.from(signaturePacket(bytes), 'base64').toString('utf8');
  assert.throws(() =>
    verifySignature(bytes, base64(text.replace('timestamp:1', 'timestamp:2')), publicPacket())
  );
  const lines = text.trimEnd().split('\n');
  lines[3] = base64(Buffer.alloc(64));
  assert.throws(() => verifySignature(bytes, base64(lines.join('\n')), publicPacket()));
});

// Each row describes the native Tauri output and the client's lookup key.
const targets = {
  'x86_64-apple-darwin': [
    ['macos', 'Lumen.app.tar.gz', 'darwin-x86_64-app', 'Lumen_1.2.3_x86_64.app.tar.gz'],
    ['dmg', 'Lumen_1.2.3_x64.dmg'],
  ],
  'aarch64-apple-darwin': [
    ['macos', 'Lumen.app.tar.gz', 'darwin-aarch64-app', 'Lumen_1.2.3_aarch64.app.tar.gz'],
    ['dmg', 'Lumen_1.2.3_aarch64.dmg'],
  ],
  'x86_64-unknown-linux-gnu': [
    ['appimage', 'Lumen_1.2.3_amd64.AppImage', 'linux-x86_64-appimage'],
    ['deb', 'Lumen_1.2.3_amd64.deb', 'linux-x86_64-deb'],
    ['rpm', 'Lumen-1.2.3-1.x86_64.rpm', 'linux-x86_64-rpm'],
  ],
  'aarch64-unknown-linux-gnu': [
    ['appimage', 'Lumen_1.2.3_aarch64.AppImage', 'linux-aarch64-appimage'],
    ['deb', 'Lumen_1.2.3_arm64.deb', 'linux-aarch64-deb'],
    ['rpm', 'Lumen-1.2.3-1.aarch64.rpm', 'linux-aarch64-rpm'],
  ],
  'x86_64-pc-windows-msvc': [
    ['nsis', 'Lumen_1.2.3_x64-setup.exe', 'windows-x86_64-nsis'],
    ['msi', 'Lumen_1.2.3_x64_en-US.msi', 'windows-x86_64-msi'],
  ],
  'aarch64-pc-windows-msvc': [
    ['nsis', 'Lumen_1.2.3_arm64-setup.exe', 'windows-aarch64-nsis'],
    ['msi', 'Lumen_1.2.3_arm64_en-US.msi', 'windows-aarch64-msi'],
  ],
};

test('stages six native targets and verifies every payload selected by the manifest', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'lumen-release-test-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const dist = join(root, 'dist');
  const expected = {};
  for (const [target, rows] of Object.entries(targets)) {
    const bundle = join(root, target);
    for (const [format, filename] of rows) {
      mkdirSync(join(bundle, format), { recursive: true });
      writeFileSync(join(bundle, format, filename), `${target} ${format}`);
    }
    stage(target, bundle, dist, version);
    for (const [format, filename, key, stagedName = filename] of rows) {
      const bytes = readFileSync(join(dist, stagedName));
      assert.equal(bytes.toString(), `${target} ${format}`);
      if (!key) continue;
      const signature = signaturePacket(bytes);
      writeFileSync(join(dist, `${stagedName}.sig`), signature);
      expected[key] = {
        signature,
        url: `https://github.com/${repo}/releases/download/v${version}/${stagedName}`,
      };
    }
  }
  assert.equal(Object.keys(expected).length, 12);
  assert.deepEqual(manifest(dist, version, repo, publicPacket()), { version, platforms: expected });

  for (const rows of Object.values(targets)) {
    for (const [format, filename, key] of rows) {
      if (format === 'msi') {
        rmSync(join(dist, filename));
        rmSync(join(dist, `${filename}.sig`));
        delete expected[key];
      }
    }
  }
  assert.throws(() => manifest(dist, version, repo, publicPacket()));
  assert.deepEqual(manifest(dist, version, repo, publicPacket(), false), {
    version,
    platforms: expected,
  });

  for (const changed of ['Lumen_1.2.3_x64-setup.exe', 'Lumen-1.2.3-1.x86_64.rpm']) {
    const original = readFileSync(join(dist, changed));
    writeFileSync(join(dist, changed), 'changed after signing');
    assert.throws(() => manifest(dist, version, repo, publicPacket(), false));
    writeFileSync(join(dist, changed), original);
  }
});
