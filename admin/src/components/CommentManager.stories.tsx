import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import type { AdminComment, CommentPage, CommentSettings, CommentStatus } from '../types';
import { CommentManager } from './CommentManager';

const comment = (
  id: string,
  status: CommentStatus,
  author: string,
  body: string
): AdminComment => ({
  id,
  content_type: 'article',
  content_id: 'a1',
  content: {
    title: 'Hello world',
    slug: 'hello-world',
    url: '/articles/hello-world',
    comments_open: true,
  },
  parent_id: null,
  parent_author: null,
  author_name: author,
  author_email: `${author.toLowerCase()}@example.com`,
  author_user_id: null,
  body,
  status,
  ip: '203.0.113.7',
  user_agent: 'Mozilla/5.0',
  notify_replies: false,
  created_at: '2026-11-11T09:00:00Z',
  updated_at: '2026-11-11T09:00:00Z',
});

const policy = { require_approval: true, auto_approve_known: false };

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.method === 'PUT' && req.path === '/comments/settings') {
    return { status: 500, body: { error: 'The database is read-only' } };
  }
  if (req.path === '/comments/bulk') return { count: 2 };
  if (req.path.endsWith('/comments/state')) return { open: false };
  if (req.path.endsWith('/replies')) return { id: 'c3' };
  if (req.method === 'PATCH' || req.method === 'DELETE') return { status: 204, body: null };
  if (req.path === '/comments/settings') {
    return {
      policy,
      overrides: { require_approval: null, auto_approve_known: null },
      defaults: policy,
      content_types: ['article'],
    } satisfies CommentSettings;
  }
  if (req.path === '/comments') {
    const comments = [
      comment('c1', 'pending', 'Hanako', 'Thanks for the write-up!'),
      comment('c2', 'pending', 'Taro', 'Could you cover the CLI too?'),
    ];
    return {
      comments,
      total: comments.length,
      counts: { pending: 2, approved: 5, spam: 1, trash: 0 },
    } satisfies CommentPage;
  }
  return undefined;
};

const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Moderation/CommentManager',
  component: CommentManager,
  args: { isAdmin: true, onShowToast: fn() },
} satisfies Meta<typeof CommentManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Admin: Story = {};
export const Editor: Story = { args: { isAdmin: false } };

const writes = () =>
  requests.filter((r) => r.method !== 'GET').map((r) => [r.method, r.path, r.body]);

export const ModeratesOneAndMany: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click((await canvas.findAllByRole('button', { name: 'Approve' }))[0]);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Approved 1 comment'));

    await userEvent.click(
      await canvas.findByRole('checkbox', { name: 'Select all comments on this page' })
    );
    const bar = within(canvas.getByRole('toolbar'));
    await userEvent.click(bar.getByRole('button', { name: 'Spam' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Marked 2 comments as spam'));
    await expect(writes()).toEqual([
      ['PATCH', '/comments/c1', { status: 'approved' }],
      ['POST', '/comments/bulk', { ids: ['c1', 'c2'], action: 'spam' }],
    ]);
  },
};

export const EditsRepliesAndClosesComments: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);

    await userEvent.click((await canvas.findAllByRole('button', { name: 'Edit text' }))[0]);
    const edit = within(await body.findByRole('dialog'));
    const save = edit.getByRole('button', { name: 'Save' });
    await expect(save).toBeDisabled();
    await userEvent.type(edit.getByRole('textbox', { name: 'Comment text' }), ' (fixed)');
    await userEvent.click(save);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Comment updated'));

    await userEvent.click((await canvas.findAllByRole('button', { name: 'Reply' }))[0]);
    const reply = within(await body.findByRole('dialog', { name: 'Reply to Hanako' }));
    await expect(reply.getByText(/Replying approves it too/)).toBeVisible();
    await userEvent.type(reply.getByRole('textbox', { name: 'Your reply' }), 'Glad it helped');
    await userEvent.click(reply.getByRole('button', { name: 'Reply' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Reply published'));

    const close = await canvas.findAllByRole('button', {
      name: 'Stop new comments on this content',
    });
    await userEvent.click(close[0]);
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith(
        expect.stringContaining('Stopped new comments on "Hello world"')
      )
    );
    await expect(writes().at(-1)).toEqual([
      'PUT',
      '/contents/article/a1/comments/state',
      { open: false },
    ]);
  },
};

export const RestoresTheSettingWhenSavingFails: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const approval = await canvas.findByRole('checkbox', { name: /Hold new comments/ });
    await userEvent.click(approval);
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('The database is read-only', 'error')
    );
    await expect(approval).toBeChecked();
  },
};

export const DeletesFromTheTrash: Story = {
  beforeEach: () => {
    requests = [];
    return mockApi(
      (req) => {
        requests.push(req);
        if (req.method === 'DELETE') return { status: 204, body: null };
        if (req.path !== '/comments') return undefined;
        const status = req.query.get('status') as CommentStatus;
        const comments = status === 'trash' ? [comment('c9', 'trash', 'Spammer', 'Buy now')] : [];
        return {
          comments,
          total: comments.length,
          counts: { pending: 0, approved: 0, spam: 0, trash: 1 },
        } satisfies CommentPage;
      },
      { delayMs: 0 }
    );
  },
  play: async ({ args, canvasElement }) => {
    const confirm = spyOn(window, 'confirm').mockReturnValue(false);
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('tab', { name: /Trash/ }));
    const remove = await canvas.findByRole('button', { name: 'Delete permanently' });
    await userEvent.click(remove);
    await expect(requests.some((r) => r.method === 'DELETE')).toBe(false);
    confirm.mockReturnValue(true);
    await userEvent.click(remove);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Deleted 1 comment'));
  },
};
