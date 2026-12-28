import { createHash, createPublicKey, verify } from 'node:crypto';
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const formats = {
  'apple-darwin': [
    ['dmg', '.dmg'],
    ['macos', '.app.tar.gz'],
  ],
  'unknown-linux-gnu': [
    ['deb', '.deb'],
    ['rpm', '.rpm'],
    ['appimage', '.AppImage'],
  ],
  'pc-windows-msvc': [
    ['nsis', '-setup.exe'],
    ['msi', '.msi'],
  ],
};

export function stage(target, bundleRoot, destination, version) {
  const [, arch, platform] = /^(aarch64|x86_64)-(.+)$/.exec(target) ?? [];
  if (!formats[platform]) throw new Error(`Unknown target: ${target}`);
  mkdirSync(destination, { recursive: true });
  for (const [directory, suffix] of formats[platform]) {
    const source = join(bundleRoot, directory);
    const files = readdirSync(source).filter((file) => file.endsWith(suffix));
    if (files.length !== 1) throw new Error(`Expected one ${suffix} in ${source}`);
    const [file] = files;
    const name = suffix === '.app.tar.gz' ? `Lumen_${version}_${arch}.app.tar.gz` : file;
    copyFileSync(join(source, file), join(destination, name));
  }
}

export function verifySignature(bytes, signature, publicKey) {
  const packet = (value) => Buffer.from(value, 'base64').toString('utf8').trim().split(/\r?\n/);
  const [, encodedKey] = packet(publicKey);
  const [, encodedSig, comment, globalSig] = packet(signature);
  const keyBytes = Buffer.from(encodedKey, 'base64');
  const sigBytes = Buffer.from(encodedSig, 'base64');
  if (
    keyBytes.length !== 42 ||
    !['Ed', 'ED'].includes(keyBytes.toString('latin1', 0, 2)) ||
    sigBytes.length !== 74 ||
    !keyBytes.subarray(2, 10).equals(sigBytes.subarray(2, 10)) ||
    !comment?.startsWith('trusted comment: ') ||
    !globalSig
  )
    throw new Error('Invalid signature packet');
  const key = createPublicKey({
    format: 'der',
    type: 'spki',
    key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), keyBytes.subarray(10)]),
  });
  const sig = sigBytes.subarray(10);
  const algorithm = sigBytes.toString('latin1', 0, 2);
  if (!['ED', 'Ed'].includes(algorithm)) throw new Error('Unsupported signature algorithm');
  const message = algorithm === 'ED' ? createHash('blake2b512').update(bytes).digest() : bytes;
  const description = Buffer.concat([sig, Buffer.from(comment.slice('trusted comment: '.length))]);
  if (
    !verify(null, message, key, sig) ||
    !verify(null, description, key, Buffer.from(globalSig, 'base64'))
  ) {
    throw new Error('Update signature verification failed');
  }
}

export function manifest(directory, version, repo, publicKey, includeMsi = true) {
  if (!/^\d+\.\d+\.\d+(?:-[\w.-]+)?$/.test(version) || !/^[\w.-]+\/[\w.-]+$/.test(repo))
    throw new Error('Invalid release coordinates');
  const platforms = {};
  for (const [arch, mac, deb, appImage, win] of [
    ['x86_64', 'x86_64', 'amd64', 'amd64', 'x64'],
    ['aarch64', 'aarch64', 'arm64', 'aarch64', 'arm64'],
  ]) {
    for (const [target, suffix] of [
      [`darwin-${arch}-app`, `${mac}.app.tar.gz`],
      [`linux-${arch}-deb`, `${deb}.deb`],
      [`linux-${arch}-rpm`, `Lumen-${version}-1.${arch}.rpm`],
      [`linux-${arch}-appimage`, `${appImage}.AppImage`],
      [`windows-${arch}-nsis`, `${win}-setup.exe`],
      [`windows-${arch}-msi`, `${win}_en-US.msi`],
    ]) {
      if (!includeMsi && target.endsWith('-msi')) continue;
      // RPM names follow that format's own name-version-release.arch pattern.
      const name = suffix.endsWith('.rpm') ? suffix : `Lumen_${version}_${suffix}`;
      const path = join(directory, name);
      const signature = readFileSync(`${path}.sig`, 'utf8').trim();
      verifySignature(readFileSync(path), signature, publicKey);
      platforms[target] = {
        signature,
        url: `https://github.com/${repo}/releases/download/v${version}/${name}`,
      };
    }
  }
  return { version, platforms };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, ...args] = process.argv.slice(2);
  if (command === 'stage') stage(...args);
  else if (command === 'manifest') {
    const [dir, version, repo, mode] = args;
    if (mode && mode !== '--without-msi') throw new Error('Unknown manifest option');
    const config = JSON.parse(
      readFileSync(
        fileURLToPath(new URL('../apps/desktop/src-tauri/tauri.updater.conf.json', import.meta.url))
      )
    );
    writeFileSync(
      join(dir, 'latest.json'),
      `${JSON.stringify(manifest(dir, version, repo, config.plugins.updater.pubkey, !mode), null, 2)}\n`
    );
  } else throw new Error('Expected stage or manifest');
}
