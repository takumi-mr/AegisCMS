// The plugin the E2E dev server serves: the Rust template (its manifest and committed plugin.wasm)
// copied under target/, so the tests can change it freely; `resetPlugin()` puts the original back
// before each test.
import { copyFileSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const TEMPLATE_DIR = join(ROOT, 'sdk', 'templates', 'rust');
export const PLUGIN_DIR = join(ROOT, 'target', 'e2e-plugins', 'e2e-plugin');
export const DEV_SERVER_PORT = 18091;
export const BUILDER_PORT = 15175;

/** Creating this file makes the build fail */
export const BUILD_FAILS = join(PLUGIN_DIR, 'build-fails');

// Stands in for compiling the plugin, so the tests need no Wasm toolchain
export const BUILD_COMMAND = 'node build.mjs';
const BUILD_SCRIPT = `import { existsSync } from 'node:fs';
if (existsSync('build-fails')) {
  console.error('E2E-BUILD-ERROR');
  process.exit(1);
}
console.log('E2E-BUILD-OUTPUT');
`;

export function resetPlugin() {
  mkdirSync(PLUGIN_DIR, { recursive: true });
  for (const file of ['plugin.manifest.json', 'plugin.wasm']) {
    copyFileSync(join(TEMPLATE_DIR, file), join(PLUGIN_DIR, file));
  }
  writeFileSync(join(PLUGIN_DIR, 'build.mjs'), BUILD_SCRIPT);
  rmSync(BUILD_FAILS, { force: true });
}
