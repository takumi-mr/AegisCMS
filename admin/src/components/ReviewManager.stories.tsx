import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import type { AdminReview, ReviewPage } from '../types';
import { ReviewManager } from './ReviewManager';

const review = (id: string, rating: number, title: string, body: string): AdminReview => ({
  id,
  product_id: 'p1',
  order_id: 'o1',
  member_id: 'm1',
  author_name: 'Hanako',
  author_email: 'hanako@example.com',
  rating,
  title,
  body,
  status: 'pending',
  verified_purchase: 1,
  reply: null,
  replied_at: null,
  rejection_reason: null,
  created_at: '2026-11-11T09:00:00Z',
  updated_at: '2026-11-11T09:00:00Z',
});

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.path === '/admin/reviews/bulk')
    return { count: (req.body as { ids: string[] }).ids.length };
  if (req.path.endsWith('/reply')) return { status: 204, body: null };
  if (req.path !== '/admin/reviews') return undefined;
  const reviews = [
    review('r1', 5, 'Great bag', 'Sturdy and the right size.'),
    {
      ...review('r2', 3, 'Okay', 'The color is slightly different from the photo.'),
      author_name: 'Taro',
      reply: 'Sorry about that.',
    },
  ];
  return { reviews, total: reviews.length } satisfies ReviewPage;
};

const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Shop/ReviewManager',
  component: ReviewManager,
  args: { onShowToast: fn() },
} satisfies Meta<typeof ReviewManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Default: Story = {};

const bulkBodies = () =>
  requests.filter((r) => r.path === '/admin/reviews/bulk').map((r) => r.body);

export const ApprovesAllAtOnce: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole('checkbox', { name: 'Select all reviews on this page' })
    );
    const bar = within(canvas.getByRole('toolbar'));
    await expect(bar.getByText('2 selected')).toBeVisible();
    await userEvent.click(bar.getByRole('button', { name: 'Approve' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Approved 2 review(s)'));
    await expect(bulkBodies()).toEqual([
      { ids: ['r1', 'r2'], action: 'approve', rejection_reason: null },
    ]);
  },
};

export const RejectsWithAReason: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click((await canvas.findAllByRole('button', { name: 'Reject' }))[0]);
    const body = within(canvasElement.ownerDocument.body);
    const dialog = within(await body.findByRole('dialog'));
    await userEvent.type(dialog.getByRole('textbox'), ' off topic ');
    await userEvent.click(dialog.getByRole('button', { name: 'Reject' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Rejected 1 review(s)'));
    await expect(bulkBodies()).toEqual([
      { ids: ['r1'], action: 'trash', rejection_reason: 'off topic' },
    ]);
  },
};

export const DeleteAsksFirst: Story = {
  play: async ({ args, canvasElement }) => {
    const confirm = spyOn(window, 'confirm').mockReturnValue(false);
    const canvas = within(canvasElement);
    const [remove] = await canvas.findAllByRole('button', { name: 'Delete' });
    await userEvent.click(remove);
    await expect(bulkBodies()).toEqual([]);
    confirm.mockReturnValue(true);
    await userEvent.click(remove);
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Deleted 1 review(s)'));
  },
};

export const RepliesAndRemovesAReply: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click((await canvas.findAllByRole('button', { name: 'Reply' }))[0]);
    const first = within(await body.findByRole('dialog', { name: 'Reply to Hanako' }));
    await expect(first.getByRole('button', { name: 'Save the reply' })).toBeDisabled();
    await userEvent.type(first.getByRole('textbox', { name: 'Reply from the shop' }), 'Thanks!');
    await userEvent.click(first.getByRole('button', { name: 'Save the reply' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Saved the reply'));
    await expect(requests.find((r) => r.path === '/admin/reviews/r1/reply')?.body).toEqual({
      reply: 'Thanks!',
    });

    await userEvent.click((await canvas.findAllByRole('button', { name: 'Reply' }))[1]);
    const second = within(await body.findByRole('dialog', { name: 'Reply to Taro' }));
    await userEvent.click(second.getByRole('button', { name: 'Remove the reply' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Removed the reply'));
  },
};

export const TurnedOff: Story = {
  beforeEach: () => mockApi(() => ({ status: 404, body: { error: 'no' } }), { delayMs: 0 }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/Product reviews are turned off/)).toBeVisible();
  },
};
