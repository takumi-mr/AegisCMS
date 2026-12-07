import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { aegisApi, ApiError, setUnauthorizedHandler } from './client';
import { setSessionToken } from './session';

interface Sent {
  method: string;
  /** Path and query after `/api/v1` */
  path: string;
  headers: Headers;
  body: unknown;
}

let sent: Sent[] = [];

/** Answers every request with `response` and records what was sent */
const respond = (response: () => Response) => {
  sent = [];
  vi.stubGlobal('fetch', async (input: string, init: RequestInit = {}) => {
    sent.push({
      method: init.method ?? 'GET',
      path: input.slice(input.indexOf('/api/v1') + '/api/v1'.length),
      headers: new Headers(init.headers),
      body: typeof init.body === 'string' ? JSON.parse(init.body) : init.body,
    });
    return response();
  });
};

const json =
  (body: unknown, status = 200) =>
  () =>
    new Response(JSON.stringify(body), { status });

beforeEach(() => {
  setSessionToken('ses_test');
  respond(json({}));
});

afterEach(() => {
  setSessionToken('');
  setUnauthorizedHandler(null);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

type Case = [
  name: string,
  call: () => Promise<unknown>,
  method: string,
  path: string,
  body?: unknown,
];

// Ids with `/`, `?` and spaces must stay one path segment
const id = 'a/b ?';
const escaped = 'a%2Fb%20%3F';

const forumCategory = {
  name: 'General',
  slug: 'general',
  description: '',
  position: 1,
  visibility: 'public' as const,
};

const cases: Case[] = [
  ['logout', () => aegisApi.logout(), 'DELETE', '/auth/session'],
  [
    'updateContent',
    () => aegisApi.updateContent('article', id, { title: 'T' }),
    'PUT',
    `/contents/article/${escaped}`,
    { title: 'T' },
  ],
  [
    'listContentVersions',
    () => aegisApi.listContentVersions('article', id),
    'GET',
    `/contents/article/${escaped}/versions`,
  ],
  [
    'getContentVersion',
    () => aegisApi.getContentVersion('article', id, 3),
    'GET',
    `/contents/article/${escaped}/versions/3`,
  ],
  [
    'restoreContentVersion',
    () => aegisApi.restoreContentVersion('article', id, 3),
    'POST',
    `/contents/article/${escaped}/versions/3/restore`,
  ],
  [
    'deleteContent',
    () => aegisApi.deleteContent('article', id),
    'DELETE',
    `/contents/article/${escaped}`,
  ],
  [
    'deleteVariant',
    () => aegisApi.deleteVariant('product', id, 'v1'),
    'DELETE',
    `/contents/product/${escaped}/variants/v1`,
  ],
  [
    'deleteVariantTranslation',
    () => aegisApi.deleteVariantTranslation('product', 'p1', id, 'ja'),
    'DELETE',
    `/contents/product/p1/variants/${escaped}/translations/ja`,
  ],
  [
    'getContentCommentsOpen',
    () => aegisApi.getContentCommentsOpen('article', id),
    'GET',
    `/contents/article/${escaped}/comments/state`,
  ],
  [
    'listTagTranslations',
    () => aegisApi.listTagTranslations(id),
    'GET',
    `/tags/${escaped}/translations`,
  ],
  [
    'saveTagTranslation',
    () => aegisApi.saveTagTranslation(id, 'ja', { name: 'タグ' }),
    'PUT',
    `/tags/${escaped}/translations/ja`,
    { name: 'タグ' },
  ],
  [
    'deleteTagTranslation',
    () => aegisApi.deleteTagTranslation(id, 'ja'),
    'DELETE',
    `/tags/${escaped}/translations/ja`,
  ],
  [
    'setContentTags',
    () => aegisApi.setContentTags('article', id, ['t1']),
    'PUT',
    `/contents/article/${escaped}/tags`,
    { tag_ids: ['t1'] },
  ],
  [
    'bulkContactMessages',
    () => aegisApi.bulkContactMessages(['m1'], 'delete'),
    'POST',
    '/contact/messages/bulk',
  ],
  [
    'deleteContactMessage',
    () => aegisApi.deleteContactMessage(id),
    'DELETE',
    `/contact/messages/${escaped}`,
  ],
  ['getOrder', () => aegisApi.getOrder(id), 'GET', `/orders/${escaped}`],
  ['listBlocks', () => aegisApi.listBlocks(), 'GET', '/blocks'],
  ['listWidgets', () => aegisApi.listWidgets(), 'GET', '/widgets'],
  ['getUser', () => aegisApi.getUser(id), 'GET', `/users/${escaped}`],
  ['deleteAvatar', () => aegisApi.deleteAvatar(id), 'DELETE', `/users/${escaped}/avatar`],
  ['getActiveTheme', () => aegisApi.getActiveTheme(), 'GET', '/themes/active'],
  [
    'getPluginSettings',
    () => aegisApi.getPluginSettings(id),
    'GET',
    `/plugins/${escaped}/settings`,
  ],
  [
    'createForumCategory',
    () => aegisApi.createForumCategory(forumCategory),
    'POST',
    '/forum/categories',
    forumCategory,
  ],
  [
    'updateForumCategory',
    () => aegisApi.updateForumCategory(id, forumCategory),
    'PUT',
    `/forum/categories/${escaped}`,
    forumCategory,
  ],
  [
    'deleteForumCategory',
    () => aegisApi.deleteForumCategory(id),
    'DELETE',
    `/forum/categories/${escaped}`,
  ],
  [
    'lockForumThread',
    () => aegisApi.lockForumThread(id, true),
    'POST',
    `/forum/threads/${escaped}/lock`,
    { locked: true },
  ],
  [
    'moderateForumThread',
    () => aegisApi.moderateForumThread(id, 'spam'),
    'PATCH',
    `/forum/threads/${escaped}/status`,
    { status: 'spam' },
  ],
  [
    'deleteForumThread',
    () => aegisApi.deleteForumThread(id),
    'DELETE',
    `/forum/threads/${escaped}`,
  ],
  [
    'moderateForumPost',
    () => aegisApi.moderateForumPost(id, 'approved'),
    'PATCH',
    `/forum/posts/${escaped}/status`,
    { status: 'approved' },
  ],
  ['deleteForumPost', () => aegisApi.deleteForumPost(id), 'DELETE', `/forum/posts/${escaped}`],
  ['getForumSettings', () => aegisApi.getForumSettings(), 'GET', '/forum/settings'],
  [
    'resolveForumReport',
    () => aegisApi.resolveForumReport(id, 'dismissed'),
    'PATCH',
    `/forum/reports/${escaped}`,
    { status: 'dismissed' },
  ],
  ['triggerBrokenLinksScan', () => aegisApi.triggerBrokenLinksScan(), 'POST', '/broken-links/scan'],
];

describe('API requests', () => {
  it.each(cases)('%s', async (_name, call, method, path, body) => {
    await call();
    expect(sent).toHaveLength(1);
    expect(sent[0].headers.get('Authorization')).toBe('Bearer ses_test');
    const checked = body === undefined ? undefined : sent[0].body;
    expect([sent[0].method, sent[0].path, checked]).toEqual([method, path, body]);
  });

  it('sends files as form data', async () => {
    const file = new File(['x'], 'a.png', { type: 'image/png' });
    await aegisApi.uploadFile(file);
    await aegisApi.uploadAvatar('ada', file);
    await aegisApi.installTheme(file);
    await aegisApi.installPlugin(file);
    expect(sent.map((s) => [s.method, s.path])).toEqual([
      ['POST', '/storage/upload'],
      ['PUT', '/users/ada/avatar'],
      ['POST', '/themes/install'],
      ['POST', '/plugins/install'],
    ]);
    for (const request of sent) expect(request.body).toBeInstanceOf(FormData);
  });

  it('adds only the report filters that are set', async () => {
    respond(json({ reports: [] }));
    await aegisApi.listForumReports();
    await aegisApi.listForumReports({ status: 'open', limit: 5 });
    expect(sent.map((s) => s.path)).toEqual([
      '/forum/reports',
      '/forum/reports?status=open&limit=5',
    ]);
  });
});

describe('signing in and registering', () => {
  const anonymous: [string, () => Promise<unknown>, string][] = [
    ['login', () => aegisApi.login('ada', 'pw'), '/auth/session'],
    ['verify2fa', () => aegisApi.verify2fa('ch', '123456'), '/auth/session/verify-2fa'],
    [
      'register',
      () => aegisApi.register({ username: 'a', email: 'a@example.com', password: 'p' }),
      '/auth/registration',
    ],
    ['verifyRegistration', () => aegisApi.verifyRegistration('t'), '/auth/registration/verify'],
    ['requestPasswordReset', () => aegisApi.requestPasswordReset('a@b'), '/auth/password-reset'],
    [
      'confirmPasswordReset',
      () => aegisApi.confirmPasswordReset('t', 'p'),
      '/auth/password-reset/confirm',
    ],
    [
      'acceptInvitation',
      () => aegisApi.acceptInvitation({ token: 't', username: 'a', password: 'p' }),
      '/auth/invitations/accept',
    ],
    ['runSetup', () => aegisApi.runSetup({ username: 'a', password: 'p' } as never), '/setup'],
  ];

  it.each(anonymous)('%s posts without a session token', async (_name, call, path) => {
    setSessionToken('');
    await call();
    expect(sent[0]).toMatchObject({ method: 'POST', path });
    expect(sent[0].headers.get('Authorization')).toBeNull();
  });

  it.each(anonymous)('%s reports the reason the server gives', async (_name, call) => {
    respond(json({ error: 'refused', retry_after_secs: 30 }, 429));
    await expect(call()).rejects.toMatchObject({ status: 429, message: 'refused' });
  });

  it.each(anonymous)('%s has a message when the answer is not JSON', async (_name, call) => {
    respond(() => new Response('<html>', { status: 502 }));
    const error = await call().catch((err: unknown) => err);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).message).not.toBe('');
  });

  it('keeps how long to wait after too many attempts', async () => {
    respond(json({ error: 'slow down', retry_after_secs: 30 }, 429));
    await expect(aegisApi.login('a', 'b')).rejects.toMatchObject({ retryAfterSecs: 30 });
  });

  it('has no session without a token, or when the token is refused', async () => {
    setSessionToken('');
    expect(await aegisApi.getCurrentSession()).toBeNull();
    expect(sent).toHaveLength(0);

    setSessionToken('ses_old');
    respond(json({}, 401));
    expect(await aegisApi.getCurrentSession()).toBeNull();

    respond(json({}, 500));
    await expect(aegisApi.getCurrentSession()).rejects.toMatchObject({ status: 500 });
  });
});

