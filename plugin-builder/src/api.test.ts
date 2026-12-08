import { describe, it, expect, vi, beforeEach } from 'vitest';
import {
  fetchPluginInfo,
  fetchFixtures,
  invokeHook,
  pollVersion,
  triggerBuild,
  generatePreview,
} from './api.ts';

describe('plugin-builder api', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
  });

  it('fetchPluginInfo parses successful response', async () => {
    const mockInfo = {
      manifest: { name: 'test-plugin', version: '1.0.0' },
      entrypoint: 'plugin.wasm',
      wasm_exists: true,
      wasm_size_bytes: 1024,
      exports: ['on_before_save'],
      updated_at: 100,
    };
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => mockInfo,
    });
    vi.stubGlobal('fetch', mockFetch);

    const info = await fetchPluginInfo();
    expect(info.manifest.name).toBe('test-plugin');
    expect(info.exports).toContain('on_before_save');
    expect(mockFetch).toHaveBeenCalledWith('/__dev/api/plugin');
  });

  it('fetchFixtures retrieves fixture presets', async () => {
    const mockFixtures = {
      'on-before-save': { title: 'Hello' },
    };
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => mockFixtures,
    });
    vi.stubGlobal('fetch', mockFetch);

    const fixtures = await fetchFixtures();
    expect(fixtures['on-before-save']).toEqual({ title: 'Hello' });
    expect(mockFetch).toHaveBeenCalledWith('/__dev/api/fixtures');
  });

  it('invokeHook sends WRITE_HEADER and json payload', async () => {
    const mockResponse = {
      success: true,
      output: { title: 'Transformed' },
      fuel_consumed: 1200,
      duration_ms: 1.5,
      logs: [],
      kv_mutations: {},
      http_requests: [],
    };
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => mockResponse,
    });
    vi.stubGlobal('fetch', mockFetch);

    const res = await invokeHook({
      hook: 'on-before-save',
      input: { title: 'Input' },
    });

    expect(res.success).toBe(true);
    expect(res.fuel_consumed).toBe(1200);
    expect(mockFetch).toHaveBeenCalledWith('/__dev/api/invoke', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'x-aegis-dev': '1',
      },
      body: JSON.stringify({ hook: 'on-before-save', input: { title: 'Input' } }),
    });
  });

  it('pollVersion calls with since query param', async () => {
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => ({ version: 12345 }),
    });
    vi.stubGlobal('fetch', mockFetch);

    const v = await pollVersion(100);
    expect(v).toBe(12345);
    expect(mockFetch).toHaveBeenCalledWith('/__dev/version?since=100');
  });

  it.each([
    ['node build.mjs', null, true, null, '$ node build.mjs'],
    ['node build.mjs', 'syntax error', false, 'syntax error', '$ node build.mjs'],
    [null, null, false, 'No build command was found for this plugin', ''],
  ])(
    'triggerBuild reads the build status (command %s, error %s)',
    async (command, lastError, success, error, output) => {
      const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
        ok: true,
        json: async () => ({
          is_building: false,
          last_error: lastError,
          last_built_at: 1,
          command,
        }),
      });
      vi.stubGlobal('fetch', mockFetch);

      const res = await triggerBuild();
      expect(res).toMatchObject({ success, error, output });
      expect(mockFetch).toHaveBeenCalledWith('/__dev/api/build', {
        method: 'POST',
        headers: {
          'x-aegis-dev': '1',
        },
      });
    },
  );

  it('generatePreview posts hook and output to preview API', async () => {
    const mockResponse = {
      html: '<!DOCTYPE html><html><body><h1>Preview</h1></body></html>',
    };
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => mockResponse,
    });
    vi.stubGlobal('fetch', mockFetch);

    const html = await generatePreview('on-render-page', { items: [] });
    expect(html).toContain('<h1>Preview</h1>');
    expect(mockFetch).toHaveBeenCalledWith('/__dev/api/preview', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'x-aegis-dev': '1',
      },
      body: JSON.stringify({ hook: 'on-render-page', output: { items: [] } }),
    });
  });

  it('generatePreview supports render-blocks hook output preview', async () => {
    const mockResponse = {
      html: '<div class="rendered-blocks"><div class="block-item"><aside class="my-note">Note</aside></div></div>',
    };
    const mockFetch = vi.fn<(...args: unknown[]) => Promise<unknown>>().mockResolvedValue({
      ok: true,
      json: async () => mockResponse,
    });
    vi.stubGlobal('fetch', mockFetch);

    const blockOutput = { html: ['<aside class="my-note">Note</aside>'] };
    const html = await generatePreview('render-blocks', blockOutput);
    expect(html).toContain('rendered-blocks');
    expect(html).toContain('my-note');
    expect(mockFetch).toHaveBeenCalledWith('/__dev/api/preview', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'x-aegis-dev': '1',
      },
      body: JSON.stringify({ hook: 'render-blocks', output: blockOutput }),
    });
  });

  it.each([
    ['fetchPluginInfo', () => fetchPluginInfo(), 'Failed to fetch plugin info: Server Error'],
    ['fetchFixtures', () => fetchFixtures(), 'Failed to fetch fixtures: Server Error'],
    ['pollVersion', () => pollVersion(), 'Failed to poll version: 500'],
    ['invokeHook', () => invokeHook({ hook: 'h', input: {} }), 'Failed to invoke hook: 500 - trap'],
    ['triggerBuild', () => triggerBuild(), 'Failed to trigger build: 500 - trap'],
    ['generatePreview', () => generatePreview('h', {}), 'Failed to generate preview: 500 - trap'],
  ])('%s reports a failed request', async (_name, call, message) => {
    vi.stubGlobal(
      'fetch',
      vi
        .fn<() => Promise<Response>>()
        .mockResolvedValue(new Response('trap', { status: 500, statusText: 'Server Error' })),
    );
    await expect(call()).rejects.toThrow(message);
  });
});
