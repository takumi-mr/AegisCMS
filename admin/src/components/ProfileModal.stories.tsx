import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, userEvent, waitFor, within } from 'storybook/test';
import type { UserAccount } from '../types';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import { ProfileModal } from './ProfileModal';

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.path === '/users/me/tokens') return { tokens: [] };
  if (req.method === 'PATCH') return { ...user, ...(req.body as object) };
  if (req.path === '/users/me/2fa/setup') {
    return { secret: 'JBSWY3DPEHPK3PXP', otpauth_url: 'otpauth://totp/x', qr_code_base64: '' };
  }
  if (req.path === '/users/me/2fa/enable') return { backup_codes: ['aaaa-1111', 'bbbb-2222'] };
  if (req.path === '/users/me/2fa/disable') return { enabled: false };
  return undefined;
};

const user: UserAccount = {
  id: 'usr_01',
  username: 'ada',
  email: 'ada@example.com',
  display_name: 'Ada Lovelace',
  role: 'admin',
  disabled: false,
  avatar_url: null,
  created_at: '2026-10-01T00:00:00Z',
  updated_at: '2026-10-01T00:00:00Z',
};
const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Users/ProfileModal',
  component: ProfileModal,
  args: { user, canChangePassword: true, onUpdated: fn(), onShowToast: fn(), onClose: fn() },
} satisfies Meta<typeof ProfileModal>;
export default meta;
type Story = StoryObj<typeof meta>;
export const CanChangePassword: Story = {};
export const SingleSignOn: Story = { args: { canChangePassword: false } };

const dialogOf = async (canvasElement: HTMLElement) =>
  within(await within(canvasElement.ownerDocument.body).findByRole('dialog'));

export const SavesTheProfileAndPassword: Story = {
  play: async ({ args, canvasElement }) => {
    const dialog = await dialogOf(canvasElement);
    const save = dialog.getByRole('button', { name: 'Save profile' });
    await expect(save).toBeDisabled();
    await userEvent.type(dialog.getByRole('textbox', { name: 'Display name' }), ' II');
    await userEvent.click(save);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Profile updated'));

    const change = dialog.getByRole('button', { name: 'Change password' });
    await userEvent.type(dialog.getByLabelText('Current password'), 'old-password');
    await userEvent.type(dialog.getByLabelText('New password'), 'new-password');
    await userEvent.type(dialog.getByLabelText('Confirm new password'), 'typo');
    await userEvent.click(change);
    await expect(dialog.getByText('The new passwords do not match.')).toBeVisible();
    await userEvent.clear(dialog.getByLabelText('Confirm new password'));
    await userEvent.type(dialog.getByLabelText('Confirm new password'), 'new-password');
    await userEvent.click(change);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Password changed'));
    await expect(requests.findLast((r) => r.method === 'PATCH')?.body).toEqual({
      password: 'new-password',
      current_password: 'old-password',
    });
  },
};

export const TurnsTwoFactorOnAndOff: Story = {
  play: async ({ args, canvasElement }) => {
    const dialog = await dialogOf(canvasElement);
    await userEvent.click(dialog.getByRole('button', { name: 'Set Up Two-Factor Authentication' }));
    await userEvent.type(await dialog.findByPlaceholderText('123456'), '000111');
    // The 2FA inputs have no accessible name (the visible text is not tied to them)
    const confirmPassword = () =>
      canvasElement.ownerDocument.querySelector(
        'input[required][autocomplete="current-password"]'
      ) as HTMLInputElement;
    await userEvent.type(confirmPassword(), 'pw');
    await userEvent.click(dialog.getByRole('button', { name: 'Verify & Enable' }));
    await expect(await dialog.findByText('aaaa-1111')).toBeVisible();
    await userEvent.click(dialog.getByRole('button', { name: 'I have saved them (Done)' }));

    await userEvent.click(dialog.getByRole('button', { name: 'Disable' }));
    await userEvent.type(confirmPassword(), 'pw');
    await userEvent.click(dialog.getByRole('button', { name: 'Disable 2FA' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Two-factor authentication has been disabled')
    );
    await expect(args.onUpdated).toHaveBeenLastCalledWith(
      expect.objectContaining({ totp_enabled: false })
    );
  },
};
