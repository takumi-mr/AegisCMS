import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { expect, type Page, test } from '@playwright/test';

import { BUILD_FAILS, PLUGIN_DIR, resetPlugin } from './fixture.mjs';

const editor = (page: Page) => page.locator('.cm-content').first();
const hookSelect = (page: Page) => page.locator('header select').first();
const run = (page: Page) => page.getByRole('button', { name: /^Run/ });
const tab = (page: Page, name: string | RegExp) => page.getByRole('button', { name });

/** Replaces the text of the input editor */
async function fillEditor(page: Page, value: unknown) {
  await editor(page).click();
  await page.keyboard.press('ControlOrMeta+a');
  // Inserted as one input, so the editor does not add closing brackets
  await page.keyboard.insertText(JSON.stringify(value));
}

test.beforeEach(async ({ page }) => {
  resetPlugin();
  await page.goto('./');
  await expect(page.getByText('Live Sync')).toBeVisible();
  await expect(editor(page)).toContainText('Welcome to AegisCMS');
});

test('shows the plugin and the input for its first hook', async ({ page }) => {
  await expect(page.getByText('aegis-plugin-template')).toBeVisible();
  await expect(hookSelect(page)).toHaveValue('on-before-save');
  await expect(hookSelect(page).locator('option')).toHaveText([
    'on-before-save',
    'transform-content-ast',
  ]);
  await expect(page.getByText('Ready to execute.', { exact: false })).toBeVisible();
});

test('runs a hook and shows what it returned, logged and stored', async ({ page }) => {
  await fillEditor(page, {
    id: 'p1',
    title: '   E2E TITLE   ',
    slug: 'e2e',
    author_id: 'u1',
    blocks_json: '[]',
  });
  await run(page).click();

  await expect(page.getByText('Success', { exact: true })).toBeVisible();
  // The template trims the title
  await expect(page.getByText('"title": "E2E TITLE"')).toBeVisible();

  await tab(page, /^Logs \([1-9]/).click();
  await expect(
    page.getByText("Executing on_before_save hook for post: '   E2E TITLE   '"),
  ).toBeVisible();
  await tab(page, 'KV Changes (1)').click();
  await expect(page.getByText('last_saved_post')).toBeVisible();
});

test('runs with the keyboard and renders the preview of the new hook', async ({ page }) => {
  await hookSelect(page).selectOption('transform-content-ast');
  await expect(editor(page)).toContainText('Getting started');
  await editor(page).click();
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(page.getByText('Success', { exact: true })).toBeVisible();

  await tab(page, 'HTML Preview').click();
  const preview = page.frameLocator('iframe[title="Plugin HTML Preview"]');
  await expect(preview.getByRole('heading', { name: 'Getting started' })).toBeVisible();
  // The footer the plugin appends
  await expect(preview.getByText('Enhanced by AegisCMS Rust Wasm Plugin')).toBeVisible();
});

test('puts the sample input back', async ({ page }) => {
  await fillEditor(page, { title: 'changed' });
  await expect(editor(page)).not.toContainText('Welcome to AegisCMS');
  await page.getByRole('button', { name: 'Fixture' }).click();
  await expect(editor(page)).toContainText('Welcome to AegisCMS');
});

test('reports a hook that cannot run', async ({ page }) => {
  writeFileSync(join(PLUGIN_DIR, 'plugin.wasm'), 'not wasm');
  await run(page).click();
  await expect(page.getByText('Failed', { exact: true })).toBeVisible();
  await expect(page.getByText(/^Error: /)).toBeVisible();
});

test('rebuilds and shows the output, or the error of a failed build', async ({ page }) => {
  await page.getByRole('button', { name: 'Rebuild' }).click();
  await page.getByRole('button', { name: /^Built \(\d+ms\)/ }).click();
  await expect(page.getByText('$ node build.mjs')).toBeVisible();
  await page.getByRole('button', { name: 'Close' }).click();

  writeFileSync(BUILD_FAILS, '');
  await page.getByRole('button', { name: 'Rebuild' }).click();
  await page.getByRole('button', { name: 'Build Failed' }).click();
  await expect(page.getByText('E2E-BUILD-ERROR')).toBeVisible();
  rmSync(BUILD_FAILS);
});

test('follows a change of the manifest without a reload', async ({ page }) => {
  const path = join(PLUGIN_DIR, 'plugin.manifest.json');
  const manifest = JSON.parse(readFileSync(path, 'utf8'));
  writeFileSync(path, JSON.stringify({ ...manifest, version: '9.9.9' }));
  await expect(page.getByText('v9.9.9')).toBeVisible();
});
