import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, ApiError, filePath, WRITE_HEADER } from './api.ts';

const respond = (response: () => Response) => {
  const fetch = vi.fn<(url: string, init: RequestInit) => Promise<Response>>(async () =>
    response()
  );
  vi.stubGlobal('fetch', fetch);
  return fetch;
};

const json =
  (body: unknown, status = 200) =>
  () =>
    new Response(JSON.stringify(body), { status });

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('theme-builder api', () => {
  it('encodes each segment of a file path', () => {
    expect(filePath('templates/a b#.html')).toBe('/__dev/api/files/templates/a%20b%23.html');
  });

  it('reads without the write header', async () => {
    const fetch = respond(json({ version: 3 }));
    await api.theme();
    await api.files();
    await api.readFile('theme.json');
    await api.check();
    await api.packageValidate();
    await api.version();
    await api.version(3);
    expect(fetch.mock.calls.map(([url]) => url)).toEqual([
      '/__dev/api/theme',
      '/__dev/api/files',
      '/__dev/api/files/theme.json',
      '/__dev/api/check',
      '/__dev/api/package/validate',
      '/__dev/version',
      '/__dev/version?since=3',
    ]);
    for (const [, init] of fetch.mock.calls) expect(init.headers).toEqual({});
  });

  it('sends the write header with every change', async () => {
    const fetch = respond(() => new Response(null, { status: 204 }));
    await api.writeFile('a.css', 'body {}');
    await api.deleteFile('a.css');
    await api.renameFile('a.css', 'b.css');
    await api.render({} as never);
    await api.packageSign({ generate_key: true });
    expect(fetch.mock.calls.map(([url, init]) => [init.method, url, init.body])).toEqual([
      ['PUT', '/__dev/api/files/a.css', '{"content":"body {}"}'],
      ['DELETE', '/__dev/api/files/a.css', undefined],
      ['POST', '/__dev/api/rename', '{"from":"a.css","to":"b.css"}'],
      ['POST', '/__dev/api/render', '{}'],
      ['POST', '/__dev/api/package/sign', '{"generate_key":true}'],
    ]);
    for (const [, init] of fetch.mock.calls) {
      expect(init.headers).toMatchObject({ [WRITE_HEADER]: '1' });
    }
  });

  it('reports the reason the server gives, or the status line', async () => {
    respond(json({ error: 'The theme is read-only' }, 403));
    const refused = await api.theme().catch((err: unknown) => err);
    expect(refused).toBeInstanceOf(ApiError);
    expect(refused).toMatchObject({ status: 403, message: 'The theme is read-only' });

    respond(() => new Response('<html>', { status: 502, statusText: 'Bad Gateway' }));
    await expect(api.theme()).rejects.toMatchObject({ message: '502 Bad Gateway' });
  });
});
