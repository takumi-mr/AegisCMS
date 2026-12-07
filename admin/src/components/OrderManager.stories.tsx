import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import type { Order, OrderPage, OrderStatus, SalesReport } from '../types';
import { OrderManager } from './OrderManager';

const order = (id: string, number: string, status: OrderStatus, total: number): Order => ({
  id,
  number,
  status,
  currency: 'jpy',
  lines: [
    {
      product_id: 'p1',
      slug: 'tote-bag',
      title: 'Tote bag',
      sku: 'TOTE-01',
      unit_price: total,
      quantity: 1,
      line_total: total,
    },
  ],
  adjustments: [],
  subtotal: total,
  total,
  customer_name: 'Hanako Yamada',
  customer_email: 'hanako@example.com',
  shipping_address: null,
  coupon_code: null,
  payment_provider: 'manual',
  payment_ref: null,
  transaction_id: null,
  refunded_amount: 0,
  refunds: [],
  payment_instructions: null,
  expires_at: null,
  metadata: {},
  note: null,
  created_at: '2026-11-10T09:00:00Z',
  updated_at: '2026-11-10T09:00:00Z',
  paid_at: status === 'pending_payment' ? null : '2026-11-10T09:30:00Z',
  can_mark_paid: status === 'pending_payment',
  can_refund: status === 'paid',
  supports_online_refund: false,
});

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.path === '/orders/o1/status') return order('o1', 'AE-1003', 'paid', 3400);
  if (req.path === '/orders/o2/status') {
    return { status: 409, body: { error: 'The order has already changed' } };
  }
  if (req.path === '/orders/o2/refund') {
    return { ...order('o2', 'AE-1002', 'paid', 4400), refunded_amount: 1200 };
  }
  if (req.path === '/orders/report') {
    return {
      start: '2026-10-14',
      end: '2026-11-12',
      days: [
        { day: '2026-11-09', currency: 'jpy', orders: 2, gross: 7800, refunded: 0 },
        { day: '2026-11-10', currency: 'jpy', orders: 1, gross: 3400, refunded: 1200 },
      ],
    } satisfies SalesReport;
  }
  if (req.path === '/orders') {
    const orders = [
      order('o1', 'AE-1003', 'pending_payment', 3400),
      order('o2', 'AE-1002', 'paid', 4400),
      order('o3', 'AE-1001', 'shipped', 3400),
    ];
    return { orders, total: orders.length, limit: 25, offset: 0 } satisfies OrderPage;
  }
  return undefined;
};

const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Commerce/OrderManager',
  component: OrderManager,
  args: { onShowToast: fn() },
} satisfies Meta<typeof OrderManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Default: Story = {};

const openOrder = async (canvasElement: HTMLElement, number: string) => {
  await userEvent.click(await within(canvasElement).findByText(number));
  return within(
    await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: `Order ${number}` })
  );
};

export const FiltersByStatus: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole('tab', { name: 'Shipped' }));
    await waitFor(() =>
      expect(requests.some((r) => r.query.get('status') === 'shipped')).toBe(true)
    );
  },
};

export const MarksAnOrderPaid: Story = {
  play: async ({ args, canvasElement }) => {
    const dialog = await openOrder(canvasElement, 'AE-1003');
    await userEvent.type(dialog.getByRole('textbox', { name: 'Note' }), ' wire received ');
    await userEvent.click(dialog.getByRole('button', { name: 'Mark as paid' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Order AE-1003: Paid'));
    await expect(requests.find((r) => r.path === '/orders/o1/status')?.body).toEqual({
      status: 'paid',
      note: 'wire received',
    });
    await expect(dialog.getByRole('button', { name: 'Mark as shipped' })).toBeVisible();
  },
};

export const CancelAsksFirst: Story = {
  play: async ({ args, canvasElement }) => {
    const confirm = spyOn(window, 'confirm').mockReturnValue(false);
    const dialog = await openOrder(canvasElement, 'AE-1002');
    await userEvent.click(dialog.getByRole('button', { name: 'Cancel order' }));
    // A paid order is not refunded by cancelling it, and the question says so
    await expect(confirm).toHaveBeenCalledWith(expect.stringContaining('not refunded'));
    await expect(requests.some((r) => r.method === 'POST')).toBe(false);

    confirm.mockReturnValue(true);
    await userEvent.click(dialog.getByRole('button', { name: 'Cancel order' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('The order has already changed', 'error')
    );
  },
};

export const RefundsPartOfAnOrder: Story = {
  play: async ({ args, canvasElement }) => {
    const detail = await openOrder(canvasElement, 'AE-1002');
    await userEvent.click(detail.getByRole('button', { name: 'Refund' }));
    const body = within(canvasElement.ownerDocument.body);
    const dialog = within(await body.findByRole('dialog', { name: 'Refund order AE-1002' }));
    const amount = dialog.getByRole('spinbutton', { name: 'Refund amount' });

    await userEvent.click(dialog.getByRole('button', { name: 'Full refund' }));
    await expect(amount).toHaveValue(4400);
    await userEvent.clear(amount);
    await userEvent.type(amount, '1200');
    await userEvent.type(dialog.getByRole('textbox', { name: 'Reason' }), 'damaged');
    await userEvent.click(dialog.getByRole('checkbox', { name: 'Restock order items' }));
    await userEvent.click(dialog.getByRole('button', { name: 'Process refund' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Refund processed successfully', 'success')
    );
    await expect(requests.find((r) => r.path === '/orders/o2/refund')?.body).toEqual({
      amount: 1200,
      reason: 'damaged',
      restock: false,
    });
  },
};

export const ShopTurnedOff: Story = {
  beforeEach: () => mockApi(() => ({ status: 404, body: { error: 'no' } }), { delayMs: 0 }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/The shop is not enabled/)).toBeVisible();
  },
};
