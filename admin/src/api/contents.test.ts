import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { aegisApi } from './client';

// The content list calls of the client: what is asked of the server, and what it gives back
const fetchMock = vi.fn<typeof fetch>();

const makeCategoryItem = (n: number) => ({ id: `c${n}`, title: `C${n}`, slug: `c${n}` });

const respond = (status: number, body?: unknown) =>
  new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const urls = () => fetchMock.mock.calls.map(([url]) => String(url));

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('content summaries', () => {
  it('asks for the summary view with only the search words and filters given', async () => {
    fetchMock.mockImplementation(async () =>
      respond(200, {
        contents: [{ id: 'a1', title: 'A', slug: 'a', excerpt: 'About A' }],
        total: 41,
        limit: 20,
        offset: 20,
      })
    );
    const page = await aegisApi.listContentSummaries('article', {
      q: 'rust guide',
      category: 'none',
      status: '',
      limit: 20,
      offset: 20,
    });
    expect(page).toMatchObject({ total: 41, limit: 20, offset: 20 });
    expect(page.items.map((item) => item.id)).toEqual(['a1']);

    const query = new URL(urls()[0], 'http://localhost').searchParams;
    expect(Object.fromEntries(query)).toEqual({
      q: 'rust guide',
      category: 'none',
      limit: '20',
      offset: '20',
      view: 'summary',
    });
    expect(urls()[0]).toMatch(/\/api\/v1\/contents\/article\?/);
  });

  it('never fetches the blocks or the rendered HTML of every item', async () => {
    fetchMock.mockImplementation(async () => respond(200, { contents: [], total: 0 }));
    await aegisApi.listContentSummaries('page');
    await aegisApi.getAllContentSummaries('category');
    for (const url of urls()) {
      expect(new URL(url, 'http://localhost').searchParams.get('view')).toBe('summary');
    }
  });

  it('reads every page of a small list (the categories)', async () => {
    fetchMock.mockImplementation(async (url) => {
      const offset = Number(new URL(String(url), 'http://localhost').searchParams.get('offset'));
      const all = Array.from({ length: 501 }, (_, n) => makeCategoryItem(n));
      return respond(200, { contents: all.slice(offset, offset + 500), total: 501 });
    });
    const items = await aegisApi.getAllContentSummaries('category');
    expect(items).toHaveLength(501);
    expect(
      urls().map((url) => new URL(url, 'http://localhost').searchParams.get('offset'))
    ).toEqual(['0', '500']);
  });

  it('supports keyset pagination with cursor_created_at and cursor_id', async () => {
    fetchMock.mockImplementation(async () =>
      respond(200, {
        contents: [{ id: 'a2', title: 'A2', slug: 'a2', created_at: '2026-10-22T00:00:02Z' }],
        total: 41,
        limit: 20,
        offset: 0,
        next_cursor_created_at: '2026-10-22T00:00:02Z',
        next_cursor_id: 'a2',
      })
    );
    const page = await aegisApi.listContentSummaries('article', {
      limit: 20,
      cursor_created_at: '2026-10-22T00:00:04Z',
      cursor_id: 'a4',
    });
    expect(page.next_cursor_created_at).toBe('2026-10-22T00:00:02Z');
    expect(page.next_cursor_id).toBe('a2');
    const query = new URL(urls()[0], 'http://localhost').searchParams;
    expect(query.get('cursor_created_at')).toBe('2026-10-22T00:00:04Z');
    expect(query.get('cursor_id')).toBe('a4');
  });
});

describe('translations', () => {
  it('lists the translations of a source and creates one for a language', async () => {
    fetchMock.mockImplementation(async (_url, init) =>
      init?.method === 'POST'
        ? respond(201, { id: 't1', locale: 'en', source_id: 's 1' })
        : respond(200, [{ id: 't1', locale: 'en' }])
    );
    expect(await aegisApi.listTranslations('article', 's 1')).toHaveLength(1);
    const created = await aegisApi.createTranslation('article', 's 1', 'en');
    expect(created.id).toBe('t1');
    expect(urls().map((url) => new URL(url, 'http://localhost').pathname)).toEqual([
      '/api/v1/contents/article/s%201/translations',
      '/api/v1/contents/article/s%201/translations',
    ]);
    expect(JSON.parse(String(fetchMock.mock.calls[1][1]?.body))).toEqual({ locale: 'en' });
  });

  it('queues an automatic translation and lists the waiting jobs', async () => {
    fetchMock.mockImplementation(async (_url, init) =>
      respond(init?.method === 'POST' ? 202 : 200, [{ locale: 'en', status: 'pending' }])
    );
    expect(await aegisApi.requestTranslation('article', 's 1', ['en'])).toHaveLength(1);
    expect(await aegisApi.listTranslationJobs('article', 's 1')).toHaveLength(1);
    expect(urls().map((url) => new URL(url, 'http://localhost').pathname)).toEqual([
      '/api/v1/contents/article/s%201/translate',
      '/api/v1/contents/article/s%201/translate',
    ]);
    expect(JSON.parse(String(fetchMock.mock.calls[0][1]?.body))).toEqual({ locales: ['en'] });
  });

  it('reads the languages of the site', async () => {
    fetchMock.mockImplementation(async () =>
      respond(200, { enabled: true, default_locale: 'ja', locales: ['en'] })
    );
    expect((await aegisApi.getI18nInfo()).locales).toEqual(['en']);
    expect(new URL(urls()[0], 'http://localhost').pathname).toBe('/api/v1/i18n');
  });
});