describe('failures', () => {
  // Requests that do not go through the shared helper handle 401 on their own
  const authenticated: [string, () => Promise<unknown>][] = [
    ['getOrder', () => aegisApi.getOrder('o1')],
    ['deleteContent', () => aegisApi.deleteContent('article', 'a1')],
    ['deleteTagTranslation', () => aegisApi.deleteTagTranslation('t1', 'ja')],
    ['deleteStorageObject', () => aegisApi.deleteStorageObject('a.png')],
    ['exportNewsletterSubscribers', () => aegisApi.exportNewsletterSubscribers()],
    ['downloadAnalyticsCsv', () => aegisApi.downloadAnalyticsCsv({ from: 'a', to: 'b' })],
    ['downloadContactAttachment', () => aegisApi.downloadContactAttachment('m', 'f', 'x')],
  ];

  it.each(authenticated)('%s returns to the login screen on 401', async (_name, call) => {
    const onUnauthorized = vi.fn<() => void>();
    setUnauthorizedHandler(onUnauthorized);
    respond(json({ error: 'expired' }, 401));
    await expect(call()).rejects.toMatchObject({ status: 401, message: 'expired' });
    expect(onUnauthorized).toHaveBeenCalledOnce();
  });

  it('treats a translation that is already gone as deleted', async () => {
    respond(json({}, 404));
    await expect(aegisApi.deleteTagTranslation('t1', 'ja')).resolves.toBeUndefined();
  });

  it('reports a health check failure', async () => {
    respond(json({}, 503));
    await expect(aegisApi.checkHealth()).rejects.toMatchObject({ status: 503 });
  });
});

