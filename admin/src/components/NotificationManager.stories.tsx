import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import type {
  NotificationQueueItem,
  NotificationStatus,
  NotificationTemplateDetail,
} from '../types';
import { NotificationManager } from './NotificationManager';

const status: NotificationStatus = {
  enabled: true,
  channels: ['email', 'log'],
  locale: 'en',
  html: true,
  persistent: true,
  max_attempts: 5,
  staff_recipients: true,
  queue: { pending: 2, failed: 1 },
  kinds: [
    { kind: 'order.placed', person: true, staff: true, disabled: false },
    { kind: 'account.verify', person: true, staff: false, disabled: false },
    { kind: 'comment.created', person: false, staff: true, disabled: true },
  ],
};

const queued = (extra: Partial<NotificationQueueItem>): NotificationQueueItem => ({
  id: 'n1',
  kind: 'order.placed',
  channel: 'email',
  recipient: 'hanako@example.com',
  subject: 'Your order',
  status: 'failed',
  attempts: 5,
  last_error: 'SMTP connection refused',
  next_attempt_at: '2026-11-12T10:00:00Z',
  sending: false,
  created_at: '2026-11-12T09:00:00Z',
  updated_at: '2026-11-12T09:00:00Z',
  ...extra,
});

const template = (name: string, content: string | null): NotificationTemplateDetail => ({
  name,
  current: content === null ? null : { source: 'builtin', content },
  default: content === null ? null : { source: 'builtin', content },
});

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.path === '/notifications') return status;
  if (req.path === '/notifications/queue') {
    const pending = req.query.get('status') === 'pending';
    return {
      items: pending
        ? [queued({ id: 'n2', status: 'pending', recipient: 'staff', last_error: null })]
        : [queued({})],
      total: pending ? 3 : 1,
    };
  }
  if (req.method === 'POST' && req.path === '/notifications/queue/n1/retry') return {};
  if (req.method === 'DELETE' && req.path === '/notifications/queue/n2') {
    return { status: 409, body: { error: 'It is being sent' } };
  }
  if (req.path === '/notifications/test') {
    return [
      { channel: 'email', recipient: 'me@example.com', subject: 'Test', ok: true, error: null },
      { channel: 'log', recipient: 'staff', subject: 'Test', ok: false, error: 'disk full' },
    ];
  }
  if (req.path === '/notifications/templates') {
    return [{ name: '_footer.txt', source: 'builtin' }];
  }
  if (req.path === '/notifications/preview') {
    const { templates } = req.body as { templates: Record<string, string> };
    return {
      subject: templates['order.placed.subject'] ?? 'Thank you for your order',
      body: 'Plain text body',
      html: null,
      html_url: null,
    };
  }
  if (req.path.startsWith('/notifications/templates/')) {
    const name = decodeURIComponent(req.path.slice('/notifications/templates/'.length));
    if (req.method === 'PUT') {
      const { content } = req.body as { content: string };
      return { ...template(name, content), current: { source: 'custom', content } };
    }
    if (req.method === 'DELETE') return template(name, 'Original');
    return template(name, name.endsWith('.html') ? null : 'Original');
  }
  return undefined;
};

const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Settings/NotificationManager',
  component: NotificationManager,
  args: { onShowToast: fn() },
} satisfies Meta<typeof NotificationManager>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const RetriesAndDiscardsQueuedMail: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText('SMTP connection refused')).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: 'Send again' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Queued to be sent again'));

    await userEvent.click(canvas.getByRole('tab', { name: 'Waiting (2)' }));
    await expect(await canvas.findByText('2 more not shown')).toBeVisible();
    // The server refuses: the reason is shown as an error
    await userEvent.click(canvas.getByRole('button', { name: 'Discard' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('It is being sent', 'error'));
  },
};

export const SendsATest: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const kind = await canvas.findByRole('combobox', { name: 'Notification' });
    const send = canvas.getByRole('button', { name: 'Send' });
    const email = canvas.getByRole('textbox', { name: 'Email address' });
    const staff = canvas.getByRole('checkbox', { name: 'Also send to the staff' });
    await expect(send).toBeDisabled();

    // A kind only for the staff has no address, and one only for a person has no staff choice
    await userEvent.selectOptions(kind, 'comment.created');
    await expect(email).toBeDisabled();
    await userEvent.selectOptions(kind, 'account.verify');
    await expect(staff).toBeDisabled();

    await userEvent.selectOptions(kind, 'order.placed');
    await userEvent.type(email, 'me@example.com');
    await userEvent.click(staff);
    await userEvent.click(send);
    await expect(await canvas.findByText(/sent "Test"/)).toBeVisible();
    await expect(canvas.getByText(/disk full/)).toBeVisible();
    const sent = requests.find((r) => r.path === '/notifications/test');
    await expect(sent?.body).toEqual({ kind: 'order.placed', to: 'me@example.com', staff: true });
  },
};

export const EditsAndResetsATemplate: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const subject = await canvas.findByRole('textbox', { name: 'order.placed.subject' });
    const editor = within(canvas.getByRole('group', { name: 'order.placed.subject' }));
    await expect(editor.getByRole('button', { name: 'Save' })).toBeDisabled();

    // The preview follows the unsaved edit
    await userEvent.clear(subject);
    await userEvent.type(subject, 'We got it');
    await expect(editor.getByText('Unsaved')).toBeVisible();
    await expect(await canvas.findByText('We got it', { selector: 'div' })).toBeVisible();

    await userEvent.click(editor.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('Saved order.placed.subject')
    );

    spyOn(window, 'confirm').mockReturnValue(true);
    await userEvent.click(await editor.findByRole('button', { name: 'Reset' }));
    await waitFor(() =>
      expect(args.onShowToast).toHaveBeenCalledWith('order.placed.subject reset')
    );
    await expect(subject).toHaveValue('Original');
  },
};

export const Disabled: Story = {
  beforeEach: () => mockApi(() => ({ ...status, enabled: false }), { delayMs: 0 }),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(await canvas.findByText(/Notifications are disabled/)).toBeVisible();
    await expect(canvas.queryByRole('tab')).toBeNull();
  },
};
