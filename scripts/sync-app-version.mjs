#!/usr/bin/env node
/**
 * Keeps the shipped app version aligned across:
 *   apps/desktop/package.json (canonical)
 *   package.json (repo root)
 *   apps/desktop/src-tauri/Cargo.toml  ([package] version)
 *   apps/desktop/src-tauri/tauri.conf.json ("version")
 *
 * Usage:
 *   node scripts/sync-app-version.mjs
 *       Write Cargo + Tauri + root package.json from apps/desktop/package.json.
 *   node scripts/sync-app-version.mjs --set 1.2.3
 *       Set all of the above to 1.2.3 (use before tagging a release).
 *   node scripts/sync-app-version.mjs --check
 *       Exit 1 if any file disagrees with apps/desktop/package.json.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(__dirname, '..');

const desktopPkgPath = path.join(root, 'apps/desktop/package.json');
const rootPkgPath = path.join(root, 'package.json');
const cargoPath = path.join(root, 'apps/desktop/src-tauri/Cargo.toml');
const tauriConfPath = path.join(root, 'apps/desktop/src-tauri/tauri.conf.json');

function readJson(p) {
  return JSON.parse(fs.readFileSync(p, 'utf8'));
}

function writeJson(p, obj) {
  fs.writeFileSync(p, `${JSON.stringify(obj, null, 2)}\n`);
}

/** Loose semver / npm tag style (allows prerelease). */
function semverOk(v) {
  return /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$/.test(v);
}

function getCargoPackageVersion() {
  const lines = fs.readFileSync(cargoPath, 'utf8').split('\n');
  let inPackage = false;
  for (const line of lines) {
    const t = line.trim();
    if (t === '[package]') {
      inPackage = true;
      continue;
    }
    if (inPackage && t.startsWith('[')) break;
    if (inPackage) {
      const m = line.match(/^version\s*=\s*"([^"]+)"/);
      if (m) return m[1];
    }
  }
  return null;
}

function setCargoVersion(version) {
  const lines = fs.readFileSync(cargoPath, 'utf8').split('\n');
  let inPackage = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const t = line.trim();
    if (t === '[package]') {
      inPackage = true;
      continue;
    }
    if (inPackage && t.startsWith('[')) break;
    if (inPackage && /^version\s*=/.test(line)) {
      lines[i] = `version = "${version}"`;
      fs.writeFileSync(cargoPath, lines.join('\n'));
      return;
    }
  }
  throw new Error(`Could not find [package] version in ${cargoPath}`);
}

function setTauriConfVersion(version) {
  const j = readJson(tauriConfPath);
  j.version = version;
  writeJson(tauriConfPath, j);
}

function parseArgs() {
  const args = process.argv.slice(2);
  let setVersion = null;
  let check = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--check') check = true;
    if (args[i] === '--set' && args[i + 1]) {
      setVersion = args[++i];
    }
  }
  return { check, setVersion };
}

function main() {
  const { check, setVersion } = parseArgs();

  if (setVersion !== null) {
    if (!semverOk(setVersion)) {
      console.error(`sync-app-version: invalid version "${setVersion}"`);
      process.exit(1);
    }
    const desktopPkg = readJson(desktopPkgPath);
    desktopPkg.version = setVersion;
    writeJson(desktopPkgPath, desktopPkg);

    const rootPkg = readJson(rootPkgPath);
    rootPkg.version = setVersion;
    writeJson(rootPkgPath, rootPkg);

    setCargoVersion(setVersion);
    setTauriConfVersion(setVersion);
    console.log(
      `sync-app-version: set ${setVersion} in desktop package, root package, Cargo.toml, tauri.conf.json`
    );
    return;
  }

  const desktopPkg = readJson(desktopPkgPath);
  const vPkg = desktopPkg.version;

  if (check) {
    const vCargo = getCargoPackageVersion();
    const vTauri = readJson(tauriConfPath).version;
    const vRoot = readJson(rootPkgPath).version;

    const bad = [];
    if (vPkg !== vCargo) {
      bad.push(`apps/desktop/package.json (${vPkg}) vs Cargo.toml (${vCargo ?? 'missing'})`);
    }
    if (vPkg !== vTauri) {
      bad.push(`apps/desktop/package.json (${vPkg}) vs tauri.conf.json (${vTauri})`);
    }
    if (vPkg !== vRoot) {
      bad.push(`apps/desktop/package.json (${vPkg}) vs root package.json (${vRoot})`);
    }

    if (bad.length) {
      console.error(`sync-app-version: version mismatch:\n  - ${bad.join('\n  - ')}`);
      console.error(
        'Fix: run `pnpm sync-version` or `node scripts/sync-app-version.mjs --set x.y.z`'
      );
      process.exit(1);
    }
    console.log(`sync-app-version: OK (${vPkg})`);
    return;
  }

  setCargoVersion(vPkg);
  setTauriConfVersion(vPkg);
  const rootPkg = readJson(rootPkgPath);
  if (rootPkg.version !== vPkg) {
    rootPkg.version = vPkg;
    writeJson(rootPkgPath, rootPkg);
  }
  console.log(`sync-app-version: synced Cargo.toml, tauri.conf.json, root package.json → ${vPkg}`);
}

main();
