import { spawn } from 'node:child_process';
import { pathToFileURL } from 'node:url';

/** Keep build/signing/toolchain variables; remove managed accounts and vendor secrets. */
export function personalEnvironment(source) {
  if (source.LUMEN_TEST_REPLAY || source.LUMEN_TEST_DATA_DIR) {
    throw new Error(
      'Personal builds cannot run the managed replay harness. Use the documented isolated replay build.'
    );
  }
  const env = { ...source };
  for (const key of Object.keys(env)) {
    if (
      /^(?:VITE_)?LUMEN_(?:API_|ENTITLEMENT_|SUPABASE_|CLOUD_|PADDLE_|TEST_API_|SONIOX_|SPEECHMATICS_|ELEVENLABS_|ASSEMBLYAI_|META_|GLADIA_)/i.test(
        key
      )
    ) {
      delete env[key];
    }
  }
  env.LUMEN_PERSONAL_BUILD = '1';
  env.LUMEN_MANAGED_RELEASE = '0';
  env.VITE_LUMEN_MANAGED_RELEASE = 'false';
  return env;
}

export function personalArguments(args) {
  const [mode = 'dev', ...extra] = args;
  if (!['dev', 'build', 'frontend'].includes(mode)) {
    throw new Error('Usage: pnpm desktop:personal [dev|build|frontend] [Tauri/Vite options]');
  }
  return [
    '--filter',
    '@lumen/desktop',
    ...(mode === 'frontend' ? ['dev:frontend'] : ['exec', 'tauri', mode]),
    ...extra,
  ];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (!process.env.npm_execpath)
      throw new Error('Run this command through pnpm desktop:personal.');
    const child = spawn(
      process.execPath,
      [process.env.npm_execpath, ...personalArguments(process.argv.slice(2))],
      {
        env: personalEnvironment(process.env),
        stdio: 'inherit',
      }
    );
    child.on('error', () => {
      console.error('Could not start the personal desktop command.');
      process.exitCode = 1;
    });
    child.on('exit', (code) => {
      process.exitCode = code ?? 1;
    });
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
