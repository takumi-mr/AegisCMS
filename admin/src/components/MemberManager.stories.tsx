import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import type { AdminMember, MemberDetail, MemberPage } from '../types';
import { MemberManager } from './MemberManager';

const member = (id: string, name: string, level: string): AdminMember => ({
  id,
  email: `${name.toLowerCase()}@example.com`,
  name,
  nickname: null,
  avatar_url: null,
  phone: null,
  status: 'active',
  level,
  shipping_address: null,
  created_at: '2026-10-01T00:00:00Z',
  updated_at: '2026-10-01T00:00:00Z',
  last_login_at: '2026-11-11T08:00:00Z',
});

const detail: MemberDetail = {
  member: {
    ...member('m1', 'Hanako', 'paid'),
    nickname: 'hana',
    shipping_address: {
      country: 'JP',
      name: 'Hanako Yamada',
      postal_code: '100-0001',
      region: 'Tokyo',
      city: 'Chiyoda',
      line1: '1-1',
      line2: '',
      phone: '03-0000-0000',
    },
  },
  purchase_enabled: true,
  levels: ['free', 'paid'],
  forum: { threads: 2, posts: 7 },
  subscriptions: [
    {
      id: 'sub1',
      plan_id: 'monthly',
      plan_label: 'Monthly plan',
      level: 'paid',
      status: 'active',
      current_period_end: '2026-12-01T00:00:00Z',
      cancel_at_period_end: false,
      active: true,
      created_at: '2026-11-01T00:00:00Z',
    },
  ],
  purchases: [
    {
      id: 'pur1',
      content_type: 'article',
      content_id: 'a1',
      title: 'Deep dive',
      url: '/deep-dive',
      amount: 500,
      currency: 'jpy',
      status: 'paid',
      created_at: '2026-11-02T00:00:00Z',
      paid_at: '2026-11-02T00:00:00Z',
      manual: false,
    },
  ],
  orders: [
    {
      id: 'o1',
      number: 'AE-1001',
      status: 'paid',
      currency: 'jpy',
      total: 3400,
      created_at: '2026-11-03T00:00:00Z',
    },
  ],
};

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.path === '/admin/members') {
    const members = [member('m1', 'Hanako', 'paid'), member('m2', 'Taro', 'free')];
    return { members, total: 60 } satisfies MemberPage;
  }
  if (req.method === 'GET' && req.path === '/admin/members/m1') return detail;
  if (req.path === '/admin/purchases/pur1/refund') {
    return { status: 502, body: { error: 'The payment service is down' } };
  }
  if (req.path === '/admin/members/m1/purchases') return { purchase_id: 'pur2' };
  if (req.method !== 'GET') return { status: 204, body: null };
  return undefined;
};

const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Shop/MemberManager',
  component: MemberManager,
  args: { onShowToast: fn() },
} satisfies Meta<typeof MemberManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Default: Story = {};

const openHanako = async (canvasElement: HTMLElement) => {
  await userEvent.click(await within(canvasElement).findByText('hanako@example.com'));
  const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog'));
  await dialog.findByText('Monthly plan', { exact: false });
  return dialog;
};

const sent = (method: string, path: string) =>
  requests.find((r) => r.method === method && r.path === path);

export const Pages: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('button', { name: 'Older' }));
    await waitFor(() => expect(requests.at(-1)?.query.get('offset')).toBe('25'));
    await expect(await canvas.findByText('26–50 of 60')).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: 'Newer' }));
    await expect(await canvas.findByText('1–25 of 60')).toBeVisible();
  },
};

export const SuspendsAndChangesTheLevel: Story = {
  args: { canGrantLevel: true },
  play: async ({ args, canvasElement }) => {
    spyOn(window, 'confirm').mockReturnValue(true);
    const dialog = await openHanako(canvasElement);
    await userEvent.click(dialog.getByRole('button', { name: 'Suspend' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('The member is suspended'));
    await expect(sent('PATCH', '/admin/members/m1')?.body).toEqual({ status: 'suspended' });
    await expect(dialog.getByRole('button', { name: 'Reactivate' })).toBeVisible();

    await userEvent.selectOptions(dialog.getByRole('combobox', { name: 'Access level' }), 'free');
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Access level changed to free')
    );
    await expect(sent('PUT', '/admin/members/m1/level')?.body).toEqual({ level: 'free' });
  },
};

export const ManagesPurchases: Story = {
  args: { canGrantLevel: true },
  play: async ({ args, canvasElement }) => {
    spyOn(window, 'confirm').mockReturnValue(true);
    const dialog = await openHanako(canvasElement);

    await userEvent.click(dialog.getByRole('button', { name: 'Refund' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('The payment service is down', 'error')
    );
    await userEvent.click(dialog.getByRole('button', { name: 'Revoke' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Access revoked'));
    await userEvent.click(dialog.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Subscription cancelled'));

    await userEvent.type(dialog.getByRole('textbox', { name: 'Slug to grant access to' }), 'a-2');
    await userEvent.click(dialog.getByRole('button', { name: 'Grant access' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Access granted'));
    await expect(sent('POST', '/admin/members/m1/purchases')?.body).toEqual({
      content_type: 'article',
      slug: 'a-2',
    });
  },
};

export const EditorsOnlyRead: Story = {
  play: async ({ canvasElement }) => {
    const dialog = await openHanako(canvasElement);
    await expect(dialog.queryByRole('combobox', { name: 'Access level' })).toBeNull();
    await expect(dialog.queryByRole('button', { name: 'Revoke' })).toBeNull();
    await expect(dialog.getByText('Paid in total')).toBeVisible();
  },
};

export const OpensAMemberFromAnotherScreen: Story = {
  args: { openMemberId: 'm1', onOpened: fn() },
  play: async ({ args, canvasElement }) => {
    await within(canvasElement.ownerDocument.body).findByRole('dialog');
    await waitFor(() => expect(args.onOpened).toHaveBeenCalled());
  },
};

export const TurnedOff: Story = {
  beforeEach: () => mockApi(() => ({ status: 404, body: { error: 'no' } }), { delayMs: 0 }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/Member accounts are turned off/)).toBeVisible();
  },
};
