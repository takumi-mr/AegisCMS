import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import type { SessionInfo, UserAccount } from '../types';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import { UserManager } from './UserManager';

const user = (username: string, role: string, extra: Partial<UserAccount> = {}): UserAccount => ({
  id: `usr_${username}`,
  username,
  email: `${username}@example.com`,
  display_name: null,
  role,
  disabled: false,
  avatar_url: null,
  created_at: '2026-10-01T00:00:00Z',
  updated_at: '2026-10-01T00:00:00Z',
  ...extra,
});

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.method === 'GET' && req.path === '/users') {
    return {
      users: [
        user('ada', 'admin', { display_name: 'Ada Lovelace', totp_enabled: true }),
        user('grace', 'editor'),
        user('linus', 'viewer', { disabled: true }),
        user('newcomer', 'viewer', { disabled: true, pending_approval: true }),
      ],
    };
  }
  if (req.method === 'POST' && req.path === '/users') {
    const { username, role } = req.body as { username: string; role: string };
    return user(username, role);
  }
  if (req.method === 'PATCH' && req.path === '/users/newcomer') return user('newcomer', 'viewer');
  if (req.method === 'DELETE' && req.path === '/users/grace') return { status: 204, body: null };
  if (req.method === 'DELETE' && req.path === '/users/linus') {
    return { status: 409, body: { error: 'linus still owns content' } };
  }
  if (req.path === '/users/ada/2fa/reset') return { success: true, username: 'ada' };
  if (req.path === '/auth/invitations') return {};
  return undefined;
};

const session: SessionInfo = {
  id: 'ses_story',
  user_id: 'ada',
  role: 'admin',
  created_at: '2026-10-01T00:00:00Z',
  expires_at: '2026-10-02T00:00:00Z',
  metadata: {},
};
const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Users/UserManager',
  component: UserManager,
  args: { session, onSelfUpdated: fn(), onShowToast: fn() },
} satisfies Meta<typeof UserManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Admin: Story = {};
export const Editor: Story = { args: { session: { ...session, role: 'editor' } } };

const dialogOf = async (canvasElement: HTMLElement) =>
  within(await within(canvasElement.ownerDocument.body).findByRole('dialog'));

export const CreatesAUserAfterValidating: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'New user' }));
    const dialog = await dialogOf(canvasElement);
    const create = dialog.getByRole('button', { name: 'Create user' });
    const username = dialog.getByRole('textbox', { name: 'Username' });

    await userEvent.type(username, 'zoe smith');
    await userEvent.click(create);
    await expect(dialog.getByText(/Username must be 1-64 characters/)).toBeVisible();
    await userEvent.clear(username);
    await userEvent.type(username, 'zoe');
    await userEvent.type(dialog.getByLabelText('Initial password'), 'short');
    await userEvent.click(create);
    await expect(dialog.getByText(/password must be at least/)).toBeVisible();
    await expect(requests.some((r) => r.method === 'POST')).toBe(false);

    await userEvent.type(dialog.getByLabelText('Initial password'), '-but-long-now');
    await userEvent.click(create);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Created user "zoe"'));
    await expect(canvas.getByText('@zoe')).toBeVisible();
    await expect(requests.find((r) => r.method === 'POST')?.body).toEqual({
      username: 'zoe',
      password: 'short-but-long-now',
      role: 'editor',
    });
  },
};

export const ApprovesAPendingUser: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit newcomer' }));
    const dialog = await dialogOf(canvasElement);
    await userEvent.click(dialog.getByRole('button', { name: 'Approve and activate' }));
    await userEvent.click(dialog.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Saved user "newcomer"'));
    await expect(requests.find((r) => r.method === 'PATCH')?.body).toMatchObject({
      role: 'viewer',
      disabled: false,
    });
  },
};

export const LocksOwnAccessAndResetsTwoFactor: Story = {
  play: async ({ args, canvasElement }) => {
    spyOn(window, 'confirm').mockReturnValue(true);
    const canvas = within(canvasElement);
    await expect(await canvas.findByRole('button', { name: 'Delete ada' })).toBeDisabled();
    await userEvent.click(canvas.getByRole('button', { name: 'Edit ada' }));
    const dialog = await dialogOf(canvasElement);
    await expect(dialog.getByRole('combobox', { name: 'Role' })).toBeDisabled();
    await expect(dialog.getByText(/cannot change your own role/)).toBeVisible();
    await expect(dialog.queryByLabelText('New password')).toBeNull();
    await userEvent.click(dialog.getByRole('button', { name: 'Reset 2FA' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Two-factor authentication disabled for ada')
    );
    // The signed-in user's own account changed
    await expect(args.onSelfUpdated).toHaveBeenCalled();
  },
};

export const DeletesAndReportsFailures: Story = {
  play: async ({ args, canvasElement }) => {
    const confirm = spyOn(window, 'confirm').mockReturnValue(false);
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Delete grace' }));
    await expect(requests.some((r) => r.method === 'DELETE')).toBe(false);

    confirm.mockReturnValue(true);
    await userEvent.click(canvas.getByRole('button', { name: 'Delete grace' }));
    await waitFor(() => expect(canvas.queryByText('@grace')).toBeNull());
    await userEvent.click(canvas.getByRole('button', { name: 'Delete linus' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('linus still owns content', 'error')
    );
    await expect(canvas.getByText('@linus')).toBeVisible();
  },
};

export const SendsAnInvitation: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Invite user' }));
    const dialog = await dialogOf(canvasElement);
    await userEvent.type(dialog.getByRole('textbox', { name: 'Email' }), 'new@example.com');
    await userEvent.type(dialog.getByRole('textbox', { name: 'Display name' }), 'Newbie');
    await userEvent.click(dialog.getByRole('button', { name: 'Send invitation' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Sent an invitation to new@example.com')
    );
    await expect(requests.find((r) => r.path === '/auth/invitations')?.body).toEqual({
      email: 'new@example.com',
      role: 'viewer',
      display_name: 'Newbie',
    });
  },
};

export const Forbidden: Story = {
  beforeEach: () => mockApi(() => ({ status: 403, body: { error: 'no' } }), { delayMs: 0 }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/requires the "admin" role/)).toBeVisible();
  },
};
