import type { Meta, StoryObj } from '@storybook/react-vite';
import { expect, fn, spyOn, userEvent, waitFor, within } from 'storybook/test';
import { mockApi, type MockHandler, type MockRequest } from '../../.storybook/mockApi';
import { TagManager } from './TagManager';

let requests: MockRequest[] = [];

const handler: MockHandler = (req) => {
  requests.push(req);
  if (req.method === 'POST') return { id: 't4', slug: 'rust', name: 'Rust' };
  if (req.method === 'PUT') return { status: 409, body: { error: 'The slug is taken' } };
  if (req.method === 'DELETE') return { status: 204, body: null };
  if (req.path !== '/tags') return undefined;
  const tags = [
    { id: 't1', slug: 'news', name: 'News', description: null, usage: 4 },
    { id: 't2', slug: 'guides', name: 'Guides', description: 'How-to articles', usage: 2 },
    { id: 't3', slug: 'releases', name: 'Releases', description: null, usage: 0 },
  ].map((t) => ({ ...t, created_at: '2026-10-01T00:00:00Z', updated_at: '2026-10-01T00:00:00Z' }));
  return { tags, total: tags.length };
};

// The list comes from mocked API responses (see `handler`)
const meta = {
  beforeEach: () => {
    requests = [];
    return mockApi(handler, { delayMs: 0 });
  },
  title: 'Content/TagManager',
  component: TagManager,
  args: { canEdit: true, onShowToast: fn() },
} satisfies Meta<typeof TagManager>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Editable: Story = {};
export const ReadOnly: Story = { args: { canEdit: false } };

export const CreatesATag: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText('How-to articles');
    await userEvent.click(canvas.getByRole('button', { name: 'Create tag' }));
    await expect(canvas.getByText('The name is required.')).toBeVisible();
    await userEvent.type(canvas.getByRole('textbox', { name: 'Tag name' }), 'Rust');
    await userEvent.click(canvas.getByRole('button', { name: 'Create tag' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Created the tag "Rust"'));
    await expect(requests.find((r) => r.method === 'POST')?.body).toEqual({ name: 'Rust' });
    // The new tag is looked up by its name
    await waitFor(() => expect(requests.at(-1)?.query.get('q')).toBe('Rust'));
  },
};

export const SearchesEditsAndDeletes: Story = {
  play: async ({ args, canvasElement }) => {
    spyOn(window, 'confirm').mockReturnValue(true);
    const canvas = within(canvasElement);
    await userEvent.type(await canvas.findByRole('searchbox'), 'new');
    await waitFor(() => expect(requests.at(-1)?.query.get('q')).toBe('new'));

    await userEvent.click(await canvas.findByRole('button', { name: 'Edit tag News' }));
    await userEvent.click(canvas.getByRole('button', { name: 'Save tag' }));
    await expect(await canvas.findByText('The slug is taken')).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: 'Cancel' }));
    await expect(canvas.getByRole('textbox', { name: 'Tag name' })).toHaveValue('');

    await userEvent.click(canvas.getByRole('button', { name: 'Delete tag Guides' }));
    await waitFor(() => expect(args.onShowToast).toHaveBeenCalledWith('Deleted the tag "Guides"'));
    await expect(requests.some((r) => r.method === 'DELETE' && r.path === '/tags/t2')).toBe(true);
  },
};