/** Stands in for the link the browser clicks to save a file */
const stubDownload = () => {
  const link = { href: '', download: '', click: vi.fn<() => void>() };
  vi.stubGlobal('document', {
    createElement: () => link,
    body: { appendChild: vi.fn<() => void>(), removeChild: vi.fn<() => void>() },
  });
  vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:x');
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
  return link;
};

describe('files', () => {
  it('returns the references instead of deleting a file that is in use', async () => {
    const references = [{ content_type: 'article', id: 'a1' }];
    respond(json({ error: 'in use', references }, 409));
    expect(await aegisApi.deleteStorageObject('dir/a b.png')).toEqual({
      deleted: false,
      references,
    });
    expect(sent[0].path).toBe('/storage/objects/dir/a%20b.png');

    respond(() => new Response(null, { status: 204 }));
    expect(await aegisApi.deleteStorageObject('a.png', true)).toEqual({
      deleted: true,
      references: [],
    });
    expect(sent[0].path).toBe('/storage/objects/a.png?force=true');
  });

  it('saves the analytics CSV under the name the server gives', async () => {
    const link = stubDownload();
    respond(
      () =>
        new Response('a,b', {
          headers: { 'content-disposition': 'attachment; filename="stats.csv"' },
        })
    );
    await aegisApi.downloadAnalyticsCsv({ from: '2026-01-01', to: '2026-01-31' });
    expect(sent[0].path).toBe('/analytics/export?from=2026-01-01&to=2026-01-31');
    expect(link.download).toBe('stats.csv');
    expect(link.click).toHaveBeenCalledOnce();
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:x');

    respond(() => new Response('a,b'));
    await aegisApi.downloadAnalyticsCsv({ from: '2026-01-01', to: '2026-01-31' });
    expect(link.download).toBe('analytics-2026-01-01_2026-01-31.csv');
  });

  it('saves a contact form attachment', async () => {
    const link = stubDownload();
    respond(() => new Response('data'));
    await aegisApi.downloadContactAttachment('m/1', 'cv', 'cv.pdf');
    expect(sent[0].path).toBe('/contact/messages/m%2F1/attachments/cv');
    expect(link.download).toBe('cv.pdf');
    expect(link.click).toHaveBeenCalledOnce();
  });

  it('returns the exported subscribers as text', async () => {
    respond(() => new Response('email\na@example.com'));
    expect(await aegisApi.exportNewsletterSubscribers()).toBe('email\na@example.com');
  });
});
